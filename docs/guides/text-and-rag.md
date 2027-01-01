# Text Extraction, Tables, OCR, Document Intelligence & RAG

RuPDF's `rupdf-stext`, `rupdf-output`, and `rupdf-ocr` crates turn visually laid-out pages into clean reading-order text, scored tables, and heading-contextualized RAG chunks. They also produce searchable OCR PDFs and structured intelligence, including layout blocks, charts, key-value pairs, and MathML.

---

## Structured Text (`stext`) & Reading Order

`TextPage` organizes extracted characters into spans, lines, blocks, structure trees, and tables while tracking font metrics, styles (underline, strikeout, highlight, synthetic bold), and oriented character quads.

### Reading-Order Modes (`ReadingOrder` / `--order`)

Pass `--order <auto|stream|layout|visual|tags>` directly on `rupdf draw`, `rupdf convert`, `rupdf grep`, or `rupdf chunks` (or `reading-order=<mode>` inside `-O`) to control text ordering:

| Mode | Option / CLI Value | Behavior |
|---|---|---|
| `ReadingOrder::Automatic` | `reading-order=auto` / `--order auto` *(default)* | Uses PDF logical structure tags (`/StructTreeRoot`) when most of the page is tagged. Otherwise picks **per page** between content-stream paint order and geometric layout order, ignoring running headers, footers, and narrow marginal notes when measuring column jumps. |
| `ReadingOrder::Layout` | `reading-order=layout` / `--order layout` / `--order visual` | Reconstructs multi-column flow, sidebars, footnotes, headers, and footers purely from page geometry. |
| `ReadingOrder::Tags` | `reading-order=tags` / `--order tags` | Strictly follows PDF structure tree order regardless of coverage. |
| `ReadingOrder::Stream` | `reading-order=stream` / `--order stream` | Preserves plain content-stream paint order directly without geometric re-sorting (dot leaders and top/bottom page numbers are preserved by default unless `--strip-headers` is explicitly enabled). |

```bash
# Extract text in plain PDF content-stream order while keeping line-end hyphens
rupdf draw -F txt --order stream --keep-hyphens -o raw-order.txt report.pdf
```

Pass `--keep-hyphens` on `rupdf draw`, `rupdf convert`, or `rupdf grep` to disable automatic line-end dehyphenation when preserving exact line breaks matters. By default, RuPDF joins broken words while preserving compounds that also appear hyphenated mid-line.

Key extraction switches in `StextOptions` (and `-O` option strings):

- **`StextOptions::semantic()`.** Enables `preserve_images`, `paragraph_break`, `dehyphenate`, `collect_styles`, `clip`, and `table_hunt` for Markdown/HTML/DOCX/RAG reconstruction.
- **`recover_text` (`recover-text`).** Recovers missing `/ToUnicode` mappings by matching glyph outline fingerprints against bundled reference fonts.
- **`clip_rect` (`clip-rect=x0:y0:x1:y1`).** Restricts extraction to a specific page region.

---

## Multi-Strategy Scored Table Detection

RuPDF includes five table detection strategies (`TableStrategy`) returning each detected `Table` together with a multi-dimensional quality score (`overall`, `alignment`, `completeness`, `ruling_support`, `regularity`):

| Strategy | Best For |
|---|---|
| `Auto` | Evaluates candidates and automatically selects the highest-scoring extraction per table. |
| `Lattice` | Ruled tables with explicit horizontal and vertical vector lines/borders. |
| `Stream` | Borderless financial/scientific tables inferred from column whitespace alignment. |
| `Grid` | Regular uniform grid layouts. |
| `Hybrid` | Partially ruled tables (e.g. header divider lines without vertical borders). |

Tables can be exported as CSV (`rupdf convert -F csv`), Excel (`-F xlsx`), OpenDocument Spreadsheet (`-F ods`), Markdown (`-F md`), or JSON via `rupdf-mcp` (`rupdf_extract_tables`). Multi-page tables can be merged programmatically with `rupdf::join_tables`.

---

## Heading-Contextualized RAG Chunking & Header/Footer Stripping

Preparing documents for Retrieval-Augmented Generation (RAG) requires clean prose without repeating page headers/footers and with section context preserved on every chunk.

`rupdf chunks` (and `rupdf_output::extract_rag_chunks` / MCP `rupdf_extract_chunks`) provides:

- **Heading-aware splitting (`ChunkBoundary::HeadingAware`).** Respects section headings and attaches `heading_path` (e.g. `["2. Architecture", "2.1 Caching"]`) to every chunk, or packs strictly by token budget (`--fixed-size`).
- **Overlap & provenance.** Configurable `--max-tokens` (default `512`), `--overlap` (default `64`), `page_start` / `page_end`, `token_estimate`, and exact page-space `bboxes` for citation highlighting.
- **Running header & footer stripping (`--strip-headers`).** Detects repeated top/bottom margin lines across pages (`detect_running_headers_footers`) and strips them before chunking or text export (`strip_running_headers_footers`).

### Coordinate & Archival Text Exports (`rupdf chunks -F`)

| Format (`-F`) | Description |
|---|---|
| `json` *(default)* | Heading-contextualized RAG chunks with token estimates and bounding boxes. |
| `tsv` | Tab-separated word table with page, block, line, coordinates, and text. |
| `bbox-layout` | XHTML annotated with per-word bounding boxes. |
| `hocr` | Standard hOCR HTML/XML with `ocr_page`, `ocr_carea`, `ocr_line`, `ocrx_word` spans. |
| `alto` | Library of Congress ALTO v4 XML layout representation. |
| `exact-html` | Absolute-positioned HTML faithfully preserving text placement. |

```bash
# Heading-aware RAG chunks with repeated headers/footers removed
rupdf chunks --strip-headers --max-tokens 512 --overlap 64 -o chunks.json report.pdf

# Export ALTO v4 XML or word-level TSV
rupdf chunks -F alto -o report.alto.xml report.pdf
rupdf chunks -F tsv -o words.tsv report.pdf

# Visually inspect detected words, lines, blocks, and tables on page 1
rupdf debug-layout -r 144 -o debug-p1.png report.pdf 1
```

---

## Search: Exact, Normalized, Regex, Fuzzy & Trigram Indexing

RuPDF supports four search modes across `rupdf grep`, `Document::search_all`, and MCP `rupdf_search`:

1. **Normalized Text (`NeedleSyntax::Text`).** Matches ligatures, typographic quotes/dashes, full/halfwidth forms, and optional case/diacritic folding (`--ignore-diacritics`, `--whole-words`).
2. **Exact Literal (`NeedleSyntax::Exact`).** Matches literal Unicode characters (`-E` / `-F`).
3. **Regular Expression (`NeedleSyntax::Regexp`).** Full regex search (`-r`).
4. **OCR-Aware Fuzzy Search (`search_fuzzy` / `--fuzzy [max_edits]`).** Weighted edit distance incorporating common OCR confusion pairs (`0`/`O`, `1`/`l`/`I`, `rn`/`m`, etc.) via `OcrConfusionWeights::Enabled`.

For repeated searches over large multi-thousand-page documents, build a persistent trigram **`SearchIndex`** (`Document::build_search_index` or `rupdf grep --index idx.bin`) to skip pages that cannot match:

```bash
# Build/use a persistent trigram index and return match quads as JSON
rupdf grep --index manual.idx -i -b --json "certificate chain" manual.pdf

# OCR-aware fuzzy search tolerating up to 2 edits
rupdf grep --fuzzy 2 -n -b "modern systems" scanned.pdf
```

---

## Pure-Rust OCR (`ocrs` + `rten`) & Selective OCR

`rupdf-ocr` performs optical character recognition in 100% safe pure Rust with **zero C/C++ FFI** and **zero automatic network downloads**:

- **Pluggable engines (`--engine`):**
  - **`ocrs` (`OcrsEngine`).** Pure-Rust `ocrs` + `rten` neural text detection and recognition using local `.rten` model files (`DEFAULT_DETECTION_MODEL_FILE`, `DEFAULT_RECOGNITION_MODEL_FILE`) placed in `-d <model-dir>`.
  - **`neural` (`NeuralOcrEngine`).** Pure-Rust `Safetensors` neural runtime (`Conv2d`, `BatchNorm2d`, `LayerNorm`, `BiLSTM`, `MultiHeadAttention`, greedy & prefix beam-search CTC decoding with `--ctc-beam`).
  - **`template` (`TemplateOcrEngine`).** Explicit-only (`--template-ocr`) synthetic offline template engine for testing without `.rten` model weights.
- **Preprocessing & layout:** Otsu, Sauvola, and Niblack binarization (`--binarize`), automatic skew detection & deskewing (`--no-deskew`), 0°/90°/180°/270° orientation detection (`--no-orientation`), connected components, RLSA, and recursive XY-cut segmentation.
- **Selective OCR (`--scope`):**
  - **`textless-regions` *(default)*.** Runs OCR **only** on scanned image regions of hybrid pages while preserving existing native vector text.
  - **`textless-pages`.** Runs OCR only on pages that have fewer than `--min-chars` native characters.
  - **`all`.** Runs OCR across every page.
- **7 OCR outputs (`-F`):** `ocr.pdf` (searchable PDF adding an invisible `3 Tr` text layer), `ocr.txt`, `ocr.html`, `ocr.xhtml`, `ocr.stext`, `ocr.stext.json`, `ocr.trace`.

```bash
# Turn a scanned PDF into a searchable PDF using local .rten models
rupdf ocr -d ./ocr-models -l eng --scope textless-regions -r 300 \
  -F ocr.pdf -o searchable.pdf scanned.pdf
```

---

## Document Intelligence (`rupdf intel`)

Extract higher-level structured semantics from documents in one command or via MCP `rupdf_intel`:

| Feature | Flag | Rust API | Output |
|---|---|---|---|
| **Layout Classification** | `--layout` | `rupdf_ocr::LayoutClassifier` | Classified blocks (`Title`, `Heading`, `Paragraph`, `List`, `Table`, `Figure`, `Caption`, `Header`, `Footer`, etc.) with bboxes & confidence |
| **Chart-to-Table** | `--charts` | `extract_charts_from_display_list` | Extracts vector bar, line, and pie charts back into structured `headers` and data `rows` |
| **Key-Value Extraction** | `--kv` | `extract_key_value_pairs` | Extracts form and invoice `key` / `value` pairs with confidence scores |
| **MathML Formulas** | `--mathml` | `rupdf_stext::extract_mathml_from_page` | Extracts mathematical formulas as MathML with `latex_fallback` |

```bash
rupdf intel --layout --charts --kv --mathml --json financial-report.pdf 1-5
```
