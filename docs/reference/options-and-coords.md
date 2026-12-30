# Options, Configuration & Coordinate Systems

This reference explains RuPDF's coordinate conventions and details the fields of every primary configuration struct across `rupdf-core`, `rupdf`, `rupdf-render`, `rupdf-stext`, `rupdf-reflow`, and `rupdf-pdf`.

---

## Coordinate Systems: PDF User Space vs. RuPDF Page & Device Space

Understanding the two coordinate spaces prevents off-by-height bugs when mixing high-level page APIs with raw PDF dictionaries:

| Space | Origin `(0, 0)` | Y-Axis Direction | Units | Used By |
|---|---|---|---|---|
| **RuPDF Page Space** | **Top-left** of CropBox (after page `/Rotate`) | **Downward** (`+y` goes down) | Points (`1 pt = 1/72 in`) | `Page::bounds()`, `DisplayList`, `TextPage`, `SearchHit` quads, `Link` areas, `insert_text`, `insert_htmlbox`, `insert_image` |
| **Device Pixel Space** | **Top-left** of rendered pixel area (`IntRect`) | **Downward** (`+y` goes down) | Whole pixels (`scale = dpi / 72.0`) | `Pixmap`, `RenderConfig::area`, `Page::render_area`, `DiffRegion` |
| **Raw PDF User Space** | **Bottom-left** of unrotated MediaBox (ISO 32000-2) | **Upward** (`+y` goes up) | PDF points (`UserUnit`, default `1/72 in`) | Raw PDF content operators (`Td`, `re`), `/MediaBox`, `/CropBox`, raw `/Annot` `/Rect` dictionaries |

When bridging raw PDF dictionaries and RuPDF page space in Rust, use `page.geometry(&file).to_pdf()` and `page.geometry(&file).from_pdf()` (`rupdf_core::page_space::PageGeometry`).

---

## Core Geometry Types (`rupdf-core`)

### `Point`, `Rect`, `IntRect`, `Quad`

- **`Point { x: f32, y: f32 }`.** 2D point in points or device pixels.
- **`Rect { x0, y0, x1, y1: f32 }`.** Half-open axis-aligned rectangle `[x0, x1) × [y0, y1)`, with constants `Rect::INFINITE` and `Rect::INVALID`. Key methods include `new` (normalizes min/max), `width`, `height`, `is_empty`, `is_valid`, `contains`, `contains_rect`, `union`, `enclose`, `enclose_point`, `intersect`, `inset`, `translate`, `round_out() -> IntRect`, and `round_out_within(tol)`.
- **`IntRect { x0, y0, x1, y1: i32 }`.** Half-open integer pixel rectangle (`IntRect::INFINITE`). Methods include `new`, `width() -> u32`, `height() -> u32`, `is_empty`, `contains`, `contains_rect`, `union`, `intersect`, and `translate`.
- **`Quad { ul, ur, ll, lr: Point }`.** Oriented four-corner quadrilateral used for rotated text selections, search highlights, and barcode outlines. Methods include `from_rect`, `bounds() -> Rect`, `contains`, `contains_quad`, and `translate`.

### `Matrix`

Row-vector 2D affine matrix `[a b 0; c d 0; e f 1]` (`x' = a·x + c·y + e`, `y' = b·x + d·y + f`). Values are computed in `f64` internally and rounded once to `f32`:

| Constructor / Method | Behavior |
|---|---|
| `Matrix::IDENTITY` | `[1, 0, 0, 1, 0, 0]` |
| `Matrix::scale(sx, sy)` | Scales X by `sx` and Y by `sy` (`dpi / 72.0` converts points to pixels) |
| `Matrix::translate(tx, ty)` | Shifts by `(tx, ty)` |
| `Matrix::rotate(degrees)` | Turns +X toward +Y (clockwise in top-left page space, exact for multiples of 90°) |
| `Matrix::shear(sx, sy)` | Shears X by `sx·y` and Y by `sy·x` |
| `a.concat(b)` | Applies `a` then `b` (`p * a * b`) |
| `m.invert() -> Option<Matrix>` | Relative-tolerance inversion (`None` if singular or non-finite) |
| `transform_point`, `transform_vector`, `transform_rect`, `transform_quad` | Transforms geometry accurately |
| `determinant`, `expansion`, `max_expansion`, `is_rectilinear` | Scale & orientation inspection |

---

## `Limits` (`rupdf_core::Limits`)

Hard resource caps enforced across all decoders, layout passes, rasterizers, and JS runtimes:

| Field | Default | Protects Against |
|---|---:|---|
| `max_decoded_stream` | `512 MiB` | Flate/LZW/Brotli/gzip decompression bombs |
| `max_bitmap` | `512 MiB` | Oversized image or high-DPI page pixmap OOM |
| `max_cache` | `256 MiB` | Unbounded font/image/tile resource cache growth |
| `max_depth` | `256` | Deeply nested PDF objects, Form XObjects, or DOM/XML trees |
| `max_function_samples` | `100 MiB` | Pathological sampled PDF shading/transfer functions |
| `max_script_steps` | `10,000,000` *(CLI `rupdf run` defaults to `50,000,000`)* | Infinite loops in PDF or CLI JavaScript |
| `max_script_memory` | `100 MiB` *(CLI `rupdf run` defaults to `256 MiB`)* | Heap exhaustion in JavaScript runtimes |

---

## `RenderConfig` (`rupdf::RenderConfig`)

| Field | Default | Description |
|---|---|---|
| `dpi` | `72.0` | Target DPI (ignored when `transform` is `Some`). |
| `rotation` | `0.0` | Additional clockwise rotation in degrees. |
| `transform` | `None` | Explicit page-to-pixel `Matrix`. |
| `area` | `None` | Optional `IntRect` restricting output to a pixel tile/crop. |
| `space` | `sRGB` | Output `ColorSpace` (Gray, RGB, BGR, CMYK, ICC). |
| `proof_space` | `None` | Optional proof `ColorSpace` (e.g. press CMYK) rendered first before converting to `space`. |
| `separations` | `Separations::default()` | Spot ink enable/disable control. |
| `overprint` | `OverprintMode::Follow` | `Follow` or `Ignore` PDF overprint flags. |
| `depth` | `Depth::Eight` | `Depth::Eight` (8 bpc) or `Depth::Sixteen` (16 bpc). |
| `alpha` | `AlphaChannel::None` | `None` (opaque) or `Premultiplied`. |
| `background` | `Background::Paper` | `Paper` (white) or `Transparent`. |
| `anti_aliasing` / `text_anti_aliasing` | `AntiAliasing::Full` | `Off`, `Bits(1..=7)`, `Full`, `CenterOfPixel`, `AnyPartOfPixel`. |
| `min_line_width` | `0.0` | Minimum stroke width in pixels (`0.0` renders hairlines as 1 px). |
| `flatness` | `0.25` | Curve flattening tolerance in pixels. |
| `image_filter` | `ImageFilter::Linear` | `Nearest`, `Linear`, or `Cubic`. |
| `dithering` | `Dithering::Off` | `Off` or `On` gradient dithering. |
| `splitting` | `Splitting::Automatic` | `Whole`, `Tiles(px)`, or `Automatic`. |
| `usage` / `parts` | `Usage::View` / `PageParts::All` | OCG visibility intent (`View`/`Print`/`Export`) and page parts (`Contents`/`Annotations`/`All`). |
| `limits`, `cancel`, `progress`, `svg_glyphs` | `None` (inherit) | Optional per-render overrides. |

---

## `WriteOptions` (`rupdf::WriteOptions`)

Controls serializing edited PDFs via `Document::save_pdf` / `rupdf_pdf::syntax::write::write`:

| Field | Default | Values |
|---|---|---|
| `mode` | `WriteMode::Rewrite` | `Rewrite` (full file), `Incremental` (preserves signatures), `Snapshot` (exact state) |
| `streams` | `StreamMode::Keep` | `Keep`, `Compress`, `Decompress` |
| `compression` | `Compression::Flate(6)` | `Flate(0..=10)` or `Brotli(0..=11)` |
| `garbage` | `Garbage::None` | `None`, `Unused` (`-g`), `Compact` (`-gg`), `MergeDuplicates` (`-ggg`), `MergeStreams` (`-gggg`) |
| `encryption` | `EncryptionChange::Keep` | `Keep`, `Remove`, `Set(EncryptionSettings)` |
| `id` | `IdPolicy::Update` | `Keep`, `Update`, `Regenerate` |
| `object_streams` | `false` | Pack small objects into PDF 1.5 compressed `/ObjStm` streams |
| `linearize` | `false` | Fast Web View (ISO 32000-2 Annex F) |
| `pretty` / `ascii` | `false` | Pretty-printed dicts / ASCII-only stream encoding |
| `deterministic` | `false` | Byte-identical output (do not pair with real encryption) |
| `compress_fonts` / `compress_images` | `None` | Independent overrides for `/FontFile*` and raw image streams |

---

## `StextOptions`, `SearchOptions` & `OfficeOptions`

### `StextOptions` (and `-O` String Keys)

Supported boolean flags are `preserve-images`, `preserve-ligatures`, `preserve-spans`, `preserve-whitespace`, `inhibit-spaces`, `paragraph-break`, `dehyphenate`, `ignore-actualtext`, `use-cid-for-unknown-unicode`, `use-gid-for-unknown-unicode`, `recover-text`, `accurate-bboxes`, `accurate-ascenders`, `accurate-side-bearings`, `collect-styles`, `clip`, `structured`, `vectors`, `fuzzy-vectors`, `segment`, `table-hunt`, and `vertically-collapse-bordered-cells`.

Supported key-value options are `clip-rect=x0:y0:x1:y1` and `reading-order=auto|stream|layout|tags`.

### `SearchOptions` String Keys

`exact`, `regexp`, `ignore-case`, `ignore-diacritics`, `whole-words`, `keep-lines`, `keep-paragraphs`, `keep-hyphens`.

### `OfficeOptions`

| Field | Default | Values |
|---|---|---|
| `notes` | `NotesPlacement::AfterSlides` | Presentation speaker notes placement (`after`, `slide`, `omit`) |
| `tracked_changes` | `TrackedChanges::Accept` | `Accept`, `Reject`, `ShowMarkup` |
| `include_comments` | `false` | Append DOCX/ODT review comments section |
| `include_hidden` | `false` | Include hidden slides/sheets |
