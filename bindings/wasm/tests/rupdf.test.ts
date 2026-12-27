import assert from "node:assert/strict";
import test from "node:test";

import * as rupdf from "../ts/index.js";
import { Matrix, Point, Quad, Rect, TryLaterError, type WasmBindingsModule } from "../ts/types.js";
import { RenderPool, type WorkerLike } from "../ts/pool.js";
import type { WorkerRequest, WorkerResponse } from "../ts/worker.js";

function countClassMethods(ctor: { prototype: object }): number {
  const protoNames = Object.getOwnPropertyNames(ctor.prototype).filter(
    (name) => name !== "constructor" && !name.startsWith("_"),
  );
  const staticNames = Object.getOwnPropertyNames(ctor).filter((name) => {
    if (name === "length" || name === "name" || name === "prototype" || name.startsWith("_")) {
      return false;
    }
    const desc = Object.getOwnPropertyDescriptor(ctor, name);
    return typeof desc?.value === "function" || typeof desc?.get === "function";
  });
  return protoNames.length + staticNames.length;
}

test("Matrix, Rect, Quad, and Point match PDF affine transforms", () => {
  const m = Matrix.scale(2, 3).concat(Matrix.translate(10, 20));
  const p = new Point(5, 4).transform(m);
  assert.equal(p.x, 20);
  assert.equal(p.y, 32);

  const r = new Rect(0, 0, 100, 50).transform(Matrix.scale(2));
  assert.equal(r.width, 200);
  assert.equal(r.height, 100);

  const q = Quad.fromRect(r);
  assert.deepEqual(q.toRect().toTuple(), [0, 0, 200, 100]);
});

test("TryLaterError parses structured WASM byte-range markers", () => {
  const parsed = TryLaterError.fromError(new Error("TRY_LATER:4096:8192: bytes 4096..8192 required"));
  assert.ok(parsed instanceof TryLaterError);
  assert.equal(parsed.start, 4096);
  assert.equal(parsed.end, 8192);

  assert.equal(TryLaterError.fromError(new Error("generic failure")), null);
});

test("Exports all 28+ WASM classes and 437+ methods", () => {
  const classes = [
    rupdf.Cookie,
    rupdf.Archive,
    rupdf.ColorParams,
    rupdf.ColorSpace,
    rupdf.Pixmap,
    rupdf.Font,
    rupdf.Image,
    rupdf.Shade,
    rupdf.StrokeState,
    rupdf.Path,
    rupdf.Text,
    rupdf.Device,
    rupdf.DrawDevice,
    rupdf.DisplayListDevice,
    rupdf.BBoxDevice,
    rupdf.Buffer,
    rupdf.StructuredText,
    rupdf.DisplayList,
    rupdf.OutlineIterator,
    rupdf.Link,
    rupdf.Page,
    rupdf.Document,
    rupdf.ProgressiveDocument,
    rupdf.DocumentWriter,
    rupdf.PDFObject,
    rupdf.PDFGraftMap,
    rupdf.PDFAnnotation,
    rupdf.PDFWidget,
    rupdf.PDFPage,
    rupdf.PDFDocument,
    rupdf.Story,
    rupdf.Barcode,
    rupdf.OcrEngine,
  ];
  assert.ok(classes.length >= 28);

  let totalMethods = 0;
  for (const cls of classes) {
    totalMethods += countClassMethods(cls);
  }
  assert.ok(totalMethods >= 437, `expected >= 437 methods across WASM classes, got ${totalMethods}`);
  assert.ok(countClassMethods(rupdf.PDFAnnotation) >= 115);
  assert.ok(countClassMethods(rupdf.PDFDocument) >= 85);
  assert.ok(countClassMethods(rupdf.PDFObject) >= 32);
  assert.ok(countClassMethods(rupdf.PDFWidget) >= 23);
  assert.ok(countClassMethods(rupdf.PDFPage) >= 20);
  assert.ok(countClassMethods(rupdf.Device) >= 23);
  assert.ok(countClassMethods(rupdf.Pixmap) >= 34);
  assert.ok(countClassMethods(rupdf.Link) >= 7);
  assert.ok(rupdf.Barcode.isSupportedFormat("qr"));
  assert.equal(rupdf.Barcode.supportedFormats().length, 21);
});

test("Cookie, Archive, Link, PDFAnnotation, PDFWidget, and Pixmap wrappers delegate cleanly", async () => {
  let aborted = false;
  const entries = new Map<string, Uint8Array>();
  let linkUri = "https://rupdf.dev";
  let linkBounds = new Float32Array([10, 20, 110, 40]);
  let annotFlags = 4;
  let annotContents = "Initial";
  let sampleByte = 200;

  const mockObj = {
    free() {},
    getKind: () => 7,
    isIndirect: () => true,
    asIndirect: () => 9,
    asGeneration: () => 0,
    asBoolean: () => false,
    asInteger: () => 0,
    asNumber: () => 0,
    asString: () => "<< /Subtype /Link >>",
    asByteString: () => new Uint8Array(),
    resolve: () => mockObj,
    size: () => 1,
    hasKey: (k: string) => k === "Subtype",
    getKeysJson: () => JSON.stringify(["Subtype"]),
    get: () => mockObj,
    getIndex: () => mockObj,
    put() {},
    putIndex() {},
    push() {},
    insertIndex() {},
    deleteKey() {},
    deleteIndex() {},
    readStream: () => new Uint8Array([1, 2, 3]),
    writeStream() {},
    print: () => "<< /Subtype /Link >>",
  };

  const makeMockPixmap = (w = 8, h = 8): rupdf.RawPixmap => ({
    free() {},
    clear() {},
    clearWithValue() {},
    getX: () => 0,
    getY: () => 0,
    getWidth: () => w,
    getHeight: () => h,
    getNumberOfComponents: () => 3,
    getAlpha: () => false,
    getStride: () => w * 3,
    getBounds: () => new Int32Array([0, 0, w, h]),
    getColorSpace: () => ({ free() {}, getNumberOfComponents: () => 3, getName: () => "DeviceRGB" }),
    getXResolution: () => 72,
    getYResolution: () => 72,
    getResolution: () => new Float32Array([72, 72]),
    setResolution() {},
    getSample: () => sampleByte,
    setSample: (_x, _y, _c, v) => {
      sampleByte = v;
    },
    getPixel: () => new Uint8Array([sampleByte, 0, 0]),
    getPixels: () => new Uint8Array(w * h * 3),
    asRgbaBytes: () => new Uint8Array(w * h * 4),
    prepareRgbaView: () => 0,
    rgbaViewLength: () => w * h * 4,
    gamma() {},
    invert() {},
    invertLuminance() {},
    tint() {},
    deskew: () => makeMockPixmap(w, h),
    autowarp: () => undefined,
    scale: (dw, dh) => makeMockPixmap(dw, dh),
    subsample: () => makeMockPixmap(w >> 1, h >> 1),
    crop: (x0, y0, x1, y1) => makeMockPixmap(x1 - x0, y1 - y0),
    toOpaque: () => makeMockPixmap(w, h),
    convertToColorSpace: () => makeMockPixmap(w, h),
    asPNG: () => new Uint8Array([0x89, 0x50, 0x4e, 0x47]),
    asJPEG: () => new Uint8Array([0xff, 0xd8]),
    asPAM: () => new TextEncoder().encode("P7\n"),
    asPNM: () => new TextEncoder().encode("P6\n"),
  });

  const mockLink: rupdf.RawLink = {
    free() {},
    getBounds: () => linkBounds,
    getURI: () => linkUri,
    isExternal: () => !linkUri.startsWith("#"),
    resolveJson: () =>
      JSON.stringify({
        kind: linkUri.startsWith("#") ? "internal" : "uri",
        uri: linkUri,
        page: linkUri.startsWith("#") ? 1 : null,
        view: linkUri.startsWith("#") ? "fit" : null,
        x: null,
        y: null,
        zoom: null,
        area: null,
      }),
    resolvePage: () => (linkUri.startsWith("#") ? 1 : -1),
    setBounds(r) {
      linkBounds = new Float32Array(r);
    },
    setURI(u) {
      linkUri = u;
    },
    toObject: () => mockObj,
  };

  const mockAnnot: rupdf.RawPDFAnnotation = {
    free() {},
    infoJson: () =>
      JSON.stringify({
        subtype: "Text",
        rect: [10, 20, 50, 60],
        contents: annotContents,
        flags: annotFlags,
        opacity: 1,
        color: [1, 0, 0],
        interior_color: [],
        is_widget: false,
        field_name: null,
        field_type: null,
        field_value: null,
        is_signed: false,
      }),
    detailJson: () =>
      JSON.stringify({
        page_index: 0,
        annot_index: 0,
        subtype: "Text",
        rect: [10, 20, 50, 60],
        inner_rect: [11, 21, 49, 59],
        contents: annotContents,
        rich_contents: null,
        author: "Tester",
        subject: null,
        name: "n1",
        intent: null,
        language: "en-US",
        created: null,
        modified: null,
        flags: annotFlags,
        opacity: 1,
        blend_mode: "Normal",
        color: [1, 0, 0],
        interior_color: [],
        border_width: 1,
        border_style: "S",
        border_dash: [],
        border_effect: "None",
        border_intensity: 0,
        line: null,
        line_endings: ["None", "None"],
        leader: 0,
        leader_extension: 0,
        leader_offset: 0,
        has_caption: false,
        caption_position: "Inline",
        caption_offset: [0, 0],
        callout: [],
        vertices: [[10, 20]],
        quads: [],
        ink_list: [],
        icon: "Comment",
        is_open: true,
        has_popup: false,
        quadding: 0,
        da_font: "Helv",
        da_size: 12,
        da_color: [0],
        default_style: null,
        rotation: 0,
        overlay_text: null,
        overlay_repeat: false,
        has_appearance: true,
        appearance_state: null,
        has_filespec: false,
        filespec_name: null,
        filespec_mime: null,
        filespec_description: null,
      }),
    getObject: () => mockObj,
    isWidget: () => false,
    asWidget: () => {
      throw new Error("not widget");
    },
    setContents(c) {
      annotContents = c;
    },
    setRichContents() {},
    setRect() {},
    setFlags(f) {
      annotFlags = f;
    },
    setOpacity() {},
    setBlendMode() {},
    setColor() {},
    clearColor() {},
    setInteriorColor() {},
    clearInteriorColor() {},
    setBorderWidth() {},
    setBorderFull() {},
    setAuthor() {},
    setSubject() {},
    setName() {},
    setIntent() {},
    setLanguage() {},
    setModificationDate() {},
    setCreationDate() {},
    setLine() {},
    setLineEndings() {},
    setLineDetails() {},
    setCallout() {},
    setVertices() {},
    setQuadPoints() {},
    setInkListJson() {},
    setIcon() {},
    setOpen() {},
    setPopup: () => mockAnnot,
    getPopup: () => undefined,
    setQuadding() {},
    setDefaultAppearance() {},
    setDefaultStyle() {},
    setLinkURI() {},
    setLinkPage() {},
    getLink: () => mockLink,
    setFilespec() {},
    extractFilespec: () => new Uint8Array(),
    setOverlay() {},
    setStampImage() {},
    setRotation() {},
    setAppearanceState() {},
    getAppearance: () => mockObj,
    setAppearance() {},
    clearAppearance() {},
    transform() {},
    getEventScript: () => undefined,
    setEventScript() {},
    applyRedaction() {},
    update: () => true,
    toDisplayList: () => ({
      free() {},
      getBounds: () => new Float32Array([10, 20, 50, 60]),
      getEventCount: () => 2,
      run() {},
      toPixmap: () => makeMockPixmap(40, 40),
      toStructuredText: () => {
        throw new Error("unused");
      },
    }),
    toPixmap: () => makeMockPixmap(40, 40),
    run() {},
    addReply: () => mockAnnot,
    getReplyIndicesJson: () => "[]",
    addReview() {},
    getReviewsJson: () => "[]",
  };

  const mockModule = {
    version: () => "0.1.0",
    Cookie: class {
      free() {}
      abort() {
        aborted = true;
      }
      isAborted() {
        return aborted;
      }
    },
    Archive: class {
      static fromBytes() {
        return new this();
      }
      free() {}
      countEntries() {
        return entries.size;
      }
      listEntriesJson() {
        return JSON.stringify(Array.from(entries.keys()));
      }
      hasEntry(name: string) {
        return entries.has(name);
      }
      readEntry(name: string) {
        return entries.get(name) ?? new Uint8Array();
      }
      addEntry(name: string, data: Uint8Array) {
        entries.set(name, data);
      }
    },
    ColorSpace: {
      deviceGray: () => ({ free() {}, getNumberOfComponents: () => 1, getName: () => "DeviceGray" }),
      deviceRGB: () => ({ free() {}, getNumberOfComponents: () => 3, getName: () => "DeviceRGB" }),
      deviceBGR: () => ({ free() {}, getNumberOfComponents: () => 3, getName: () => "DeviceBGR" }),
      deviceCMYK: () => ({ free() {}, getNumberOfComponents: () => 4, getName: () => "DeviceCMYK" }),
      fromIcc: () => ({ free() {}, getNumberOfComponents: () => 3, getName: () => "ICCBased" }),
    },
    Pixmap: class {
      constructor(_cs: unknown, _x: number, _y: number, w: number, h: number) {
        return makeMockPixmap(w, h) as unknown as this;
      }
    },
  } as unknown as WasmBindingsModule;

  await rupdf.initRuPdf(mockModule);
  assert.equal(rupdf.version(), "0.1.0");

  const cookie = new rupdf.Cookie();
  assert.equal(cookie.isAborted(), false);
  cookie.abort();
  assert.equal(cookie.isAborted(), true);
  cookie.destroy();

  const archive = new rupdf.Archive();
  archive.addEntry("hello.txt", "world");
  assert.equal(archive.countEntries(), 1);
  assert.equal(archive.hasEntry("hello.txt"), true);
  assert.equal(archive.readText("hello.txt"), "world");
  archive.destroy();

  const link = rupdf.Link._fromRaw(mockLink);
  assert.equal(link.isExternal(), true);
  assert.equal(link.getURI(), "https://rupdf.dev");
  link.setURI("#page=2");
  assert.equal(link.isExternal(), false);
  assert.equal(link.resolve(), 1);
  link.setBounds([0, 0, 50, 20]);
  assert.deepEqual(link.getBounds().toTuple(), [0, 0, 50, 20]);
  const linkObj = link.toObject();
  assert.equal(linkObj.isIndirect(), true);
  assert.equal(linkObj.has("Subtype"), true);
  linkObj.destroy();
  link.destroy();

  const annot = rupdf.PDFAnnotation._fromRaw(mockAnnot);
  assert.equal(annot.isPrinted(), true);
  annot.setLocked(true);
  assert.equal(annot.isLocked(), true);
  annot.setContents("Updated note");
  assert.equal(annot.getContents(), "Updated note");
  assert.equal(annot.getAuthor(), "Tester");
  assert.equal(annot.getIcon(), "Comment");
  annot.destroy();

  const cs = rupdf.ColorSpace.DeviceRGB;
  const pix = new rupdf.Pixmap(cs, 0, 0, 8, 8, false);
  pix.setSample(0, 0, 0, 77);
  assert.equal(pix.getSample(0, 0, 0), 77);
  assert.equal(pix.autowarp(), null);
  const scaled = pix.scale(16, 16);
  assert.equal(scaled.getWidth(), 16);
  assert.equal(new TextDecoder().decode(pix.asPAM()), "P7\n");
  assert.equal(new TextDecoder().decode(pix.asPNM()), "P6\n");
  scaled.destroy();
  pix.destroy();
  cs.destroy();
});

test("RenderPool distributes parallel page renders and cleans up workers", async () => {
  const renderedByWorker: number[][] = [[], []];
  let terminated = 0;

  const makeMockWorker = (workerIdx: number): WorkerLike => {
    const worker: WorkerLike = {
      onmessage: null,
      onerror: null,
      postMessage(req: WorkerRequest) {
        queueMicrotask(() => {
          let resp: WorkerResponse;
          if (req.type === "open") {
            resp = { id: req.id, ok: true, type: "open", pageCount: 4, isPdf: true };
          } else if (req.type === "renderPage") {
            renderedByWorker[workerIdx]!.push(req.pageIndex);
            const buf = new Uint8Array([255, 0, 0, 255]).buffer;
            resp = { id: req.id, ok: true, type: "renderPage", pageIndex: req.pageIndex, width: 1, height: 1, rgba: buf };
          } else if (req.type === "closeDoc") {
            resp = { id: req.id, ok: true, type: "closeDoc" };
          } else {
            resp = { id: req.id, ok: true, type: "init" };
          }
          worker.onmessage?.({ data: resp });
        });
      },
      terminate() {
        terminated++;
      },
    };
    return worker;
  };

  let created = 0;
  const pool = new RenderPool({
    concurrency: 2,
    createWorker: () => makeMockWorker(created++),
  });

  try {
    const opened = await pool.openDocument(new Uint8Array([0x25, 0x50, 0x44, 0x46]), {
      docId: "sample",
      magic: "sample.pdf",
    });
    assert.equal(opened.pageCount, 4);
    assert.equal(opened.isPdf, true);

    const results = await pool.renderPages("sample", [0, 1, 2, 3], { scale: 2 });
    assert.equal(results.length, 4);
    assert.deepEqual(
      results.map((r) => r.pageIndex),
      [0, 1, 2, 3],
    );
    assert.equal(results[0]!.rgba[0], 255);
    assert.equal(results[0]!.rgba[3], 255);
    assert.ok(renderedByWorker[0]!.length > 0);
    assert.ok(renderedByWorker[1]!.length > 0);

    await pool.closeDocument("sample");
  } finally {
    pool.destroy();
  }

  assert.equal(terminated, 2);
});

test("PDFDocument encrypted save, unknown-option rejection, rearrangePages, honest signatures, and OcrEngine", async () => {
  let pageOrder = [0, 1, 2];
  let lastSaveOpts = "";
  let ocrFromBytesCalled = false;
  let ocrTemplateCalled = false;

  const mockPdf = {
    free() {},
    countPages: () => pageOrder.length,
    rearrangePages(order: Uint32Array) {
      pageOrder = Array.from(order);
    },
    saveToBuffer(options?: string) {
      lastSaveOpts = options ?? "";
      if (lastSaveOpts.includes("bogus-option") || lastSaveOpts.includes("encrypt=rot13")) {
        throw new Error(`unrecognized PDF save option: ${lastSaveOpts}`);
      }
      return new TextEncoder().encode(`%PDF-1.7\n%opts:${lastSaveOpts}\n%%EOF\n`);
    },
    verifySignaturesJson: () =>
      JSON.stringify([
        {
          field_name: "Sig1",
          subfilter: "ETSI.CAdES.detached",
          signer_name: "RuPDF Test Signer",
          reason: "Audit",
          location: "Lab",
          digest_matches: true,
          signature_valid: true,
          crypto_valid: true,
          chain_trusted: false,
          intact: true,
          is_valid: false,
          has_later_changes: false,
          disallowed_changes: [],
          warnings: ["signer certificate chain is not anchored to a trusted root"],
        },
        {
          field_name: "SigTampered",
          subfilter: "ETSI.CAdES.detached",
          signer_name: "RuPDF Test Signer",
          reason: null,
          location: null,
          digest_matches: true,
          signature_valid: true,
          crypto_valid: true,
          chain_trusted: true,
          intact: false,
          is_valid: false,
          has_later_changes: true,
          disallowed_changes: ["page added after signing"],
          warnings: [],
        },
      ]),
  } as unknown as rupdf.RawPDFDocument;

  const mockOcrRaw: rupdf.RawOcrEngine = {
    free() {},
    recognizePixmapJson: () =>
      JSON.stringify({ text: "HELLO", mean_confidence: 0.95, skew_degrees: 0, words: [] }),
  };

  const mockModule = {
    OcrEngine: class {
      constructor() {
        throw new Error("ModelNotFound: text-detection.rten, text-recognition.rten");
      }
      static fromBytes(_det: Uint8Array, _rec: Uint8Array) {
        ocrFromBytesCalled = true;
        return mockOcrRaw;
      }
      static fromDir(_dir?: string, _lang?: string) {
        throw new Error("ModelNotFound: text-detection.rten, text-recognition.rten");
      }
      static template() {
        ocrTemplateCalled = true;
        return mockOcrRaw;
      }
    },
  } as unknown as WasmBindingsModule;

  await rupdf.initRuPdf(mockModule);

  const pdf = rupdf.PDFDocument._fromRaw(mockPdf);
  pdf.rearrangePages([2, 0, 2]);
  assert.deepEqual(pageOrder, [2, 0, 2]);

  const encBytes = pdf.saveToBuffer("encrypt=aes-256,user-password=secret,owner-password=owner");
  assert.ok(encBytes.length > 0);
  assert.equal(lastSaveOpts, "encrypt=aes-256,user-password=secret,owner-password=owner");

  assert.throws(() => pdf.saveToBuffer("bogus-option=yes"), /unrecognized PDF save option/);
  assert.throws(() => pdf.saveToBuffer("encrypt=rot13,user-password=pw"), /unrecognized/);

  const sigs = pdf.verifySignatures();
  assert.equal(sigs.length, 2);
  assert.equal(sigs[0]!.cryptoValid, true);
  assert.equal(sigs[0]!.chainTrusted, false);
  assert.equal(sigs[0]!.intact, true);
  assert.equal(sigs[0]!.isValid, false);
  assert.equal(sigs[0]!.warnings.length, 1);

  assert.equal(sigs[1]!.cryptoValid, true);
  assert.equal(sigs[1]!.intact, false);
  assert.equal(sigs[1]!.isValid, false);
  assert.deepEqual(sigs[1]!.disallowedChanges, ["page added after signing"]);
  pdf.destroy();

  // Default OcrEngine constructor and fromDir fail cleanly with ModelNotFound.
  assert.throws(() => new rupdf.OcrEngine(), /ModelNotFound/);
  assert.throws(() => rupdf.OcrEngine.fromDir("/missing"), /ModelNotFound/);

  // Explicit fromBytes and template factories succeed.
  const ocrs = rupdf.OcrEngine.fromBytes(new Uint8Array([1, 2]), new Uint8Array([3, 4]));
  assert.equal(ocrFromBytesCalled, true);
  ocrs.destroy();

  const tpl = rupdf.OcrEngine.template();
  assert.equal(ocrTemplateCalled, true);
  tpl.destroy();
});
