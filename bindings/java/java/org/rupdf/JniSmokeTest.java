package org.rupdf;

import java.io.IOException;
import java.nio.ByteBuffer;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Base64;
import java.util.List;

/**
 * Standalone JNI smoke test runner executed in CI via {@code java -Djava.library.path=...}.
 *
 * <p>Exercises {@link Context}, {@link Document}, {@link PDFDocument}, {@link PDFPage},
 * {@link PDFObject}, {@link PDFAnnotation}, {@link PDFWidget}, {@link PDFProcessor},
 * {@link Pixmap}, {@link Bitmap}, {@link Story}, {@link DOM}, {@link BufferInputStream},
 * {@link BufferOutputStream}, {@link MultiArchive}, {@link LinkDestination}, {@link Cookie},
 * {@link StrokeState}, {@link DocumentWriter}, {@link StructuredText}, {@link Barcode},
 * {@link BarcodeInfo}, and {@link OcrEngine} without external test jars.
 */
public final class JniSmokeTest {
    private JniSmokeTest() {}

    private static void check(boolean condition, String message) {
        if (!condition) {
            throw new AssertionError(message);
        }
    }

    public static void main(String[] args) throws IOException {
        Context.init();
        check(Context.isInitialized(), "Context should initialize native library");
        String ver = Context.version();
        check(ver != null && !ver.isBlank(), "Context.version() should be non-empty");
        check(ColorSpace.DeviceRGB.getNumberOfComponents() == 3, "DeviceRGB must have 3 components");

        // Pure-JVM LinkDestination factories & getters
        LinkDestination xyz = LinkDestination.XYZ(0, 3, 72.0f, 700.0f, 1.5f);
        check(xyz.getType() == LinkDestination.LINK_XYZ, "XYZ type mismatch");
        check(xyz.getPage() == 3 && xyz.getChapter() == 0, "XYZ page/chapter mismatch");
        check(Math.abs(xyz.getX() - 72.0f) < 1e-4f && Math.abs(xyz.getY() - 700.0f) < 1e-4f, "XYZ coords mismatch");
        check(Math.abs(xyz.getZoom() - 1.5f) < 1e-4f, "XYZ zoom mismatch");
        LinkDestination fitR = LinkDestination.FitR(2, 10.0f, 20.0f, 110.0f, 220.0f);
        check(fitR.getType() == LinkDestination.LINK_FIT_R, "FitR type mismatch");
        check(Math.abs(fitR.getWidth() - 100.0f) < 1e-4f && Math.abs(fitR.getHeight() - 200.0f) < 1e-4f, "FitR size mismatch");
        check(LinkDestination.Fit(1).getType() == LinkDestination.LINK_FIT, "Fit type mismatch");
        check(LinkDestination.FitB(1).getType() == LinkDestination.LINK_FIT_B, "FitB type mismatch");
        check(LinkDestination.FitH(1, 50.0f).getType() == LinkDestination.LINK_FIT_H, "FitH type mismatch");
        check(LinkDestination.FitBH(1, 50.0f).getType() == LinkDestination.LINK_FIT_BH, "FitBH type mismatch");
        check(LinkDestination.FitV(1, 25.0f).getType() == LinkDestination.LINK_FIT_V, "FitV type mismatch");
        check(LinkDestination.FitBV(1, 25.0f).getType() == LinkDestination.LINK_FIT_BV, "FitBV type mismatch");

        long beforeHandles = Context.activeHandleCount();

        // Cookie & StrokeState round-trip
        try (Cookie cookie = new Cookie();
             StrokeState stroke = new StrokeState(
                     StrokeState.LINE_CAP_ROUND,
                     StrokeState.LINE_CAP_SQUARE,
                     StrokeState.LINE_CAP_TRIANGLE,
                     StrokeState.LINE_JOIN_BEVEL,
                     2.5f,
                     8.0f,
                     1.25f,
                     new float[] {4.0f, 2.0f})) {
            cookie.setProgressMax(10);
            cookie.setProgress(4);
            cookie.incrementErrorCount();
            cookie.setIncomplete(true);
            check(cookie.getProgress() == 4 && cookie.getProgressMax() == 10, "Cookie progress mismatch");
            check(cookie.getErrorCount() == 1 && cookie.incomplete(), "Cookie error/incomplete mismatch");
            check(!cookie.isAborted(), "Cookie should not start aborted");
            cookie.abort();
            check(cookie.isAborted(), "Cookie should report isAborted() after abort()");

            check(stroke.getStartCap() == StrokeState.LINE_CAP_ROUND, "StrokeState startCap mismatch");
            check(stroke.getDashCap() == StrokeState.LINE_CAP_SQUARE, "StrokeState dashCap mismatch");
            check(stroke.getEndCap() == StrokeState.LINE_CAP_TRIANGLE, "StrokeState endCap mismatch");
            check(stroke.getLineJoin() == StrokeState.LINE_JOIN_BEVEL, "StrokeState lineJoin mismatch");
            check(Math.abs(stroke.getLineWidth() - 2.5f) < 1e-4f, "StrokeState lineWidth mismatch");
            check(Math.abs(stroke.getMiterLimit() - 8.0f) < 1e-4f, "StrokeState miterLimit mismatch");
            check(Math.abs(stroke.getDashPhase() - 1.25f) < 1e-4f, "StrokeState dashPhase mismatch");
            check(stroke.getDashes().length == 2, "StrokeState dashes length mismatch");
        }

        // BufferInputStream & BufferOutputStream
        try (Buffer buf = new Buffer();
             BufferOutputStream out = new BufferOutputStream(buf)) {
            out.write('R');
            out.write("uPDF-Stream".getBytes(StandardCharsets.UTF_8));
            check(out.size() == 12, "BufferOutputStream size mismatch");
            try (BufferInputStream in = new BufferInputStream(out.getBuffer())) {
                check(in.markSupported(), "BufferInputStream must support mark");
                check(in.available() == 12, "BufferInputStream available mismatch");
                check(in.read() == 'R', "BufferInputStream first byte mismatch");
                in.mark(32);
                byte[] chunk = new byte[4];
                check(in.read(chunk, 0, 4) == 4, "BufferInputStream slice read mismatch");
                check("uPDF".equals(new String(chunk, StandardCharsets.UTF_8)), "BufferInputStream slice mismatch");
                in.reset();
                check(in.skip(5) == 5, "BufferInputStream skip mismatch");
                byte[] rest = in.readAllBytes();
                check("Stream".equals(new String(rest, StandardCharsets.UTF_8)), "BufferInputStream tail mismatch");
            }
        }

        // DOM XML & HTML parsing, traversal, mutation, and serialization
        try (DOM dom = DOM.parseXML("<Doc version=\"1\"><Item id=\"a\">Alpha</Item></Doc>")) {
            DOM root = dom.root();
            check("Doc".equals(root.getTag()), "DOM root tag mismatch: " + root.getTag());
            check("1".equals(root.getAttribute("version")), "DOM root attribute mismatch");
            DOM item = root.find("Item", "id", "a");
            check(item != null && "Alpha".equals(item.getText()), "DOM find/getText mismatch");
            DOM sibling = root.addChild("Item");
            sibling.setAttribute("id", "b").setText("Beta");
            DOM cloned = sibling.cloneNode();
            cloned.setAttribute("id", "c").setText("Gamma");
            sibling.insertAfter(cloned);
            check(item.nextSibling() != null, "DOM nextSibling mismatch");
            check("Doc".equals(item.parent().getTag()), "DOM parent mismatch");
            String removed = root.removeAttribute("version");
            check("1".equals(removed) && root.getAttribute("version") == null, "DOM removeAttribute mismatch");
            try (Buffer xmlBuf = root.saveToBuffer()) {
                String xml = xmlBuf.asString();
                check(xml.contains("<Item id=\"b\">Beta</Item>") && xml.contains("Gamma"), "DOM serialized XML mismatch");
            }
            cloned.remove();
            check(!root.toString().contains("Gamma"), "DOM remove() should detach node");
        }

        // MultiArchive mounting
        try (TreeArchive a1 = new TreeArchive();
             TreeArchive a2 = new TreeArchive();
             MultiArchive multi = new MultiArchive()) {
            a1.add("hello.txt", "hello".getBytes(StandardCharsets.UTF_8));
            a2.add("font.css", "body {}".getBytes(StandardCharsets.UTF_8));
            multi.mount(a1, "");
            multi.mount(a2, "assets/");
            check(multi.countEntries() == 2, "MultiArchive countEntries mismatch");
            check(multi.hasEntry("hello.txt") && multi.hasEntry("assets/font.css"), "MultiArchive hasEntry mismatch");
            check(multi.listEntries().size() == 2, "MultiArchive listEntries mismatch");
            try (Buffer entryBuf = multi.readEntry("assets/font.css")) {
                check("body {}".equals(entryBuf.asString()), "MultiArchive readEntry mismatch");
            }
        }

        // PDFDocument, PDFPage, PDFObject, PDFAnnotation, PDFWidget, PDFProcessor, bake (PRO-08)
        byte[] savedPdf;
        try (PDFDocument pdf = new PDFDocument()) {
            check(pdf.isPDF(), "new PDFDocument must report isPDF()");
            check(pdf.countPages() == 0, "empty PDFDocument should have 0 pages");

            try (PDFObject pageObj = pdf.insertPage(0, 612.0f, 792.0f, 0)) {
                check(pageObj.isDictionary(), "inserted page object must be a dictionary");
                check(pageObj.isIndirect() && pageObj.asIndirect() > 0, "inserted page must be indirect");
            }
            check(pdf.countPages() == 1, "PDFDocument should have 1 page after insertPage");
            check(pdf.canUndo(), "PDFDocument should support undo after insertPage");

            try (PDFPage page = pdf.loadPage(0)) {
                check(Math.abs(page.getBounds().width() - 612.0f) < 0.5f, "page width mismatch");
                check(Math.abs(page.getBounds().height() - 792.0f) < 0.5f, "page height mismatch");
                check(page.getRotation() == 0, "initial page rotation should be 0");

                try (PDFAnnotation note = page.createAnnotation(
                        PDFAnnotation.TYPE_SQUARE, new Rect(72.0f, 72.0f, 160.0f, 140.0f))) {
                    note.setContents("JNI smoke annotation");
                    note.setAuthor("Tester");
                    note.setColor(new float[] {0.9f, 0.2f, 0.1f});
                    note.setInteriorColor(new float[] {1.0f, 1.0f, 0.8f});
                    note.setBorderWidth(2.0f);
                    note.setPopup(new Rect(170.0f, 72.0f, 300.0f, 160.0f));
                    check("JNI smoke annotation".equals(note.getContents()), "annotation contents mismatch");
                    check("Tester".equals(note.getAuthor()), "annotation author mismatch");
                    check(note.hasColor() && note.hasInteriorColor(), "annotation color flags mismatch");
                    check(note.hasPopup(), "annotation popup flag mismatch");
                    note.clearInteriorColor();
                    check(!note.hasInteriorColor(), "clearInteriorColor failed");
                    try (DisplayList annotDl = note.toDisplayList()) {
                        check(annotDl.getBounds().width() > 0.0f, "annotation DisplayList bounds empty");
                    }
                }

                try (PDFWidget textWidget = page.createWidget(
                        PDFWidget.TYPE_TEXT, "customer.name", new Rect(72.0f, 200.0f, 260.0f, 228.0f))) {
                    check(textWidget.getFieldType() == PDFWidget.TYPE_TEXT, "widget fieldType mismatch");
                    check("customer.name".equals(textWidget.getName()), "widget name mismatch");
                    check(textWidget.setTextValue("Ada Lovelace"), "widget setTextValue rejected");
                    check("Ada Lovelace".equals(textWidget.getValue()), "widget getValue mismatch");
                    PDFWidget.TextWidgetLayout layout = textWidget.layoutTextWidget();
                    check(layout.lines.length >= 1 && "Ada Lovelace".equals(layout.lines[0].text),
                            "widget layoutTextWidget mismatch");
                    textWidget.setEditingState(true);
                    check(textWidget.editingState(), "widget editingState mismatch");
                }

                try (Pixmap pix = page.toPixmap(Matrix.Scale(1.0f), ColorSpace.DeviceRGB, true);
                     Bitmap bmp = pix.toBitmap()) {
                    check(pix.getWidth() == 612 && pix.getHeight() == 792, "pixmap dimensions mismatch");
                    pix.setSample(5, 5, 0, 123);
                    check(pix.getSample(5, 5, 0) == 123, "pixmap getSample/setSample mismatch");
                    check(pix.asPNG().length > 8, "PNG output too short");
                    check(pix.asPNM().length > 8, "PNM output too short");
                    check(pix.asPAM().length > 8, "PAM output too short");
                    check(pix.digest().length == 32, "pixmap digest length mismatch");
                    check(bmp.getWidth() == 612, "bitmap width mismatch");

                    try (Pixmap scaled = pix.scale(120, 160);
                         Pixmap gray = scaled.convertToColorSpace(ColorSpace.DeviceGray);
                         Pixmap deskewed = gray.deskew();
                         Pixmap warped = scaled.autowarp()) {
                        check(scaled.getWidth() == 120 && scaled.getHeight() == 160, "scaled pixmap mismatch");
                        check(gray.getNumberOfComponents() == (gray.getAlpha() ? 2 : 1),
                                "gray pixmap component mismatch");
                        check(Float.isFinite(gray.detectSkew()), "detectSkew must be finite");
                        check(deskewed.getWidth() > 0 && warped.getWidth() > 0, "deskew/autowarp failed");
                    }

                    ByteBuffer direct = ByteBuffer.allocateDirect(pix.getWidth() * pix.getHeight() * 4);
                    int copied = pix.copyRgbaToDirectBuffer(direct);
                    check(copied == pix.getWidth() * pix.getHeight() * 4, "RGBA direct buffer byte count mismatch");
                }
            }

            check(pdf.hasAcroForm(), "PDFDocument should report hasAcroForm()");
            String xfdf = pdf.exportXFDF();
            check(xfdf != null && xfdf.contains("Ada Lovelace"), "exported XFDF missing field value");
            byte[] fdf = pdf.exportFDF();
            check(fdf.length > 16, "exported FDF unexpectedly short");
            pdf.importFDF(fdf);

            pdf.addEmbeddedFile("readme.txt", "Attachment payload".getBytes(StandardCharsets.UTF_8));
            check(pdf.countEmbeddedFiles() == 1, "embedded file count mismatch");
            check(Arrays.equals(
                    "Attachment payload".getBytes(StandardCharsets.UTF_8),
                    pdf.extractEmbeddedFile("readme.txt")), "extracted attachment mismatch");
            check(pdf.deleteEmbeddedFile("readme.txt") && pdf.countEmbeddedFiles() == 0,
                    "deleteEmbeddedFile failed");

            pdf.setOutline(new Outline[] {new Outline("Page One", 0, true, null)});
            check(pdf.loadOutline().length == 1, "setOutline/loadOutline mismatch");

            PDFDocument.AuditReport audit = pdf.audit();
            check(audit.totalObjects > 0, "audit totalObjects should be positive");
            pdf.deduplicate();
            pdf.subsetFonts();

            // PRO-08: bake flattens interactive widget + annotation appearances into page content
            pdf.bake(true, true);
            List<String> seenOps = new ArrayList<>();
            PDFProcessor inspector = new PDFProcessor() {
                @Override
                public void op_Do(String name) {
                    seenOps.add("Do:" + name);
                }

                @Override
                public void op_re(float x, float y, float w, float h) {
                    seenOps.add("re");
                }
            };
            inspector.processPage(pdf, 0);
            inspector.processStream("q 1 0 0 rg 10 20 30 40 re f Q\n".getBytes(StandardCharsets.ISO_8859_1));
            check(seenOps.contains("re"), "PDFProcessor failed to dispatch op_re");

            savedPdf = pdf.saveToBytes("compress");
            check(savedPdf.length > 64, "saved PDF bytes unexpectedly small");
        }

        try (Document reopened = Document.openDocument(savedPdf, "smoke.pdf")) {
            check(reopened instanceof PDFDocument, "reopened PDF should instantiate PDFDocument");
            check(reopened.countPages() == 1, "reopened PDF should have 1 page");
        }

        try (TreeArchive archive = new TreeArchive()) {
            archive.add("style.css", "p { color: #222222; }".getBytes(StandardCharsets.UTF_8));
            try (Story story = new Story(
                    "<html><body><h1>RuPDF JNI Smoke</h1><p>Verified over JNI.</p></body></html>",
                    "",
                    archive,
                    12.0f);
                 DOM storyDom = story.document();
                 DocumentWriter writer = DocumentWriter.toMemory("pdf", "")) {
                check(storyDom.find("h1") != null, "Story.document() DOM missing h1");
                Rect pageBox = new Rect(0.0f, 0.0f, 595.0f, 842.0f);
                Rect contentBox = new Rect(72.0f, 72.0f, 523.0f, 770.0f);
                Story.PlaceResult placed = story.place(contentBox);
                check(placed.filled != null, "Story.place should return filled rect");
                try (Device dev = writer.beginPage(pageBox)) {
                    story.draw(dev, Matrix.Identity());
                }
                writer.endPage();
                byte[] storyPdf = writer.finishToBytes();
                check(storyPdf.length > 100, "Story PDF bytes too short");

                try (Document doc = Document.openDocument(storyPdf, "story.pdf");
                     Page page = doc.loadPage(0);
                     StructuredText stext = page.toStructuredText();
                     Pixmap pix = page.toPixmap(Matrix.Scale(1.0f), ColorSpace.DeviceRGB, false)) {
                    check(stext.asText().contains("RuPDF JNI Smoke"), "extracted text missing heading");
                    check(stext.getCharCount() > 5, "StructuredText charCount too small");
                    check(pix.getWidth() == 595 && pix.getHeight() == 842, "rendered Story page size mismatch");
                }
            }
        }

        // BarcodeInfo encode -> toSVG / toPixmap / toDisplayList -> decode
        BarcodeInfo encodedQr = BarcodeInfo.encode(BarcodeInfo.FORMAT_QR, "https://example.com/rupdf", 4);
        check("https://example.com/rupdf".equals(encodedQr.getText()), "BarcodeInfo text mismatch");
        check(encodedQr.toSVG().contains("<svg"), "BarcodeInfo SVG missing <svg>");
        check(encodedQr.getPoints().length == 4, "BarcodeInfo points count mismatch");
        try (Pixmap qr = encodedQr.toPixmap();
             DisplayList qrDl = encodedQr.toDisplayList(new Rect(0, 0, 120, 120));
             OcrEngine ocr = OcrEngine.template()) {
            check(qrDl.getEventCount() > 0, "BarcodeInfo DisplayList should have events");
            List<BarcodeInfo> decoded = BarcodeInfo.decode(qr);
            check(!decoded.isEmpty(), "BarcodeInfo QR should decode");
            check("https://example.com/rupdf".equals(decoded.get(0).getText()), "Decoded BarcodeInfo text mismatch");
            check(decoded.get(0).getRawBytes().length > 0, "Decoded BarcodeInfo rawBytes empty");
            check(ocr.recognize(qr) != null, "OCR recognition returned null");
        }

        // N-56 / OCR-01: OcrsEngine.fromDir and default addOcrLayer fail cleanly without models
        boolean ocrFromDirFailed = false;
        try (OcrEngine ignored = OcrEngine.fromDir("nonexistent_rupdf_ocr_models_dir")) {
            check(false, "OcrEngine.fromDir should fail when models are missing");
        } catch (RuPdfException expected) {
            ocrFromDirFailed = true;
        }
        check(ocrFromDirFailed, "OcrEngine.fromDir did not throw on missing models");

        // N-80: Context AA/ICC wiring to Rust, real Image DPI & interpolate, real Document.countChapters
        Context.setAntiAliasLevel(0);
        check(Context.getAntiAliasLevel() == 0, "Context AA level 0 mismatch");
        Context.disableICC();
        check(!Context.isICCEnabled(), "Context ICC disable mismatch");
        Context.setAntiAliasLevel(8);
        check(Context.getAntiAliasLevel() == 8, "Context AA level 8 mismatch");
        Context.enableICC();
        check(Context.isICCEnabled(), "Context ICC enable mismatch");

        try (Pixmap dpiPix = new Pixmap(ColorSpace.DeviceRGB, 16, 16, false)) {
            dpiPix.clear(255);
            dpiPix.setResolution(300, 300);
            byte[] png300 = dpiPix.asPNG();
            try (Image fromPng = new Image(png300);
                 Image fromPix = new Image(dpiPix)) {
                check(fromPng.getXResolution() == 300 && fromPng.getYResolution() == 300,
                        "Image PNG DPI mismatch: " + fromPng.getXResolution() + "x" + fromPng.getYResolution());
                check(fromPix.getXResolution() == 300 && fromPix.getYResolution() == 300,
                        "Image Pixmap DPI mismatch: " + fromPix.getXResolution() + "x" + fromPix.getYResolution());
                check(!fromPng.getInterpolate(), "Default Image.getInterpolate should be false");
            }
        }

        // N-33, BND-01, N-68, PRO-02: rearrangePages, encrypted save, unknown option rejection, honest signatures
        try (PDFDocument pdf = new PDFDocument()) {
            check(pdf.countChapters() == 0, "Empty PDFDocument should report 0 chapters");
            try (PDFObject ignored0 = pdf.insertPage(0, 100.0f, 100.0f, 0);
                 PDFObject ignored1 = pdf.insertPage(1, 200.0f, 100.0f, 0);
                 PDFObject ignored2 = pdf.insertPage(2, 300.0f, 100.0f, 0)) {
                check(pdf.countChapters() == 1, "Populated PDFDocument should report 1 chapter");
            }

            pdf.rearrangePages(new int[] {2, 0, 2});
            check(pdf.countPages() == 3, "rearrangePages count mismatch");
            try (PDFPage p0 = pdf.loadPage(0);
                 PDFPage p1 = pdf.loadPage(1);
                 PDFPage p2 = pdf.loadPage(2)) {
                check(Math.abs(p0.getBounds().width() - 300.0f) < 0.5f, "rearranged p0 width mismatch");
                check(Math.abs(p1.getBounds().width() - 100.0f) < 0.5f, "rearranged p1 width mismatch");
                check(Math.abs(p2.getBounds().width() - 300.0f) < 0.5f, "rearranged p2 width mismatch");
            }

            // Unknown save option and unknown encryption algorithm must throw RuPdfException
            boolean unknownRejected = false;
            try {
                pdf.saveToBytes("bogus-option=yes");
            } catch (RuPdfException expected) {
                unknownRejected = true;
            }
            check(unknownRejected, "Unknown PDF save option must throw RuPdfException");

            boolean badAlgoRejected = false;
            try {
                pdf.saveToBytes("encrypt=rot13,user-password=secret");
            } catch (RuPdfException expected) {
                badAlgoRejected = true;
            }
            check(badAlgoRejected, "Unknown encrypt algorithm must throw RuPdfException");

            // AES-256 encrypted save must actually encrypt the output PDF
            byte[] encBytes = pdf.saveToBytes("encrypt=aes-256,user-password=secret,owner-password=owner");
            try (Document locked = Document.openDocument(encBytes, "enc.pdf")) {
                check(locked.needsPassword(), "Encrypted PDF must report needsPassword()");
                check(!locked.authenticatePassword("wrong"), "Wrong password must be rejected");
                check(locked.authenticatePassword("secret"), "Correct user password must unlock PDF");
                check(!locked.needsPassword(), "Unlocked PDF must not report needsPassword()");
                check(locked.countPages() == 3, "Unlocked PDF page count mismatch");
                PDFDocument unlockedPdf = locked.asPDF();
                check(unlockedPdf != null, "Unlocked PDF should return PDFDocument");
                byte[] openBytes = unlockedPdf.saveToBytes("decrypt");
                try (Document reopenedOpen = Document.openDocument(openBytes, "open.pdf")) {
                    check(!reopenedOpen.needsPassword(), "Decrypted PDF should not need password");
                }
            }
        }

        // N-68 / PRO-02: self-signed signature must report cryptoValid=true, chainTrusted=false, isValid=false;
        // trusted root makes isValid=true; post-signing disallowed edit makes intact=false and isValid=false.
        byte[] testP12 = Base64.getDecoder().decode(
                "MIIEPgIBAzCCA+gGCSqGSIb3DQEHAaCCA9kEggPVMIID0TCCASgGCSqGSIb3DQEHAaCCARkEggEVMIIBETCCAQ0GCyqGSIb3"
                + "DQEMCgECoIG9MIG6MGYGCSqGSIb3DQEFDTBZMDgGCSqGSIb3DQEFDDArBBQcUrVD8SjqmvjX7/lDX4SaSxskqgICJxACASAw"
                + "DAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEPpwnV+pG6C7JySXjLMOBwYEUKBwqoxQj4JTazfh0SbPHqmjSpG8xJMppScM"
                + "6lfP+LYaHasqWZZXS4rEqv1nZwgZ2dxOd55SmMzqbv1Cj+osWjlodvYqMa4BoSHKllyGCWGwMT4wGQYJKoZIhvcNAQkUMQwe"
                + "CgByAHUAcABkAGYwIQYJKoZIhvcNAQkVMRQEElRpbWUgMTc5ODMzNzI5ODU1MDCCAqEGCSqGSIb3DQEHBqCCApIwggKOAgEA"
                + "MIIChwYJKoZIhvcNAQcBMGYGCSqGSIb3DQEFDTBZMDgGCSqGSIb3DQEFDDArBBSdkfUW7N5qW3SEMjUqP534PUVq6gICJxAC"
                + "ASAwDAYIKoZIhvcNAgkFADAdBglghkgBZQMEASoEEIpqANpda77MY5Pfcx7A5ZqAggIQ+wjDVBYHQqiqH32h9peUcGTo/v6N"
                + "ATa7/NnnsFbfS6MDf/NMTBivnFkH7Id+0BrPQSmgcvTZVSfkftndO2KQawotJEjS35wSOH+odBJ4onnuySHEaPVwGSB0Fhcz"
                + "D/Yn2snVkWKTw8BqEp9UctA8I2iTBmgQLXlLBc6+WGKhNngLYBoBBl0LnPU7R0noLUhRvMQxRBePvgw3ybd5Hr/xx16MKfmU"
                + "ztxSW0zYJ7gglpdApWCc/zbd4bcgW9kWaUXPD6atMclvB3ywneUSGTF8CiE2Xhx7y9z7Xl5fj0oEU0rtTLmBsuokw8L8Cpw3S"
                + "m+sbw8H+1TWZg212ek1fhV38YJmIcUDwe0HbwCojKEuMjfd5NGkvY2Qlj9knXKxc/WPRKfUUyIElfKgGALdLgkSrluGUW/Ob"
                + "lfuH+YGnE6iEGCnIH+mRPhlAHOQBRwUDTq+7I8IyE1B8pNXAkXscJodsN1GESZzjUSVl9M1yJyiJUP6qpTLZbbizRB92rONv"
                + "NXwkCnNJB+Khegs7MhE5Gqh7T0GYa2ATTcK0yyG5mbbMpQa4efJ0REDWrUcH8Vi3CtgIqWOcHXapA2ZxRNAYmoIta5ouIgCI"
                + "bkhcPCoo7fwIRr9SDY1+H4nTNwH3DgSZ46dr+tAZ27slE6Y4d6L/GsPdlYR+M9N+KH66fcqK/szZpM4HGQAP3s94gpJXF12P"
                + "U+lME0wMTANBglghkgBZQMEAgEFAAQgpFi+m0UUdJFag66AkRtU6o4EOMFu0xD8P3vq2AhjExYEFBk1Bx7nXiHgbPsOEHwi"
                + "efhV8zd5AgInEA==");
        byte[] testCertDer = Base64.getDecoder().decode(
                "MIIBjTCCATKgAwIBAgIIGkGnxvKhCKswCgYIKoZIzj0EAwIwLDEOMAwGA1UEChMFUnVQREYxGjAYBgNVBAMTEVJ1UERGIFRl"
                + "c3QgU2lnbmVyMCAXDTIwMDEwMTA1MDAwMFoYDzIxMTkxMjA4MDUwMDAwWjAsMQ4wDAYDVQQKEwVSdVBERjEaMBgGA1UEAxMR"
                + "UnVQREYgVGVzdCBTaWduZXIwWTATBgcqhkjOPQIBBggqhkjOPQMBBwNCAARyU4eVuPe/UnPe49/DsrR+p0coUFjFxnKzXPYO"
                + "KTRG0gJlpfkhBRTu2VRK28mf7qRXb+7AeIc4cqWyK6gkezS0ozwwOjAdBgNVHQ4EFgQUZAafamrWYkEEBs906efTKSvvrDcw"
                + "CwYDVR0PBAQDAgKEMAwGA1UdEwQFMAMBAf8wCgYIKoZIzj0EAwIDSQAwRgIhAIw56uoXN2t2RRJ75pe4cxIQ+1uabbb0f3DJ"
                + "iNpgyO/bAiEA2SQFARsUdBb0gztljDc9qlsbgThvNCRPD1U0otRqN8Y=");
        try (PDFDocument signPdf = new PDFDocument();
             PKCS7Signer signer = new PKCS7Signer(testP12, "testpw");
             PKCS7Verifier trustedVerifier = new PKCS7Verifier()) {
            try (PDFObject ignored = signPdf.insertPage(0, 200.0f, 100.0f, 0)) {
                // inserted
            }
            signPdf.sign(signer, "Sig1", "Smoke", "Lab");
            List<PKCS7Verifier.SignatureReport> untrusted = signPdf.verifySignatures();
            check(untrusted.size() == 1, "Expected 1 signature report");
            PKCS7Verifier.SignatureReport uRep = untrusted.get(0);
            check(uRep.cryptoValid, "Self-signed signature should have cryptoValid=true");
            check(uRep.intact, "Untampered signature should have intact=true");
            check(!uRep.chainTrusted, "Self-signed signature without root must have chainTrusted=false");
            check(!uRep.isValid(), "Self-signed signature without root must have isValid()=false");

            trustedVerifier.addTrustedRoot(testCertDer);
            List<PKCS7Verifier.SignatureReport> trusted = signPdf.verifySignatures(trustedVerifier);
            check(trusted.size() == 1 && trusted.get(0).chainTrusted && trusted.get(0).isValid(),
                    "Signature with supplied trusted root should be valid");

            try (PDFObject ignoredTamper = signPdf.insertPage(1, 200.0f, 100.0f, 0)) {
                // disallowed post-signing page addition
            }
            byte[] tamperedBytes = signPdf.saveToBytes("incremental");
            try (Document tamperedDoc = Document.openDocument(tamperedBytes, "tampered.pdf")) {
                PDFDocument tamperedPdf = tamperedDoc.asPDF();
                check(tamperedPdf != null, "Tampered doc should be PDFDocument");
                List<PKCS7Verifier.SignatureReport> tamperedReports =
                        tamperedPdf.verifySignatures(trustedVerifier);
                check(tamperedReports.size() == 1, "Expected 1 signature on tampered PDF");
                check(!tamperedReports.get(0).intact, "Tampered PDF must report intact=false");
                check(!tamperedReports.get(0).isValid(), "Tampered PDF must report isValid()=false");
            }
        }

        // Verify non-destructive DrawDevice.flush(), Pixmap.clear(), PDFObject.asLong() 64-bit precision,
        // incremental multi-stroke ink annotations, Greek/Cyrillic simple font encodings, and RuPdfInputStream.
        try (Pixmap clearPix = new Pixmap(ColorSpace.DeviceRGB, 0, 0, 8, 8, true)) {
            clearPix.clear(255);
            check(clearPix.getSample(0, 0, 3) == 255, "clear(255) should leave alpha opaque");
            clearPix.clear();
            check(clearPix.getSample(0, 0, 3) == 0, "clear() on alpha pixmap should clear transparent zero");

            try (DrawDevice dev = new DrawDevice(clearPix);
                 Path rectPath = new Path()) {
                rectPath.moveTo(0, 0);
                rectPath.lineTo(4, 0);
                rectPath.lineTo(4, 4);
                rectPath.lineTo(0, 4);
                rectPath.closePath();
                dev.fillPath(rectPath, false, Matrix.Identity(), ColorSpace.DeviceRGB, new float[] {1.0f, 0.0f, 0.0f}, 1.0f);
                dev.flush();
                // Device must remain open for subsequent draws after flush().
                dev.fillPath(rectPath, false, Matrix.Translate(4.0f, 4.0f), ColorSpace.DeviceRGB, new float[] {0.0f, 0.0f, 1.0f}, 1.0f);
            }
            check(clearPix.getSample(1, 1, 0) > 200, "First flushed red draw should be present");
            check(clearPix.getSample(5, 5, 2) > 200, "Second draw after flush() should also succeed");
        }

        try (PDFDocument utilPdf = new PDFDocument();
             Font helvetica = new Font("Helvetica")) {
            long precise = (1L << 55) + 7L;
            try (PDFObject bigInt = utilPdf.newInteger(precise)) {
                check(bigInt.asLong() == precise, "PDFObject.asLong() must preserve >53-bit integers");
            }
            try (PDFObject greekFont = utilPdf.addSimpleFont(helvetica, PDFDocument.ENCODING_GREEK);
                 PDFObject greekEnc = greekFont.get("Encoding");
                 PDFObject cyrFont = utilPdf.addSimpleFont(helvetica, PDFDocument.ENCODING_CYRILLIC);
                 PDFObject cyrEnc = cyrFont.get("Encoding")) {
                check(greekEnc.isDictionary(), "Greek simple font should emit custom Encoding dictionary");
                check(cyrEnc.isDictionary(), "Cyrillic simple font should emit custom Encoding dictionary");
            }
            try (PDFObject ignoredPage = utilPdf.insertPage(0, 300.0f, 300.0f, 0);
                 PDFPage p = utilPdf.loadPage(0);
                 PDFAnnotation ink = p.createAnnotation(PDFAnnotation.TYPE_INK, new Rect(10, 10, 100, 100))) {
                ink.addInkListStroke();
                ink.addInkListStrokeVertex(15.0f, 15.0f);
                ink.addInkListStrokeVertex(35.0f, 35.0f);
                ink.addInkListStroke();
                ink.addInkListStrokeVertex(50.0f, 20.0f);
                ink.addInkListStrokeVertex(80.0f, 60.0f);
                Point[][] strokes = ink.getInkList();
                check(strokes.length == 2 && strokes[0].length == 2 && strokes[1].length == 2,
                        "Incremental addInkListStroke + addInkListStrokeVertex must preserve 2 distinct strokes");
                try (DisplayList annotDl = ink.toDisplayList()) {
                    check(annotDl.getBounds().width() > 0.0f, "Isolated annotation display list should have valid bounds");
                }
            }
        }

        try (RuPdfInputStream ris = new RuPdfInputStream("RuPDF".getBytes(StandardCharsets.UTF_8))) {
            check(ris.available() == 5 && ris.read() == 'R', "RuPdfInputStream should read bytes cleanly");
        }

        long afterHandles = Context.activeHandleCount();
        check(afterHandles == beforeHandles,
                "native handle leak detected: before=" + beforeHandles + ", after=" + afterHandles);
        System.out.println("RuPDF Java JNI smoke test passed (version " + ver + ").");
    }
}
