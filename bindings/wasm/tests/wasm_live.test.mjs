import assert from "node:assert/strict";
import { createRequire } from "node:module";
import test from "node:test";

import * as rupdf from "../dist/index.js";

const require = createRequire(import.meta.url);
const rawWasm = require("../pkg-node/rupdf_wasm.js");

const SAMPLE_PDF = new TextEncoder().encode(
  "%PDF-1.7\n" +
    "1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n" +
    "2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 /MediaBox [0 0 200 100] >> endobj\n" +
    "3 0 obj << /Type /Page /Parent 2 0 R /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >> endobj\n" +
    "4 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj\n" +
    "5 0 obj << /Length 44 >> stream\n" +
    "BT /F1 18 Tf 10 60 Td (Hello RuPDF WASM) Tj ET\n" +
    "endstream endobj\n" +
    "startxref\n0\n%%EOF\n",
);

const SELF_SIGNED_P12_B64 =
  "MIIEPgIBAzCCA+gGCSqGSIb3DQEHAaCCA9kEggPVMIID0TCCASgGCSqGSIb3DQEHAaCCARkEggEVMIIBETCCAQ0GCyqGSIb3" +
  "DQEMCgECoIG9MIG6MGYGCSqGSIb3DQEFDTBZMDgGCSqGSIb3DQEFDDArBBQcUrVD8SjqmvjX7/lDX4SaSxskqgICJxACASAw" +
  "DAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEPpwnV+pG6C7JySXjLMOBwYEUKBwqoxQj4JTazfh0SbPHqmjSpG8xJMppScM" +
  "6lfP+LYaHasqWZZXS4rEqv1nZwgZ2dxOd55SmMzqbv1Cj+osWjlodvYqMa4BoSHKllyGCWGwMT4wGQYJKoZIhvcNAQkUMQwe" +
  "CgByAHUAcABkAGYwIQYJKoZIhvcNAQkVMRQEElRpbWUgMTc5ODMzNzI5ODU1MDCCAqEGCSqGSIb3DQEHBqCCApIwggKOAgEA" +
  "MIIChwYJKoZIhvcNAQcBMGYGCSqGSIb3DQEFDTBZMDgGCSqGSIb3DQEFDDArBBSdkfUW7N5qW3SEMjUqP534PUVq6gICJxAC" +
  "ASAwDAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEIpqANpda77MY5Pfcx7A5ZqAggIQ+wjDVBYHQqiqH32h9peUcGTo/v6N" +
  "ATa7/NnnsFbfS6MDf/NMTBivnFkH7Id+0BrPQSmgcvTZVSfkftndO2KQawotJEjS35wSOH+odBJ4onnuySHEaPVwGSB0Fhcz" +
  "D/Yn2snVkWKTw8BqEp9UctA8I2iTBmgQLXlLBc6+WGKhNngLYBoBBl0LnPU7R0noLUhRvMQxRBePvgw3ybd5Hr/xx16MKfmU" +
  "ztxSW0zYJ7gglpdApWCc/zbd4bcgW9kWaUXPD6atMclvB3ywneUSGTF8CiE2Xhx7y9z7Xl5fj0oEU0rtTLmBsuokw8L8Cpw3S" +
  "m+sbw8H+1TWZg212ek1fhV38YJmIcUDwe0HbwCojKEuMjfd5NGkvY2Qlj9knXKxc/WPRKfUUyIElfKgGALdLgkSrluGUW/Ob" +
  "lfuH+YGnE6iEGCnIH+mRPhlAHOQBRwUDTq+7I8IyE1B8pNXAkXscJodsN1GESZzjUSVl9M1yJyiJUP6qpTLZbbizRB92rONv" +
  "NXwkCnNJB+Khegs7MhE5Gqh7T0GYa2ATTcK0yyG5mbbMpQa4efJ0REDWrUcH8Vi3CtgIqWOcHXapA2ZxRNAYmoIta5ouIgCI" +
  "bkhcPCoo7fwIRr9SDY1+H4nTNwH3DgSZ46dr+tAZ27slE6Y4d6L/GsPdlYR+M9N+KH66fcqK/szZpM4HGQAP3s94gpJXF12P" +
  "U+lME0wMTANBglghkgBZQMEAgEFAAQgpFi+m0UUdJFag66AkRtU6o4EOMFu0xD8P3vq2AhjExYEFBk1Bx7nXiHgbPsOEHwi" +
  "efhV8zd5AgInEA==";

const SELF_SIGNED_CERT_B64 =
  "MIIBjTCCATKgAwIBAgIIGkGnxvKhCKswCgYIKoZIzj0EAwIwLDEOMAwGA1UEChMFUnVQREYxGjAYBgNVBAMTEVJ1UERGIFRl" +
  "c3QgU2lnbmVyMCAXDTIwMDEwMTA1MDAwMFoYDzIxMTkxMjA4MDUwMDAwWjAsMQ4wDAYDVQQKEwVSdVBERjEaMBgGA1UEAxMR" +
  "UnVQREYgVGVzdCBTaWduZXIwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARyU4eVuPe/UnPe49/DsrR+p0coUFjFxnKzXPYO" +
  "KTRG0gJlpfkhBRTu2VRK28mf7qRXb+7AeIc4cqWyK6gkezS0ozwwOjAdBgNVHQ4EFgQUZAafamrWYkEEBs906efTKSvvrDcw" +
  "CwYDVR0PBAQDAgKEMAwGA1UdEwQFMAMBAf8wCgYIKoZIzj0EAwIDSQAwRgIhAIw56uoXN2t2RRJ75pe4cxIQ+1uabbb0f3DJ" +
  "iNpgyO/bAiEA2SQFARsUdBb0gztljDc9qlsbgThvNCRPD1U0otRqN8Y=";

function fromBase64(b64) {
  return new Uint8Array(Buffer.from(b64, "base64"));
}

test("Live compiled .wasm executes open, render, text extraction, idempotent devices, font embedding, and trusted signatures", async () => {
  await rupdf.initRuPdf();
  assert.ok(rupdf.version().length > 0);
  assert.match(rupdf.releaseDate(), /^\d{4}-\d{2}-\d{2}$/);
  await rupdf.initRuPdf(rawWasm);
  assert.ok(rupdf.version().length > 0);

  // 1. Open, render, and extract text from a real PDF via compiled WASM.
  const doc = rupdf.Document.openDocument(SAMPLE_PDF, "sample.pdf");
  try {
    assert.equal(doc.isPDF(), true);
    assert.equal(doc.countPages(), 1);
    const page = doc.loadPage(0);
    try {
      const bounds = page.getBounds();
      assert.equal(Math.round(bounds.width), 200);
      assert.equal(Math.round(bounds.height), 100);

      const cs = rupdf.ColorSpace.DeviceRGB;
      const pix = page.toPixmap(rupdf.Matrix.identity(), cs, true, true);
      try {
        assert.equal(pix.getWidth(), 200);
        assert.equal(pix.getHeight(), 100);
        const png = pix.asPNG();
        assert.equal(png[0], 0x89);
        assert.equal(png[1], 0x50);
      } finally {
        pix.destroy();
        cs.destroy();
      }

      const st = page.toStructuredText();
      try {
        const text = st.asText();
        assert.ok(text.includes("Hello RuPDF WASM"), `unexpected extracted text: ${text}`);
      } finally {
        st.destroy();
      }
    } finally {
      page.destroy();
    }
  } finally {
    doc.destroy();
  }

  // 2. Idempotent destroy() and [Symbol.dispose]() on real WASM DrawDevice, DisplayListDevice, and BBoxDevice.
  const cs = rupdf.ColorSpace.DeviceRGB;
  const pix = new rupdf.Pixmap(cs, 0, 0, 16, 16, true);
  try {
    const drawDev = new rupdf.DrawDevice(pix);
    drawDev.destroy();
    drawDev.destroy();
    drawDev[Symbol.dispose]();

    const dlDev = new rupdf.DisplayListDevice([0, 0, 100, 100]);
    const list = dlDev.finish();
    list.destroy();
    dlDev.destroy();
    dlDev.destroy();
    dlDev[Symbol.dispose]();

    const bboxDev = new rupdf.BBoxDevice();
    bboxDev.destroy();
    bboxDev.destroy();
    bboxDev[Symbol.dispose]();
  } finally {
    pix.destroy();
    cs.destroy();
  }

  // 3. Real font embedding (addFont, addSimpleFont, addCJKFont) writes /FontDescriptor, stream, /W, and /ToUnicode.
  const pdf = new rupdf.PDFDocument();
  try {
    const pageObj = pdf.insertPage(0, 300, 200, 0);
    pageObj.destroy();

    const font = new rupdf.Font("Helvetica");
    try {
      const type0 = pdf.addFont(font);
      try {
        const toUnicode = type0.get("ToUnicode");
        assert.equal(toUnicode.isNull(), false);
        toUnicode.destroy();

        const descendants = type0.get("DescendantFonts");
        const cidRef = descendants.get(0);
        const cid = cidRef.resolve();
        const fdRef = cid.get("FontDescriptor");
        const fd = fdRef.resolve();
        const w = cid.get("W");
        assert.equal(fd.isDictionary(), true);
        assert.equal(w.isArray(), true);
        const ff2 = fd.get("FontFile2");
        const ff3 = fd.get("FontFile3");
        const ff1 = fd.get("FontFile");
        const hasFontStream = !ff2.isNull() || !ff3.isNull() || !ff1.isNull();
        assert.equal(hasFontStream, true, "addFont must embed font program bytes");
        ff1.destroy();
        ff3.destroy();
        ff2.destroy();
        w.destroy();
        fd.destroy();
        fdRef.destroy();
        cid.destroy();
        cidRef.destroy();
        descendants.destroy();
      } finally {
        type0.destroy();
      }

      const simple = pdf.addSimpleFont(font, "WinAnsi");
      try {
        const widths = simple.get("Widths");
        const fdRef = simple.get("FontDescriptor");
        const fd = fdRef.resolve();
        assert.equal(widths.isArray(), true);
        assert.equal(fd.isDictionary(), true);
        fd.destroy();
        fdRef.destroy();
        widths.destroy();
      } finally {
        simple.destroy();
      }

      const cjk = pdf.addCJKFont(font, "Japan1", 0);
      try {
        const toUnicode = cjk.get("ToUnicode");
        assert.equal(toUnicode.isNull(), false);
        toUnicode.destroy();
      } finally {
        cjk.destroy();
      }
    } finally {
      font.destroy();
    }

    // 4. Digital signature verification without vs with DER & PEM trusted roots.
    const p12 = fromBase64(SELF_SIGNED_P12_B64);
    const rootDer = fromBase64(SELF_SIGNED_CERT_B64);
    const rootPem = new TextEncoder().encode(
      `-----BEGIN CERTIFICATE-----\n${SELF_SIGNED_CERT_B64}\n-----END CERTIFICATE-----\n`,
    );
    pdf.signPkcs12(p12, "testpw", { fieldName: "SigWasm", reason: "LiveTest", location: "CI" });

    const untrusted = pdf.verifySignatures();
    assert.equal(untrusted.length, 1);
    assert.equal(untrusted[0].fieldName, "SigWasm");
    assert.equal(untrusted[0].cryptoValid, true);
    assert.equal(untrusted[0].intact, true);
    assert.equal(untrusted[0].chainTrusted, false);
    assert.equal(untrusted[0].isValid, false);

    const trustedDer = pdf.verifySignatures([rootDer]);
    assert.equal(trustedDer.length, 1);
    assert.equal(trustedDer[0].chainTrusted, true);
    assert.equal(trustedDer[0].isValid, true);

    const trustedPem = pdf.verifySignatures([rootPem]);
    assert.equal(trustedPem.length, 1);
    assert.equal(trustedPem[0].chainTrusted, true);
    assert.equal(trustedPem[0].isValid, true);
  } finally {
    pdf.destroy();
  }
});
