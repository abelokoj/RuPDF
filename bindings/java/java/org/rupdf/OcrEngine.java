package org.rupdf;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;

/**
 * Pure-Rust OCR engine handle backed by {@code rupdf_ocr::OcrsEngine} (from local {@code .rten}
 * models or in-memory bytes) or the explicit 40-glyph {@code rupdf_ocr::TemplateOcrEngine}.
 */
public class OcrEngine extends NativeHandle {
    /** One recognized word with bounding box and confidence score. */
    public static final class OcrWord {
        public final String text;
        public final Rect bounds;
        public final float confidence;

        public OcrWord(String text, Rect bounds, float confidence) {
            this.text = text;
            this.bounds = bounds;
            this.confidence = confidence;
        }
    }

    /** Complete OCR recognition output for a {@link Pixmap}. */
    public static final class OcrResult {
        public final String text;
        public final float meanConfidence;
        public final float skewDegrees;
        public final List<OcrWord> words;

        public OcrResult(String text, float meanConfidence, float skewDegrees, List<OcrWord> words) {
            this.text = text;
            this.meanConfidence = meanConfidence;
            this.skewDegrees = skewDegrees;
            this.words = words;
        }
    }

    private OcrEngine(long handle) {
        super(handle);
    }

    /**
     * Loads {@code OcrsEngine} from {@code modelDir} (or the {@code RUPDF_OCR_MODEL_DIR}
     * environment variable when {@code modelDir} is {@code null} or blank) for {@code language}.
     *
     * <p>Throws {@link RuPdfException} ({@code ModelNotFound}) when models are missing; never
     * silently falls back to the 40-glyph template engine.
     */
    public static OcrEngine fromDir(String modelDir, String language) {
        return new OcrEngine(NativeBridge.ocrEngineFromDir(modelDir, language));
    }

    /** Loads {@code OcrsEngine} from {@code modelDir} for English ({@code "eng"}). */
    public static OcrEngine fromDir(String modelDir) {
        return fromDir(modelDir, "eng");
    }

    /** Loads {@code OcrsEngine} from {@code RUPDF_OCR_MODEL_DIR} for English ({@code "eng"}). */
    public static OcrEngine fromDir() {
        return fromDir(null, "eng");
    }

    /** Loads {@code OcrsEngine} directly from in-memory {@code .rten} detection and recognition bytes. */
    public static OcrEngine fromBytes(byte[] detectionBytes, byte[] recognitionBytes) {
        return new OcrEngine(NativeBridge.ocrEngineFromBytes(detectionBytes, recognitionBytes));
    }

    /** Creates the explicit 40-glyph Latin/ASCII template OCR engine. */
    public static OcrEngine template() {
        return new OcrEngine(NativeBridge.ocrEngineTemplate());
    }

    /** Explicit alias for {@link #template()} (40-glyph Latin/ASCII template engine). */
    public static OcrEngine builtinLatin() {
        return template();
    }

    /** Runs OCR on {@code pixmap} with optional BCP 47 / Tesseract {@code language} code. */
    public OcrResult recognize(Pixmap pixmap, String language, CancelToken cancel) {
        Map<String, Object> m = JsonMini.asObject(JsonMini.parse(NativeBridge.ocrRecognizePixmapJson(
                requireHandle(),
                pixmap.requireHandle(),
                language,
                cancel != null ? cancel.rawHandleOrZero() : 0L)));
        List<Object> rawWords = JsonMini.asArray(m.get("words"));
        List<OcrWord> words = new ArrayList<>(rawWords.size());
        for (Object item : rawWords) {
            Map<String, Object> wm = JsonMini.asObject(item);
            words.add(new OcrWord(
                    JsonMini.asStringOrEmpty(wm.get("text")),
                    JsonMini.asRect(wm.get("bounds")),
                    JsonMini.asFloat(wm.get("confidence"), 0.0f)));
        }
        return new OcrResult(
                JsonMini.asStringOrEmpty(m.get("text")),
                JsonMini.asFloat(m.get("mean_confidence"), 0.0f),
                JsonMini.asFloat(m.get("skew_degrees"), 0.0f),
                words);
    }

    public OcrResult recognize(Pixmap pixmap) {
        return recognize(pixmap, "eng", null);
    }
}
