# Rendering & Color Recipes

Every rendering recipe below works uniformly across PDF, Office documents, EPUB, SVG, XPS, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` unsupported), OFD, comic archives, and raster images.

---

## High-DPI Rendering (8-Bit & 16-Bit)

=== "Rust"

    ```rust
    use rupdf::{Depth, Document, RenderConfig};

    let doc = Document::open("brochure.pdf")?;
    let page = doc.page(0)?;

    // 300-DPI sRGB, 8-bit opaque on white paper
    let pix_300 = page.render(&RenderConfig::for_dpi(300.0))?;

    // 16-bit per channel for HDR / prepress color grading
    let pix_16 = page.render(&RenderConfig::for_dpi(300.0).with_depth(Depth::Sixteen))?;
    println!("Rendered {}x{} px ({:?})", pix_16.width(), pix_16.height(), pix_16.depth());
    ```

=== "CLI"

    ```bash
    # Render pages 1-3 at 300 DPI to PNG
    rupdf draw -r 300 -o page-%03d.png brochure.pdf 1-3

    # Fit exact target dimensions (1200 px wide, preserve aspect ratio)
    rupdf draw -w 1200 -o thumb-%03d.png brochure.pdf 1
    ```

---

## Transparent PNGs

By default, `RenderConfig` paints opaque white paper (`Background::Paper`, `AlphaChannel::None`). Switch both fields to preserve transparency behind vector artwork and text:

=== "Rust"

    ```rust
    use rupdf::{AlphaChannel, Background, Document, RenderConfig};

    let doc = Document::open("diagram.pdf")?;
    let cfg = RenderConfig::for_dpi(144.0)
        .with_alpha(AlphaChannel::Premultiplied)
        .with_background(Background::Transparent);

    let pix = doc.page(0)?.render(&cfg)?;
    assert!(pix.has_alpha());
    ```

=== "CLI"

    ```bash
    rupdf draw -r 144 -c rgbalpha -a -o diagram-transparent.png diagram.pdf 1
    ```

---

## CMYK Soft-Proofing & Spot Separations

Use `RenderConfig::proof_space` to render first into a press CMYK color space (honoring PDF overprint via `OverprintMode::Follow`) and convert accurately back into display RGB. You can also inspect or disable individual spot inks with `Separations`:

=== "Rust"

    ```rust
    use rupdf::{ColorSpace, Document, OverprintMode, RenderConfig, Separations};

    let doc = Document::open("packaging.pdf")?;
    let icc_bytes = std::fs::read("FOGRA39.icc")?;
    let press_cmyk = ColorSpace::from_icc(icc_bytes, 4)?;

    let mut cfg = RenderConfig::for_dpi(150.0);
    cfg.space = ColorSpace::device_rgb();
    cfg.proof_space = Some(press_cmyk);
    cfg.overprint = OverprintMode::Follow;
    cfg.separations = Separations::default();

    let proof_pixmap = doc.page(0)?.render(&cfg)?;
    ```

=== "CLI"

    ```bash
    # Soft-proof into sRGB using a CMYK ICC profile with overprint simulation (-M 1)
    rupdf draw -r 150 -c rgb -e FOGRA39.icc -M 1 -o proof.png packaging.pdf 1

    # Render directly to CMYK PAM or PSD with spot rendering (-M 2)
    rupdf draw -r 300 -c cmyk -M 2 -F psd -o press-page-%d.psd packaging.pdf
    ```

---

## Sub-Area Tile Rendering

For interactive pan-and-zoom viewers or region crops, render only the visible `IntRect` tile without allocating a full-page pixmap:

```rust
use rupdf::{Document, IntRect, RenderConfig};

let doc = Document::open("blueprint.pdf")?;
let page = doc.page(0)?;
let cfg = RenderConfig::for_dpi(300.0);

// Render only a 512x512 pixel tile at offset (1024, 512)
let tile_rect = IntRect::new(1024, 512, 1536, 1024);
let tile = page.render_area(&cfg, tile_rect)?;
assert_eq!((tile.width(), tile.height()), (512, 512));
```

---

## Banded Streaming for Huge Pages

When rasterizing architectural plans, long receipts, or 1200-DPI print jobs, stream the page in horizontal strips via `Page::render_bands` so only one band sits in RAM at a time:

=== "Rust"

    ```rust
    use rupdf::{Document, RenderConfig};

    let doc = Document::open("poster-A0.pdf")?;
    let page = doc.page(0)?;
    let cfg = RenderConfig::for_dpi(600.0);

    let mut total_rows = 0_u32;
    page.render_bands(&cfg, 256, |band| {
        total_rows += band.height();
        // Stream `band.samples()` directly to an encoder or printer spooler
        Ok(())
    })?;
    println!("Streamed {total_rows} scanlines in bounded memory");
    ```

=== "CLI (`rupdf-raster`)"

    ```bash
    # Cap band memory to 16 MiB at 600 DPI while writing PWG Raster
    rupdf-raster -r 600 -M 16M -F pwg -c rgb -s tm -o poster.pwg poster-A0.pdf
    ```

---

## Parallel Page Rendering with Rayon

`Document` and `Page` are `Send + Sync` with internal lazy caching, so rendering every page in parallel takes a single Rayon iterator:

=== "Rust"

    ```rust
    use rayon::prelude::*;
    use rupdf::{Document, RenderConfig, render::Splitting};

    let doc = Document::open("manual.pdf")?;
    let mut cfg = RenderConfig::for_dpi(150.0);
    // Avoid nested tile-splitting contention when parallelizing across pages
    cfg.splitting = Splitting::Whole;

    let pages: Vec<_> = (0..doc.page_count())
        .into_par_iter()
        .map(|i| doc.page(i)?.render(&cfg))
        .collect::<Result<_, _>>()?;

    println!("Rendered {} pages in parallel", pages.len());
    ```

=== "CLI"

    ```bash
    # Render across 8 worker threads with timing stats
    rupdf draw -r 150 -T 8 -s t -o out/page-%04d.png manual.pdf
    ```

---

## Cooperative Cancellation & Progress Reporting

Pass a shared `CancelToken` and `ProgressListener` into `RenderConfig` to cancel slow renders cleanly (for example on a timeout or viewport zoom change) and update UI progress bars:

```rust
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use rupdf::{CancelToken, Document, ProgressListener, RenderConfig};

let doc = Document::open("complex-map.pdf")?;
let cancel = CancelToken::new();
let completed = Arc::new(AtomicUsize::new(0));
let completed_ref = Arc::clone(&completed);

let mut cfg = RenderConfig::for_dpi(300.0).with_cancel(cancel.clone());
cfg.progress = Some(ProgressListener::new(move |p| {
    completed_ref.store(p.done, Ordering::Relaxed);
    println!("Tile {}/{}", p.done, p.total);
}));

// Another thread can call `cancel.cancel();` at any time; `render` returns `Err(Error::Cancelled)`.
let pix = doc.page(0)?.render(&cfg)?;
```
