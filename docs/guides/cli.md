# CLI & Banded Rasterizer (`rupdf` & `rupdf-raster`)

RuPDF ships a unified multicall CLI (`rupdf`) plus a standalone `rupdf-raster` executable from `rupdf-cli`:

- **`rupdf`.** A **44-subcommand** multi-format document toolkit with deterministic output, parallel processing, cooperative timeouts, strict warning checks, and machine-readable `--json` reporting. It also supports **multicall dispatch**. Invoke banded printer rasterization via `rupdf raster <args...>` or a `rupdf-raster` symlink/shim to avoid duplicate engine binaries in release packages.
- **`rupdf-raster`.** Dedicated streaming, banded printer rasterizer tailored for high-DPI raster and printer pipelines (`PWG`, `URF`, `PCL`, `PCLm`, `PostScript`, `TIFF`, `PNG`, `PSD`, `PNM`/`PAM`).

---

## Global Flags & Exit Codes

### Global Flags (Accepted Before Any Subcommand)

| Flag | Description |
|---|---|
| `--json` | Emit machine-readable JSON output for the subcommand (can also be passed after the subcommand name). |
| `--timeout <secs>` | Cooperative wall-clock deadline in seconds (`--timeout=<secs>` also accepted). Triggers a watchdog `CancelToken` to abort runaway jobs cleanly. |
| `--max-form-expansions <N>` | Override both flat and nested per-page Form XObject expansion limits (default `1,000,000` each) and scale the display-event budget while keeping exponential repeated-ancestor bombs guarded. Useful for extreme CAD or cartographic PDFs. |
| `--strict-warnings` | Return a non-zero exit code whenever any non-fatal warning is emitted (for example, blank/damaged pages or unsupported image decoders such as AVIF). |
| `--font-dir <dir>` | Register an additional font search directory (repeatable, `--font-dir=<dir>` also accepted). |
| `--cmap-dir <dir>` | Register an additional Adobe CMap search directory (repeatable, `--cmap-dir=<dir>` also accepted). |
| `--job <job.json>` | Execute a multi-step JSON batch pipeline file directly (equivalent to `rupdf job <job.json>`). |
| `-v`, `--version`, `version` | Print build version and UTC release date (`rupdf 0.1.0-beta.6 (<YYYY-MM-DD>)`). |
| `-h`, `--help`, `help [cmd]` | Print top-level usage or detailed help for a specific subcommand. |

### Stable Process Exit Codes

| Code | Constant | Meaning |
|---:|---|---|
| `0` | `EXIT_OK` | Command succeeded (`compare` matched, `validate` passed built-in checks, `sign -v` verified, `redact` matched with zero uninspected attachments). |
| `1` | `EXIT_RUNTIME` | Runtime, I/O, password, decryption, timeout cancellation, refused redaction (surviving leaked text detected), or document processing failure. |
| `2` | `EXIT_USAGE` | Invalid flag, missing required argument, or malformed page range. |
| `3` | `EXIT_CHECK_FAILED` | Check failed cleanly. Returned when `compare` finds differences, `validate` finds conformance violations, `sign -v` or `--mac-verify` fails, `json --check-linearization` reports non-linearized input, `redact` finds `0` matches (without `--allow-empty`) or leaves uninspected attachments, or `--strict-warnings` detects warnings. |

---

## Page-Range Syntax

Commands that accept `[pages...]` (or `--pages <range>`) parse comma-separated, 1-based specifications. Upper bounds past the last page (such as `1-9999` on an 8-page document) are **clamped cleanly** to the available pages, matching `mutool`. An error is returned only when the specification is syntactically invalid or resolves to zero valid pages:

| Syntax | Meaning | Example (`10`-page doc) |
|---|---|---|
| `1`, `5` | Single 1-based page | `1` &rarr; page 1 |
| `N`, `end` | Last page of the document | `N` &rarr; page 10 |
| `r1`, `r2` | Counting backward from the end (`r1` = last, `r2` = second-to-last) | `r2-r1` &rarr; pages 9, 10 |
| `2-5`, `5-2` | Inclusive forward or reversed range | `5-2` &rarr; pages 5, 4, 3, 2 |
| `3-`, `-4` | Open-ended range (to end, or from start) | `8-` &rarr; pages 8, 9, 10 |
| `all`, `*` | All pages | `all` &rarr; pages 1..10 |
| `odd`, `even` | Odd or even pages across the whole document | `odd` &rarr; 1, 3, 5, 7, 9 |
| `odd:2-7`, `even:1-6` | Parity-filtered sub-range | `odd:2-7` &rarr; 3, 5, 7 |

---

## All 44 `rupdf` Subcommands

### Core Document Commands (20)

| Command | Purpose & Key Flags |
|---|---|
| `draw` | Render pages to raster, print, vector (including `eps`), text, Office, PDF, or `ocr.*` formats. `%d` output templates use the **actual 1-based document page number** (pages `38-39` write `38` and `39`, matching `mutool`), and blank/unsupported pages emit explicit warnings. Key flags: `-o <path\|->`, `-F <fmt>`, `-r <dpi>`, `-R <deg>`, `-w`/`-h <px>`, `-f`, `-B <band_h>`, `-c <space>`, `-e <proof.icc>`, `-G <gamma>`, `-I` (invert), `-A <0..8\|g/t>`, `-M <0\|1\|2>` (overprint), `-N` (disable ICC), `-O <opts>`, `--order <auto\|stream\|layout\|visual\|tags>` (text extraction order), `--keep-hyphens` (preserve line-end hyphens), `--strict-warnings`, `-s <mft5>`, `-T <threads>`, `-L` (low-memory), `-m <bytes>`, `-a` (alpha), `-D` (direct), `-P` (overlap), `-K`/`-KK`, `-b <box>`, `-y`/`-Y`/`-z`/`-Z` (OCG layers), `-W`/`-H`/`-S`/`-U`/`-X` (reflow), `--notes`/`--tracked-changes`/`--include-comments`/`--include-hidden` (Office), `-t`/`-l`/`-d`/`--template-ocr`/`-k` (OCR), `-p <pw>`, `-i`, `-q`/`-v`. |
| `convert` | Convert between any supported input (including `.eps`) and output format (including `-F eps`), with one-flag workflow presets via **`--preset <archive\|print\|web\|rag\|editable>`**. Writes atomically and runs the full built-in conformance checker on `--pdfua` outputs (exiting `3` without writing if non-conformant). Forwards document metadata (`title`, `author`, `language`) to every writer and supports explicit `--title <text>` and `--lang <bcp47>` flags. Emits a structured warning (failing with exit code `3` under `--strict-warnings`) if `.xlsx` export detects zero tables. Key flags: `-o <path\|->`, `-F <fmt>`, `--preset <name>`, `-O <opts>`, `--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`, `--strict-warnings`, `-p <pw>`, `-W`/`-H`/`-S`/`-U`/`-X`, `-L`, `-l <lang>`, `-d <model-dir>`, `--template-ocr`, `--pdfa <1b\|1a\|2b\|2u\|2a\|3b\|4\|4e\|4f>`, `--pdfua <1\|2>`, `--title <text>`, `--lang <tag>`, `--notes`, `--tracked-changes`, `--include-comments`, `--include-hidden`. |
| `clean` | Repair, rewrite, garbage-collect, compress, linearize, sanitize, subset fonts, rewrite images, or encrypt/decrypt PDFs. Supplying `-U` or `-O` without `-E` defaults to **`aes-256`**, and named permission sets such as `-P print` always keep screen-reader `ACCESSIBILITY` enabled per ISO 14289-1. Key flags: `-p <pw>`, `-g`..`-gggg` (GC/dedup), `-z` (Flate, `--brotli`), `-f`/`-i`, `-e <0..100>`, `-Z`/`--zopfli`, `-d` (decompress), `-a` (ASCII-hex), `-c` (clean streams), `-s` (sanitize, `-m` keeps metadata, `--structure` keeps tags), `-S`/`--subset-fonts`, `-A`/`-AA` (appearances), `-l`/`-L` (linearize), `-I`/`--incremental`, `-D`/`--decrypt`, `-E <rc4-40\|rc4-128\|aes-128\|aes-256\|aes-256-gcm>`, `-U`/`-O`/`-P`, `--pubsec-cert`/`--pubsec-key`, `--copy-encryption`, `--remove-restrictions`, `--object-streams`, `--deduplicate`, `--downsample-dpi`, `--jpeg-quality`, `--recompress-images-when`, `--color-lossy-image-*` / `--gray-*` / `--bitonal-*`, `--pretty`, `--deterministic`. *(Note: `aes-256-gcm` is an experimental ISO/TS 32003 PDF 2.0 extension with limited third-party viewer interoperability. Use `aes-256` for maximum compatibility.)* |
| `extract` | Extract embedded indirect image XObjects, inline `BI..ID..EI` images (preserving 16-bit depth & ICC profiles), and embedded fonts. Flags: `-p <pw>`, `-a` (composite `/SMask` alpha), `-r` (convert to RGB), `-N` (disable ICC), `--out-dir <dir>`. |
| `info` | Inspect metadata, page boxes, fonts (`-F`), images (`-I`), media boxes (`-M`), patterns (`-P`), shadings (`-S`), XObjects (`-X`), ZUGFeRD/Factur-X invoices (`-Z`), and CMYK ink coverage (`--ink`, `--ink-dpi <N>`). Also supports `--embed-invoice <xml>` and `--portfolio <layout>` with `-o <out.pdf>`. |
| `pages` | Display per-page `MediaBox`, `CropBox`, `ArtBox`, `BleedBox`, `TrimBox`, `Rotate`, and `UserUnit`. Flags: `-p <pw>`, `--json`. |
| `poster` | Split large pages into printable tile grids. Flags: `-x <cols>`, `-y <rows>`, `-r` (RTL columns), `-m <pt\|pct%>` (overlap), `--bottom-up`, `-p <pw>`. |
| `show` | Inspect PDF internals by keyword (`trailer`, `xref`, `pages`, `grep`, `outline`, `form`, `js`) or path selector (`trailer/Root/Pages/Kids/0`, `12/Resources/Font`). Flags: `-p <pw>`, `-o <path>`, `-b` (raw binary), `-e`/`-r` (raw stream), `-L` (list objects), `-g` (single-line), `--fdf`, `--xfdf`. |
| `create` | Build a PDF from raw PDF content-stream text files with directives (`%%MediaBox`, `%%Rotate`, `%%Font`, `%%CJKFont`, `%%Image`). Flags: `-o <out.pdf>`, `-O <opts>`, `-d` (uncompressed), `--deterministic`. |
| `merge` | Merge page ranges from multiple PDFs while preserving forms, outlines, layers, page labels, named destinations, and `/StructTreeRoot` tag trees (`/ParentTree`, `/RoleMap`, disambiguated `/IDTree`, `/MarkInfo`). Writes atomically. Flags: `-o <out.pdf>`, `-O <opts>`, `-p <pw>`, `-g`..`-gggg`, `-z`, `-l`, `-S` (object streams), `--collate`, `--reverse-second` (duplex scan merge), `--group-size <N>`, `--deterministic`. |
| `sign` | List (`-l`), verify (`-v`, exit `3` on failure), clear (`-c`), or apply (`-s <cert.pfx>`) SHA-256 PAdES (`cms`, `b-b`, `b-t`, `b-lt`, `b-lta`) & Ed25519 (`--ed25519`) signatures, external signers (`--external-signer`), RFC 3161 TSA (`--tsa`/`--tsa-file`), OCSP/CRL/AIA LTV (`--revocation`, `--aia`, `--ca`, `--lotl`, `--crl`, `--ocsp-response`, `--extra-cert`), DocMDP (`--certify 1\|2\|3`), visible widgets (`--visible`), and ISO/TS 32004 `/MAC` (`--mac-embed`/`--mac-verify`). Emits a structured warning (failing under `--strict-warnings`) if signing with an expired or not-yet-valid certificate. |
| `audit` | Report PDF object counts and byte-size budgets by category (`-n`/`--top <N>` largest objects, `-o <file>`, `-p <pw>`). |
| `bake` | Permanently flatten annotations and/or interactive AcroForm widgets into page contents. Flags: `-A` (keep annotations), `-F` (keep form widgets), `-o <out.pdf>`, `-p <pw>`. |
| `recolor` | Convert PDF page colors, images, shadings, and groups to `gray`, `rgb`, or `cmyk` (`-c`) or an ICC profile (`--profile <icc>`), with optional `--strip-output-intents` and `-r <dpi>`. |
| `trim` | Crop page boxes (`-b mediabox\|cropbox\|bleedbox\|trimbox\|artbox`, `-m <margins>`) and physically remove clipped content streams outside the box (`-e` invert/exclude, `-f` fallback to MediaBox, `--keep-content`). |
| `trace` | Dump deterministic XML `DisplayList` drawing events and statistics (`-o <file>`, `-b`/`--bbox`, `-d` stats, `-W`/`-H`/`-S`/`-U`/`-X`, `-p <pw>`). |
| `grep` | Parallel text, exact, regex, and OCR-aware fuzzy search across pages and multiple files. Flags: `-i`/`-I`, `-r`/`--regex`, `-E`/`--exact`, `-F`/`--fixed-strings`, `--fuzzy [max_edits]`, `-a`, `-v`, `-b`/`--bbox`, `-S` (ignore diacritics), `-w`, `--keep-lines`/`--keep-paragraphs`/`--keep-hyphens`, `--index <file>` (trigram index), `-c`, `-l`, `-n`, `-o`, `-H`/`--no-filename`, `-m <N>`, `-q`, `-O <stext-opts>`, `--order <auto\|stream\|layout\|visual\|tags>`, `-P <pages>`, `-T <threads>`. |
| `cmapdump` | Validate Adobe CMap files and compile into compact Rust (`-F rust`), binary (`-F bin`, `RCM1`), or JSON (`-F json`) tables (`-o <file>`, `-I <include-dir>`). |
| `barcode` | Encode (`-c` / `--content`) or decode (`-d`) all **21** 1D and 2D symbologies (`BarcodeFormat::cli_name()`). Flags: `-F <fmt>`, `-o <path\|->`, `--stdout`, `-q`/`--quiet-zone`/`--no-quiet-zone`, `-t`/`--hri <none\|below\|above>`, `-r <dpi>`, `-R <auto\|cardinal\|upright>`, `-e <ecc>`, `-s <scale>`, `--bar-height`, `--addon`, `--eci`, `--checksum`, `--aztec`, `--dm-shape`, `--maxicode-mode`, `--pdf417-cols`, `--effort`, `--binarizer`, `--max <N>`, `--fg`/`--bg`, `--gs1`, `--full-ascii`, `--stacked`, `--list-formats`. |
| `run` | Execute sandboxed JavaScript scripts (`<script.js>`), inline expressions (`-e`), or interactive REPL (`-i`) with `globalThis.rupdf`. Flags: `--sandbox`, `--allow-dir <dir>`, `--max-steps <N>`, `--max-memory <MB>`, `--max-depth <N>`, `--font-dir`, `--cmap-dir`. |

### Extended Document Commands (24)

| Command | Aliases | Purpose & Key Flags |
|---|---|---|
| `compare` | — | Parallel text + visual diff between two documents (exit `3` on diff). Flags: `-m both\|text\|visual`, `-r <dpi>`, `--tolerance <0..255>`, `--min-cluster <N>`, `--shift <0..4>`, `--diff-dir <dir>`, `--keep-whitespace`, `-p <pw>`, `--password-right <pw>`, `--pages <range>`. |
| `validate` | — | Validate PDF syntax plus PDF/A (`--pdfa 1b\|1a\|2b\|2u\|2a\|3b\|4\|4e\|4f`), PDF/UA (`--pdfua 1\|2`), extended levels (`--level 1a\|2a\|3a\|3u\|4e\|4f\|wtpdf\|wtpdf-reuse\|pdfx-1a\|pdfx-3\|pdfx-4`), declarative JSON `--policy <json>`, and `--fix-metadata -o <out.pdf>` (exit `3` on violations). |
| `ocr` | — | Run selective (`--scope textless-regions\|textless-pages\|all`) or full parallel OCR with local `.rten` / Safetensors models (`-d <dir>`, never downloads). Flags: `-o <file>`, `-F <ocr.pdf\|ocr.txt\|...>`, `-l <langs>`, `--engine auto\|ocrs\|neural\|template`, `--template-ocr`, `--font <ttf>`, `--ignore-invisible`, `--min-chars`, `--min-confidence`, `--binarize auto\|otsu\|sauvola\|niblack`, `--no-deskew`, `--no-orientation`, `--ctc-beam <N>`, `-r <dpi>`, `-T <threads>`. |
| `form` | `xfdf` | Export (`-e`, default) or import (`-i <data>`) AcroForm field values and annotations as XFDF (`--xfdf`) or FDF (`--fdf`). Flags: `-o <path>`, `--fields-only`, `--annots-only`, `--href <path>`, `-p <pw>`. |
| `attach` | `portfolio` | Manage `/Names /EmbeddedFiles`, `/AF` associated files, `/EFF` password-protected attachments, Factur-X/ZUGFeRD/XRechnung/Order-X invoices, and `/Collection` portfolios. Flags: `-l`, `-a <file>`, `--name`, `--mime`, `--desc`, `--af`, `--protect-password`, `--protect-filter`, `--read-protected`, `-d <name>`, `-x <dir>`, `--embed-invoice <xml>`, `--invoice-standard`, `--invoice-profile`, `--portfolio <layout>`, `-o <out.pdf>`. |
| `assemble` | — | Page imposition and geometry suite with 11 actions: `nup`, `booklet`, `overlay`, `underlay`, `resize`, `flatten-rotation`, `cut`, `ndown`, `image-page`, `collect`, `copy-page`. Run `rupdf assemble <action> -h` for per-action flags. |
| `split` | — | Split a PDF by fixed page count (`--every <N>`), outline depth (`--bookmarks [depth]`), or maximum chunk byte size (`--max-bytes <size>`). Flags: `--output-dir <dir>`, `--prefix <name>`, `-p <pw>`. |
| `stamp` | — | Apply, list (`--list`), or cleanly remove (`--remove [id\|all\|bates\|header-footer]`) text/image/PDF stamps, watermarks, headers (`--header`), footers (`--footer`), and Bates numbers (`--bates`, `--bates-suffix`, `--bates-digits`, `--bates-start`). Flags: `--underlay`, `--opacity`, `--rotation`, `--font-size`, `--color`, `--scale`, `--anchor`, `--pages`, `--id`, `-o <out.pdf>`. |
| `redact` | — | Preview (`--preview`) or permanently redact content streams matching `--text`, `--regex`, `--pii <email,card,ssn,phone,iban,ipv4,all>`, or `--rect <page:x0,y0,x1,y1>` with optional `--overlay <label>`. Normalizes straight/curly quotes (`'`/`’`/`‘`, `"`/`“`/`”`), dashes (`-`/`–`/`—`/`‐`), wide letter spacing, and soft hyphens (`U+00AD`). Scrubs link destination names (`/Dest`, `/Dests`, `/Names/Dests`, `/A`), stream-valued form `/V`/`/DV`/`/RV` fields, signature `/Reason`, article `/Title`, `/URI /Base`, `/Collection` fields, OCG layer names, page labels, and JPEG `COM`/EXIF/XMP/IPTC comments. Reports `uninspected_attachments` warnings naming `rupdf attach --remove <name>`, removes **every** attachment (text, Office, zip, gzip, PDF, images) under **`--scrub-attachments`**, warns on shared raster images, and runs a **mandatory post-save re-open scan** across every string, every non-standard PDF Name, decoded streams, and raw image streams. Deletes the output and fails with exit code **`1`** if any term survives verification, or returns exit code **`3`** if `0` matches occur (without `--allow-empty`) or uninspected attachments remain. |
| `pdfa` | `pdfa-convert` | Convert an existing PDF toward PDF/A conformance (`--level 1b\|1a\|2b\|2u\|2a\|3b\|3u\|3a\|4\|4e\|4f`, `--icc <profile>`, `--title`, `--lang`, `--keep-actions`, `-o <out.pdf>`) with atomic staging and PDF/UA preservation when tagged *(verify critical archives with external `veraPDF`)*. |
| `pdfua` | — | Guided PDF/UA remediation workflow (`--level 1\|2`, `--lang`, `--title`, `--force`, `--report <todo.json>`, `--answers <todo.json>`, `-o <out.pdf>`). Normalizes heading levels, upgrades tags to PDF 2.0 namespaces and `/SD` destinations for `--level 2`, preserves existing author alt text under `--force`, checks built-in PDF/UA rules, and stamps `pdfuaid` XMP only when zero open items remain (exits `0` ready, `3` incomplete). |
| `tag` | — | Assistively auto-tag untagged PDFs (`--auto`, `--force`) without inventing picture alt text, export missing descriptions (`--report <todo.json>`), apply human answers (`--answers <todo.json>`, supporting `/Alt`, `mark_artifact` MCID rewrite, roles, language, and title), set `/Lang` (`--lang`) or `/Title` (`--title`), edit `/Alt` (`--set-alt <id=text>`) and roles (`--set-role <id=role>`), or dump the tree (`--dump`). |
| `json` | — | Lossless PDF &harr; JSON (`--to-json`, `--from-json`, `--update-from-json <patch>`, `--decoded`, `--compact`), human-editable QDF (`--qdf`, `--fix-qdf`), Annex F linearization verification (`--check-linearization`, exit `3`), and inline-image externalization (`--externalize-inline-images`). |
| `multifill` | — | Batch-fill an AcroForm template PDF from CSV or JSON records (`-d <records.csv\|json>`, `-F csv\|json`, `-o <filled-%d.pdf>`, `--flatten`, `--flatten-all`, `--strict`). |
| `chunks` | — | Extract heading-contextualized RAG chunks (`-F json`) or coordinate text formats (`tsv`, `bbox-layout`, `hocr`, `alto`, `exact-html`). Flags: `--max-tokens <N>`, `--overlap <N>`, `--fixed-size`, `--strip-headers`, `--clip <x0,y0,x1,y1>`, `--order <auto\|stream\|layout\|visual\|tags>`, `-o <path>`. |
| `job` | — | Execute a batch JSON pipeline of CLI commands (`rupdf job pipeline.json`, supports `"continue_on_error": true` and nested job depth guards). |
| `completions` | — | Generate shell tab-completion scripts (`rupdf completions <bash\|zsh\|fish\|powershell> [-o <file>] [--program <name>]`). |
| `debug-layout` | — | Render a visual PNG overlay highlighting detected words, lines, blocks, and tables (`rupdf debug-layout -r 144 -o overlay.png input.pdf [page]`). |
| `edit` | — | Direct PDF content & metadata editor with 10 subcommands: `objects`, `replace-text` (supports `--find`, `--replace`, `--pages <range>`, `--ignore-case`), `insert-text`, `insert-html`, `insert-image`, `autolink`, `layers`, `embed-fonts`, `page-labels`, `named-dest`. |
| `template` | — | Render Mustache-style HTML (`--html <tpl.html>`) or DOCX (`--docx <tpl.docx>`) templates from JSON (`-d <data.json>` / `--data-json <json>`) directly to HTML, DOCX, or `.pdf`. |
| `pdfx` | — | Prepare and validate prepress PDF/X-1a, PDF/X-3, or PDF/X-4 (`-l 1a\|3\|4`, `--icc <profile>`, `--condition`, `--registry`, `--trapped true\|false`, `-o <out.pdf>`). |
| `intel` | — | Run document intelligence: semantic layout classification (`--layout`), vector chart-to-table (`--charts`), form/invoice key-value pairs (`--kv`), and MathML formula extraction (`--mathml`). |
| `xfa` | — | Inspect (`list`), export `<xfa:datasets>` XML (`export`), or render (`render` to HTML or PDF) XFA forms with repeatable `--set <path=value>` overrides. |
| `raster` | `rupdf-raster` | Multicall entry point to the streaming/banded printer rasterizer (`rupdf raster [options] <file> [pages...]`), identical to invoking `rupdf-raster`. |

### Conversion Presets (`rupdf convert --preset`)

Use `--preset <name>` on `rupdf convert` to select goal-oriented output defaults in one flag (combinable with explicit `-F` / `-O` overrides):

| Preset | Target Workflow | Default Behavior |
|---|---|---|
| `archive` | Long-term archival | Converts toward `PDF/A-2b` (`--pdfa 2b`) |
| `print` | Prepress / print production | High-resolution `300 DPI` / CMYK or `PDF/X-4` print defaults |
| `web` | Fast web delivery | Linearized, compressed PDF or positioned HTML |
| `rag` | LLM / Retrieval-Augmented Generation | Semantic Markdown or heading-aware JSONL chunks |
| `editable` | Editable Office round-trip | Editable `DOCX`, `XLSX`, or `PPTX` output |

```bash
# Convert a Word report into an archival PDF/A-2b document
rupdf convert --preset archive -o report-archive.pdf report.docx

# Export a PDF page to vector EPS (EPSF-3.0) or rasterize an EPS graphic to PNG
rupdf convert -F eps -o diagram.eps chart.pdf 1
rupdf draw -r 300 -o diagram.png diagram.eps

# Server-safe text extraction in stream order preserving line-end hyphens
rupdf --timeout 15 --strict-warnings draw -F txt --order stream --keep-hyphens -o out.txt untrusted.pdf

# Redact PII and scrub embedded attachments so no uninspected files remain
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

## Banded Printer Rasterizer (`rupdf-raster` / `rupdf raster`)

`rupdf-raster` (also invocable via `rupdf raster` or a `rupdf-raster` symlink to `rupdf`) renders arbitrarily large pages at high print resolutions (300–1200+ DPI) in bounded horizontal scanline bands so peak memory stays strictly capped.

```bash
rupdf-raster [options] <file> [pages...]
rupdf raster [options] <file> [pages...]
```

### Supported `rupdf-raster` Output Formats (`-F`)

`pwg`, `urf`, `pcl`, `pclm`, `ps`, `pam`, `png`, `pbm`, `pkm`, `pnm`, `pgm`, `ppm`, `psd`, `tiff`.

### Options

| Flag | Description |
|---|---|
| `-o <path>` | Output file path (`%d` per-page pattern, `-` for stdout, or `/dev/null`). |
| `-F <format>` | Target printer/raster format (inferred from `-o` if omitted). |
| `-r <dpi[,ydpi]>` | Target resolution in DPI (default `300`, supports non-square X/Y DPI). |
| `-w <in>` / `-h <in>` | Physical media width and height in inches. |
| `-f` | Fit page content to target `-w` / `-h` media dimensions. |
| `-c <space>` | Colorspace: `mono`, `gray`, `rgb`, `rgba`, `cmyk`. |
| `-A <bits>` | Anti-aliasing bits (`0..8`, or split `graphics/text` such as `0/8`). |
| `-B <rows>` | Band height in scanlines. |
| `-M <bytes>` | Maximum band memory budget (e.g. `16M`). |
| `-R <deg\|auto>` | Clockwise rotation in degrees, or `auto` to match paper aspect ratio. |
| `-G <gamma>` | Gamma correction (`sample^(1/gamma)`) applied to rendered bands. |
| `-T <threads>` | Worker threads for parallel band rendering. |
| `-P` | Overlap page interpretation with band rasterization. |
| `-L` | Low-memory mode. |
| `-i` | Ignore per-page errors and continue to remaining pages. |
| `-W` / `-H` / `-S` / `-U` / `-X` | Reflowable page width/height/font-size/user-CSS/disable-document-CSS. |
| `-O <options>` | Comma-separated printer/raster options. |
| `--overprint <0\|1\|2>` | Overprint mode: `0` off, `1` on, `2` simulate. |
| `-s <t\|m\|5>` | Print stats: `t` timing, `m` memory/band summary, `5` SHA-256 digest. |
| `-p <password>` | Password for encrypted PDFs. |
| `-q` / `--json` | Quiet mode / emit structured JSON rasterization report. |

### Example: 600-DPI Banded PWG Raster with Memory Budget & SHA-256 Digest

```bash
rupdf-raster -r 600 -w 8.5 -h 11 -f -c rgb -M 16M -F pwg -s tm5 --json \
  -o spool.pwg brochure.pdf 1-4
```
