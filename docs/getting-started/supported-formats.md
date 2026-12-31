# Supported Formats

RuPDF detects input documents automatically by **magic bytes first**, then **ZIP container structure or MIME entries**, then **XML/HTML prologs**, and finally by **filename extension or MIME hint** (`DocumentFormat::detect`). Every opened document shares the unified `Document`, `Page`, and `DisplayList` pipeline. From there, any page can be rendered, searched, or converted to all **35 `OutputFormat` writers**, plus 7 OCR outputs and 6 RAG/layout text formats.

## Input Formats (29 `DocumentFormat` Variants)

All 29 variants defined in `rupdf_core::DocumentFormat` (non-exhaustive):

### Fixed-Layout Formats

| Variant | Extensions | MIME Types | Detection & Capabilities |
|---|---|---|---|
| `Pdf` | `.pdf` | `application/pdf`, `application/x-pdf` | `%PDF-` header (scanned within first 1,024 bytes). PDF 1.0–2.0, XRef repair, encryption, forms, annotations, layers (OCG), signatures, XFA, PDF/A/UA/X |
| `Xps` | `.xps`, `.oxps` | `application/oxps`, `application/vnd.ms-xpsdocument` | ZIP containing `.fdseq` or `.fpage` parts. Fixed-page vector & text rendering |
| `Svg` | `.svg` (`.svgz` via `Gzip`) | `image/svg+xml`, `image/svg` | Root `<svg>` element. Vector paths, gradients, text, masks, and rasterized SVG pixel filters |
| `Eps` | `.eps`, `.epsi`, `.epsf` | `application/postscript`, `image/x-eps` | ASCII `%!PS-Adobe-` + `EPSF` header or binary DOS EPSF magic (`0xC5 0xD0 0xD3 0xC6`). Pure-Rust bounded PostScript graphics subset reader storing construction-time CTM coordinates (`moveto`/`rlineto`/`arc`/`show`), RGB/CMYK/Gray/`Separation` colors, clipping, fonts/text, filtered single- and multi-plane `image`/`colorimage` (`ASCII85Decode`, `RunLengthDecode`, `ASCIIHexDecode`, `FlateDecode`, `LZWDecode`), `copy`, `cvrs`, prolog stack/dict/array ops, and bounded control flow honoring `Limits` &amp; `CancelToken`. Unsupported operators or `eexec` fonts refuse cleanly while naming the operator |
| `DjVu` | `.djvu`, `.djv` | `image/vnd.djvu`, `image/x-djvu` | `AT&TFORM` container signature. Starting in `v0.1.0-beta.5`, uses the authentic DjVu v3 ZP-coder verified against `DjVuLibre` (`INFO`, `BZZ`, `IW44` `BG44`/`FG44`, `BGjp`, `TXTa`/`TXTz`, multi-page `DIRM`). Bi-level `Sjbz` `JB2` scanned pages remain unsupported and return a clean error |
| `Ofd` | `.ofd` | `application/ofd`, `application/vnd.ofd` | ZIP containing `ofd.xml`. GB/T 33190 Open Fixed-layout Document |
| `Cbz` | `.cbz`, `.cbt`, `.cbr`, `.cb7`, `.zip`, `.tar`, `.rar`, `.7z`, `.cab` | `application/vnd.comicbook+zip`, `application/x-cbz`, `application/x-cbt`, `application/x-cbr`, `application/x-cb7`, etc. | Archive signatures (`PK`, `ustar`, `Rar!`, `7z`, `MSCF`) containing naturally sorted page images (`7z` gated by `sevenz` feature) |
| `Image` | `.png`, `.jpg`/`.jpeg`/`.jpe`/`.jfif`, `.gif`, `.tif`/`.tiff`, `.webp`, `.bmp`/`.dib`, `.jp2`/`.j2k`/`.j2c`/`.jpc`/`.jpf`/`.jpx`, `.jxl`, `.jxr`/`.hdp`/`.wdp`, `.jb2`/`.jbig2`, `.avif`, `.psd`/`.psb`, `.pnm`/`.pbm`/`.pgm`/`.ppm`/`.pam`/`.pfm`, `.pkm` | `image/*` | 17 fixed binary signatures plus WebP RIFF, BMP/OS2, AVIF `ftyp`, and Netpbm `P1`–`P7`/`PF`/`Pf`. Multi-page TIFF &amp; BigTIFF supported *(AVIF probes ISOBMFF/`av1C` metadata, while compressed AV1 pixel decode returns an explicit `Unsupported` error rather than a blank page)* |

### Reflowable E-Book, Markup & Document Formats

| Variant | Extensions | MIME Types | Detection & Capabilities |
|---|---|---|---|
| `Epub` | `.epub` | `application/epub+zip` | Uncompressed ZIP `mimetype` or `META-INF/container.xml`. EPUB 2 & EPUB 3 chapters, CSS, TOC, embedded fonts |
| `Mobi` | `.mobi`, `.azw`, `.azw3`, `.prc`, `.pdb` | `application/x-mobipocket-ebook`, `application/vnd.amazon.ebook`, `application/vnd.amazon.mobi8-ebook` | PalmDB `BOOKMOBI` / `TEXtREAd` type/creator at bytes `60..68`. MOBI6 & KF8/AZW3 |
| `Fb2` | `.fb2` | `application/x-fictionbook+xml`, `text/fb2+xml` | Root `<FictionBook>` XML element. Chapters, notes, cover images |
| `Html` | `.html`, `.htm` | `text/html` | `<!DOCTYPE html>`, `<html>`, or browser-style HTML fragments. HTML5 + CSS + Taffy layout |
| `Xhtml` | `.xhtml`, `.xht` | `application/xhtml+xml` | XML declaration or `http://www.w3.org/1999/xhtml` namespace |
| `Markdown` | `.md`, `.markdown`, `.mkd`, `.mdown` | `text/markdown`, `text/x-markdown` | Extension/MIME hint. Headings, lists, tables, code blocks, images |
| `Text` | `.txt`, `.text`, `.log` | `text/plain` | UTF-8/UTF-16 text fallback. Configurable line wrapping via `LineMode` |
| `Chm` | `.chm` | `application/vnd.ms-htmlhelp`, `application/x-chm` | `ITSF` header signature. Microsoft Compiled HTML Help topics & TOC |
| `Rtf` | `.rtf` | `application/rtf`, `text/rtf` | Leading `{\rtf` signature. Formatted text, tables, styles |
| `Eml` | `.eml` | `message/rfc822` | RFC 5322 email headers, MIME multipart HTML/plain body, attachments |

### Office Formats (Modern & Legacy)

| Variant | Extensions | MIME Types | Detection & Capabilities |
|---|---|---|---|
| `Docx` | `.docx`, `.docm`, `.dotx`, `.dotm` | `application/vnd.openxmlformats-officedocument.wordprocessingml.*` | ZIP with `word/` entries. Styles, tables, headers/footers, tracked changes (`Accept`/`Reject`/`ShowMarkup`), comments |
| `Xlsx` | `.xlsx`, `.xlsm`, `.xltx`, `.xltm` | `application/vnd.openxmlformats-officedocument.spreadsheetml.*` | ZIP with `xl/` entries. Multi-sheet tables, formulas, print settings, auto-landscape scaling, wide-column PDF pagination, and optional hidden sheets |
| `Pptx` | `.pptx`, `.pptm`, `.ppsx`, `.ppsm`, `.potx`, `.potm` | `application/vnd.openxmlformats-officedocument.presentationml.*` | ZIP with `ppt/` entries. Slides, charts, master footers/dates/slide numbers, speaker notes (`after`/`slide`/`omit`), and optional hidden slides |
| `Odt` | `.odt`, `.ott` | `application/vnd.oasis.opendocument.text*` | ZIP `mimetype`. OpenDocument Text with tracked changes and comments |
| `Ods` | `.ods`, `.ots` | `application/vnd.oasis.opendocument.spreadsheet*` | ZIP `mimetype`. OpenDocument Spreadsheet with fast empty-cell trimming, print settings, and wide-column PDF pagination |
| `Odp` | `.odp`, `.otp` | `application/vnd.oasis.opendocument.presentation*` | ZIP `mimetype`. OpenDocument Presentation with charts, footers, slide numbers, and speaker notes |
| `Hwpx` | `.hwpx` | `application/hwp+zip`, `application/vnd.hancom.hwpx` | ZIP `mimetype` or `contents/content.hpf`. Hancom Office HWPX supporting both package-root and manifest-relative section paths |
| `Doc` | `.doc` | `application/msword` | Compound File Binary (CFB) legacy Microsoft Word |
| `Xls` | `.xls` | `application/vnd.ms-excel` | CFB / BIFF8 legacy Microsoft Excel with wide-column PDF pagination |
| `Ppt` | `.ppt` | `application/vnd.ms-powerpoint` | CFB legacy Microsoft PowerPoint with charts, footers, and slide numbers |

### Transparent Compression Wrapper

| Variant | Extensions | MIME Types | Behavior |
|---|---|---|---|
| `Gzip` | `.gz`, `.gzip`, `.svgz`, `.tgz` | `application/gzip`, `application/x-gzip` | `\x1F\x8B` magic bytes. Transparently unwraps up to 4 nested gzip layers (respecting `Limits::max_decoded_stream`), inspects RFC 1952 `FNAME`, and re-detects the inner format |

!!! info "Standalone HTML/SVG Sibling Resources"
    When opening a standalone `.html` or `.svg` file from disk via `Document::open`, RuPDF automatically attaches the file's parent directory as a read-only `FolderArchive` so relative `<img>` and `<link rel="stylesheet">` assets resolve locally. Nothing is ever fetched from the network.

---

## Output Formats (35 `OutputFormat` Writers + OCR & RAG)

All 35 variants defined in `rupdf_output::OutputFormat` (written via `rupdf::create_writer`, `rupdf::convert_document`, `rupdf convert`, or `rupdf draw -F <name>`):

### Raster & Prepress Image Writers (12)

| Variant | CLI Names / Extensions | Media Type | Notes |
|---|---|---|---|
| `Png` | `png` | `image/png` | Lossless 8/16-bit RGB, Gray, or RGBA, one page per file (`%d` pattern) |
| `Jpeg` | `jpeg`, `jpg`, `jpe` | `image/jpeg` | Configurable `quality` (`1..=100`), one page per file |
| `Jpeg2000` | `jp2`, `jpeg2000`, `jpx` | `image/jp2` | Pure-Rust JPEG 2000 output, one page per file |
| `Tiff` | `tiff`, `tif` | `image/tiff` | Supports multi-page or per-page output |
| `Psd` | `psd` | `image/vnd.adobe.photoshop` | Adobe Photoshop raster with spot/CMYK channels |
| `Pnm` | `pnm` | `image/x-portable-anymap` | Auto-selects PGM (gray) or PPM (RGB) |
| `Pgm` | `pgm` | `image/x-portable-graymap` | 8-bit binary grayscale Netpbm (`P5`) |
| `Ppm` | `ppm` | `image/x-portable-pixmap` | 8-bit binary RGB Netpbm (`P6`) |
| `Pam` | `pam` | `image/x-portable-arbitrarymap` | Portable Arbitrary Map (`P7`) supporting alpha, CMYK, and spot separations |
| `Pbm` | `pbm` | `image/x-portable-bitmap` | 1-bit monochrome bitmap (`P4`) |
| `Pkm` | `pkm` | `image/x-portable-arbitrarymap` | 1-bit-per-ink CMYK halftone bitmap |
| `Cbz` | `cbz` | `application/vnd.comicbook+zip` | Multi-page ZIP archive containing rendered page images |

### Printer Raster & Vector Writers (8)

| Variant | CLI Names / Extensions | Media Type | Notes |
|---|---|---|---|
| `Pdf` | `pdf` | `application/pdf` | Native `PdfWriter` covering `PDF 1.4`–`2.0`, outlines, links, page labels, font subsetting, and beta/evolving PDF/A (`1b`–`4f`) and PDF/UA (`1`/`2`) output listed in [Supported Profiles](../guides/pdf-standards.md#supported-profiles) *(verify critical archival or accessible files with external `veraPDF`)* |
| `Svg` | `svg` | `image/svg+xml` | Scalable vector output with text, paths, clips, and embedded images |
| `Eps` | `eps`, `epsi`, `epsf` | `image/x-eps` | Valid single-page `%!PS-Adobe-3.0 EPSF-3.0` with exact `%%BoundingBox` / `%%HiResBoundingBox`, vector paths, fills/strokes, and images |
| `Pwg` | `pwg` | `image/pwg-raster` | PWG Raster for IPP Everywhere printers (banded streaming via `rupdf-raster`) |
| `Urf` | `urf` | `image/urf` | Apple Raster (AirPrint) streaming printer output |
| `Pcl` | `pcl` | `application/vnd.hp-PCL` | HP PCL 5 printer stream |
| `Pclm` | `pclm` | `application/PCLm` | PCLm PDF-subset strip-based printer format |
| `PostScript` | `ps`, `postscript` | `application/postscript` | PostScript page image output |

### Text, Structured Data & Debug Writers (9)

| Variant | CLI Names / Extensions | Media Type | Notes |
|---|---|---|---|
| `Text` | `text`, `txt` | `text/plain` | Reading-order UTF-8 plain text |
| `FlatText` | `flat`, `flat-text`, `flattext` | `text/plain` | Flattened text, one line per page |
| `Html` | `html`, `htm` | `text/html` | Positioned HTML keeping visual line placement |
| `Xhtml` | `xhtml` | `application/xhtml+xml` | Semantic flowing XHTML with paragraphs, headings, lists, and tables |
| `StextXml` | `stext`, `stext.xml`, `xml` | `application/xml` | Structured text DOM (pages, blocks, lines, fonts, character quads) in XML |
| `StextJson` | `stext.json`, `json` | `application/json` | Structured text DOM serialized as JSON |
| `Markdown` | `md`, `markdown` | `text/markdown` | Semantic Markdown with headings, emphasis, lists, and tables |
| `Csv` | `csv` | `text/csv` | Detected tables exported as RFC 4180 comma-separated values |
| `Trace` | `trace` | `application/xml` | Deterministic XML dump of all `DisplayList` drawing events |

### Office & E-Book Export Writers (6)

| Variant | CLI Names / Extensions | Media Type | Notes |
|---|---|---|---|
| `Docx` | `docx` | `application/vnd.openxmlformats-officedocument.wordprocessingml.document` | Reconstructed Word document from semantic text, tables, and images |
| `Odt` | `odt` | `application/vnd.oasis.opendocument.text` | OpenDocument Text export |
| `Xlsx` | `xlsx` | `application/vnd.openxmlformats-officedocument.spreadsheetml.sheet` | Excel workbook populated from detected document tables (emits a structured warning if no tables are detected) |
| `Ods` | `ods` | `application/vnd.oasis.opendocument.spreadsheet` | OpenDocument Spreadsheet populated from detected tables |
| `Pptx` | `pptx` | `application/vnd.openxmlformats-officedocument.presentationml.presentation` | PowerPoint presentation with one slide per page |
| `Epub` | `epub` | `application/epub+zip` | Reflowable EPUB e-book with chapters and navigation |

### Additional Specialized Outputs

- **7 OCR Output Formats.** Selected via `rupdf ocr -F` or `rupdf draw -F`, covering `ocr.pdf` (searchable PDF with invisible `3 Tr` text layer), `ocr.txt`, `ocr.html`, `ocr.xhtml`, `ocr.stext`, `ocr.stext.json`, and `ocr.trace`.
- **6 RAG & Coordinate Text Formats.** Selected via `rupdf chunks -F` or MCP `rupdf_extract_text`, covering `json` (heading-contextualized RAG chunks), `tsv` (word-level TSV with bboxes), and `bbox-layout` (word-bbox XHTML). Coordinate markup writers add `hocr` (standard hOCR XML), `alto` (ALTO v4 XML), and `exact-html` (absolute-positioned character/line HTML).
