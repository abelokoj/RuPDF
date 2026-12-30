# WebAssembly & TypeScript (`@rupdf/wasm`)

`@rupdf/wasm` compiles RuPDF directly to `wasm32-unknown-unknown` with **zero C/C++ Emscripten toolchains**, exposing ergonomic TypeScript wrappers (`bindings/wasm/ts/index.ts`) and progressive HTTP `Range` streaming (`ProgressiveDocument`). It also provides zero-copy WASM linear memory views (`Pixmap.asRgbaView()`), TypeScript 5.2+ `using` / `[Symbol.dispose]()` cleanup, and a multi-threaded Web Worker `RenderPool` (`@rupdf/wasm/pool`).

---

## Initialization (Browser & Node.js)

Call `await initRuPdf(...)` once before constructing RuPDF classes:

=== "Browser / Vite / Webpack"

    ```ts
    import { initRuPdf, Document, Matrix, ColorSpace } from "@rupdf/wasm";

    // Default loads ../pkg/rupdf_wasm.js and its sibling .wasm binary,
    // or pass explicit bundler-resolved URLs:
    await initRuPdf(
      new URL("./pkg/rupdf_wasm.js", import.meta.url),
      new URL("./pkg/rupdf_wasm_bg.wasm", import.meta.url),
    );
    ```

=== "Node.js (20+)"

    ```js
    import { createRequire } from "node:module";
    import * as rupdf from "@rupdf/wasm";

    const require = createRequire(import.meta.url);
    const rawWasm = require("@rupdf/wasm/pkg-node/rupdf_wasm.js");

    await rupdf.initRuPdf(rawWasm);
    console.log("RuPDF WASM version:", rupdf.version());
    ```

---

## Resource Disposal (`destroy()` and `using`)

Every WASM-backed handle inherits from `DisposableHandle` and supports both idempotent `.destroy()` and TypeScript 5.2+ `using` declarations via `[Symbol.dispose]()`:

```ts
import { ColorSpace, Document, Matrix } from "@rupdf/wasm";

function renderFirstPagePng(pdfBytes: Uint8Array): Uint8Array {
  using doc = Document.openDocument(pdfBytes, "input.pdf");
  using page = doc.loadPage(0);
  using cs = ColorSpace.DeviceRGB;
  using pix = page.toPixmap(Matrix.scale(144 / 72), cs, /* alpha */ true);
  return pix.asPNG();
}
```

---

## Core API Surface

### Documents, Pages & Progressive HTTP Streaming

- **`Document`.** Document lifecycle methods include `openDocument(bytes, magic?)`, `openProgressive(bytes, totalLen, availableRanges, magic?)`, `countPages()`, `loadPage(index)`, `needsPassword()`, `authenticatePassword(pw)`, `isEncrypted()`, `isPDF()`, `asPDF()`, and `isReflowable()`. Layout and metadata helpers cover `layout(w, h, em)`, `getMetaData(key)`, `setMetaData(key, value)`, and `hasPermission(perm)`. Navigation, search, and conversion methods include `loadOutline()`, `outlineIterator()`, `getPageLabel(i)`, `resolveLink(uri)`, `search(page, needle)`, `searchAll(needle, ignoreCase, wholeWords)`, `compare(other, dpi)`, `convertToBuffer(format, options?)`, `bake()`, and `takeWarnings()`.
- **`ProgressiveDocument`.** Streams remote PDFs over HTTP `Range` requests via `ProgressiveDocument.openUrl(url, chunkSize = 65536)` or manual `appendRange(offset, chunk)` + `tryOpen()`, catching `TryLaterError` to fetch missing byte ranges on demand.
- **`Page`.** Rendering and geometry methods include `getBounds()`, `getIndex()`, `getTransform()`, `toPixmap(matrix, colorSpace?, alpha?, showExtras?)`, `toDisplayList(showExtras?)`, `toStructuredText(options?)`, `run(device, matrix, showExtras)`, `runPageContents`, `runPageAnnots`, and `runPageWidgets`. Link and search helpers include `getLinks()`, `createLink(bounds, uri)`, `deleteLink(link)`, `search(needle)`, `snapSelection(a, b, mode)`, and `asPDF()`.

### Pixmap & Canvas Interop

- **`Pixmap`.** Inspection and canvas interop methods include `getWidth()`, `getHeight()`, `getBounds()`, `getPixels()`, `asRgbaBytes()`, `asRgbaView()` (zero-copy `Uint8Array` view over WASM linear memory), and `toImageData()` (ready for `CanvasRenderingContext2D.putImageData`). Encoders and image filters include `asPNG()`, `asJPEG(quality)`, `asPAM()`, `asPNM()`, `invert()`, `invertLuminance()`, `gamma(g)`, `tint(blackRgb, whiteRgb)`, `deskew()`, `autowarp()`, `scale(w, h)`, `subsample(shift)`, `crop(rect)`, and `convertToColorSpace(cs, alpha)`.

### PDF Editing, Layout, Barcodes & OCR

- **`PDFDocument`, `PDFPage`, `PDFObject`, `PDFAnnotation`, `PDFWidget`, `PDFGraftMap`.** Full PDF inspection, creation, font embedding (`addFont`, `addSimpleFont`, `addCJKFont`), form editing, redaction, baking, signing/verification, and saving to `Uint8Array`.
- **`Story` &amp; `DocumentWriter`.** Client-side HTML/CSS pagination to PDF, SVG, or raster buffers.
- **`Barcode` &amp; `OcrEngine`.** Encode/decode 21 barcode symbologies and run pure-Rust WASM OCR directly in the browser.
- **Geometry & Devices:** `Point`, `Rect`, `Quad`, `Matrix`, `ColorSpace`, `ColorParams`, `Path`, `StrokeState`, `Font`, `Image`, `Shade`, `Text`, `DisplayList`, `Device`, `DrawDevice`, `DisplayListDevice`, `BBoxDevice`, `StructuredText`, `Archive`, `Buffer`, `Cookie`.

---

## Parallel Web Worker `RenderPool`

Offload page rendering, text extraction, parallel whole-document search, and barcode decoding from the browser UI thread using `@rupdf/wasm/pool` and `@rupdf/wasm/worker`. Workers cache opened documents lazily per `docId` and transfer rendered RGBA `ArrayBuffer`s back to the main thread with **zero pixel copying**.

```ts
import { RenderPool } from "@rupdf/wasm/pool";

const pool = new RenderPool({
  concurrency: 4, // Defaults to Math.min(8, navigator.hardwareConcurrency)
  workerUrl: new URL("./worker.js", import.meta.url),
  wasmModuleUrl: new URL("./pkg/rupdf_wasm.js", import.meta.url).href,
  wasmBinaryUrl: new URL("./pkg/rupdf_wasm_bg.wasm", import.meta.url).href,
});

try {
  await pool.init();
  const { docId, pageCount } = await pool.openDocument(pdfBytes, {
    magic: "manual.pdf",
  });

  // Render pages 0..3 concurrently across 4 Web Workers
  const rendered = await pool.renderPages(docId, [0, 1, 2, 3], {
    scale: 1.5,
    alpha: true,
  });
  for (const page of rendered) {
    canvasCtx.putImageData(page.toImageData(), 0, 0);
  }

  // Parallel full-document search across all workers
  const hits = await pool.searchAll(docId, "architecture");
  console.log(`Matched on ${hits.length} page(s)`);

  await pool.closeDocument(docId);
} finally {
  pool.destroy();
}
```

---

## Starter Interactive Browser WebViewer (`apps/webviewer/`)

The repository includes a ready-to-run, zero-framework browser document viewer under **`apps/webviewer/`** (`index.html`, `app.js`, `styles.css`, `package.json`) powered by `@rupdf/wasm` and `RenderPool`:

- **Zero bundler or framework lock-in.** Clean HTML/CSS/ES modules with automatic light and dark themes.
- **Full viewer workflow.** Supports drag-and-drop or a file picker for PDF, Office, EPUB, SVG, EPS, comic archives, and images. Built-in controls cover page navigation, zoom, full-document search, text extraction and copy, PNG page download, and a document metadata drawer.

```bash
cd apps/webviewer
npm install
npm start
```

---

## Bundle Optimization Tips

1. **Serve `.wasm` with Brotli / Gzip compression** (`Content-Type: application/wasm`) and use streaming instantiation via `initRuPdf(moduleUrl, wasmUrl)` so browsers compile WASM while downloading.
2. **Reuse `DisplayList` across zoom levels.** Record `const dl = page.toDisplayList()` once per page and re-rasterize tiles at different scales without re-parsing page content streams.
3. **Prefer `RenderPool` over main-thread rendering** for multi-page viewers so scrolling and animations stay locked at 60/120 fps.
4. **Release handles promptly** via `using` or `try { ... } finally { handle.destroy(); }` to keep WASM linear memory compact.
