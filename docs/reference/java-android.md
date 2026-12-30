# Java (JVM 17+), Android (API 24+) & Apple iOS/macOS Bindings

RuPDF provides native bindings for **Desktop JVM** (`org.rupdf`, JDK 17+) and **Android** (`org.rupdf.android`, 4-ABI Android Library AAR, `minSdk = 24`, `compileSdk = 35`) in `bindings/java/`. It also ships a ready-to-use **Swift Package &amp; Apple XCFramework** (`RuPDF`, iOS 14+ &amp; macOS 12+) in `bindings/ios/`. Every native-backed Java handle extends `NativeHandle` (`AutoCloseable`) for deterministic cleanup inside `try`-with-resources blocks, and Swift classes manage native lifetime automatically via `deinit`.

---

## Gradle Setup (Desktop JVM & Android)

=== "Desktop JVM (`org.rupdf`)"

    The release JAR bundles prebuilt native JNI libraries under `META-INF/native/<os>-<arch>/`. When you call `Context.init()` or open any document, RuPDF detects your OS and CPU architecture and extracts the matching native library once to `<java.io.tmpdir>/rupdf-native/<version>-<sha16>/<libname>` (for example `%TEMP%\rupdf-native\...` on Windows). Subsequent runs verify the cached file's size and SHA-256 digest and load it directly, so repeated JVM runs never leak duplicate 48 MB temp libraries. No `-Djava.library.path` flag is required when using the release JAR.

    Maven Central coordinates are not published yet during beta. Place `rupdf-java-0.1.0-beta.3.jar` from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) in `libs/`, or build the JNI library locally from source:

    ```kotlin
    // Build the JNI library (`librupdf_java.{so,dylib}` / `rupdf_java.dll`) from Rust
    // cargo build --manifest-path bindings/java/Cargo.toml --release

    dependencies {
        // Use the release JAR from GitHub Releases until Maven Central publication is enabled:
        implementation(files("libs/rupdf-java-0.1.0-beta.3.jar"))
    }

    // Optional override when testing a locally compiled JNI binary:
    tasks.withType<Test> {
        systemProperty("rupdf.library.path", "/path/to/bindings/java/target/release")
    }
    ```

=== "Android 4-ABI AAR (`org.rupdf.android`)"

    The Android library module (`bindings/java/android/build.gradle.kts`) bundles size-optimized (`opt-level = "s"`) native JNI libraries (`librupdf_java.so`) under `src/main/jniLibs/<abi>/` for all **4 ABIs** (**`arm64-v8a`**, **`armeabi-v7a`**, **`x86_64`**, and **`x86`**). It also includes ProGuard/R8 keep rules (`consumer-rules.pro`) and targets Java 17 bytecode with `minSdk = 24`.

    Maven Central coordinates (`org.rupdf.android:rupdf-android`) are **not published yet** during beta. Download `rupdf-v0.1.0-beta.3-android.aar` from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases), place it in `app/libs/`, and depend on the local `.aar`:

    ```kotlin
    dependencies {
        implementation(files("libs/rupdf-v0.1.0-beta.3-android.aar"))
    }
    ```

---

## Core `org.rupdf` Classes

| Category | Classes |
|---|---|
| **Documents & Navigation** | `Document`, `Page`, `PDFDocument`, `PDFPage`, `Location`, `Outline`, `OutlineIterator`, `Link`, `LinkDestination` |
| **Rendering & Graphics** | `Pixmap`, `Bitmap`, `DisplayList`, `Device`, `DrawDevice`, `DisplayListDevice`, `BBoxDevice`, `ColorSpace`, `ColorParams`, `DefaultColorSpaces`, `Separation`, `Font`, `Image`, `Shade`, `Path`, `PathWalker`, `StrokeState`, `Text`, `TextWalker` |
| **Geometry** | `Point`, `Rect`, `RectI`, `Quad`, `Matrix` |
| **Text & Layout** | `StructuredText`, `StructuredTextWalker`, `DOM`, `Story`, `DocumentWriter` |
| **PDF Internals & Security** | `PDFObject`, `PDFAnnotation`, `PDFWidget`, `PDFGraftMap`, `PDFProcessor`, `PDFFilespecParams`, `DefaultAppearance`, `PKCS7Signer`, `PKCS7Verifier`, `PKCS7DistinguishedName` |
| **Barcodes, OCR & Utilities** | `Barcode`, `BarcodeInfo`, `OcrEngine`, `Archive`, `MultiArchive`, `TreeArchive`, `Buffer`, `FileStream`, `SeekableInputStream`, `CancelToken`, `Cookie`, `Context`, `RuPdfException`, `TryLaterException` |

---

## Desktop JVM Example

```java
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import org.rupdf.*;

public class DocumentPipeline {
    public static void main(String[] args) throws Exception {
        try (Document doc = Document.openDocument("report.pdf")) {
            System.out.printf("Pages: %d, Title: %s%n",
                    doc.countPages(),
                    doc.getMetaData(Document.META_INFO_TITLE));

            // Render page 0 at 150 DPI to PNG
            try (Page page = doc.loadPage(0);
                 Pixmap pix = page.toPixmap(Matrix.Scale(150f / 72f), ColorSpace.DeviceRGB, false)) {
                Files.write(Path.of("page-1.png"), pix.asPNG());

                // Extract reading-order text
                try (StructuredText st = page.toStructuredText()) {
                    System.out.println(st.asText());
                }

                // Decode any barcodes on the page
                for (BarcodeInfo code : page.decodeBarcodes()) {
                    System.out.printf("Barcode [%s]: %s%n", code.getFormat(), code.getText());
                }
            }

            // Parallel whole-document search across Rayon workers
            List<Document.SearchHit> hits = doc.searchAll("quarterly", true, false, null);
            System.out.println("Search hits: " + hits.size());

            // Validate PDF/A-2b if this is a PDFDocument
            PDFDocument pdf = doc.asPDF();
            if (pdf != null) {
                PDFDocument.ValidationReport report = pdf.validate("2b", null);
                System.out.println("PDF/A-2b conformant: " + report.conformant);
            }
        }
    }
}
```

### Progressive Range Loading (JVM & Android)

Open partially downloaded linearized PDFs with `Document.openProgressive(bytes, totalLength, availableRanges, "doc.pdf")`. When an operation needs an unfetched byte range, RuPDF throws `TryLaterException` so your HTTP fetcher can load just the missing range and retry.

---

## Android Integration (`org.rupdf.android`)

The Android module adds two zero-copy bridge classes in `org.rupdf.android`:

- **`AndroidDrawDevice`.** Extends `DrawDevice` to render pages or `DisplayList` tiles directly into an `android.graphics.Bitmap` (`Bitmap.Config.ARGB_8888`) via a direct `ByteBuffer` (`copyRgbaToDirectBuffer` &rarr; `Bitmap.copyPixelsFromBuffer`), eliminating intermediate JVM byte-array copies. Convenience helpers include `AndroidDrawDevice.drawPage(page, dpi)`, `drawPage(page, ctm, cookie)`, `drawDisplayList(list, ctm, tileBounds, cookie)`, and `fitPage(page, fitWidth, fitHeight)`.
- **`AndroidImage`.** Extends `org.rupdf.Image` to construct a native RuPDF image directly from an `android.graphics.Bitmap`.

### Android Kotlin Example

```kotlin
import android.graphics.Bitmap
import org.rupdf.Cookie
import org.rupdf.Document
import org.rupdf.android.AndroidDrawDevice

fun renderFitPage(pdfBytes: ByteArray, viewportWidthPx: Int, viewportHeightPx: Int): Bitmap {
    Document.openDocument(pdfBytes, "document.pdf").use { doc ->
        doc.loadPage(0).use { page ->
            val matrix = AndroidDrawDevice.fitPage(page, viewportWidthPx, viewportHeightPx)
            val cookie = Cookie()
            return AndroidDrawDevice.drawPage(page, matrix, cookie)
        }
    }
}
```

### Rendering Tiles for Smooth Pinch-Zoom

```kotlin
import android.graphics.Bitmap
import org.rupdf.DisplayList
import org.rupdf.Matrix
import org.rupdf.RectI
import org.rupdf.android.AndroidDrawDevice

fun renderTile(list: DisplayList, zoomScale: Float, tileX: Int, tileY: Int): Bitmap {
    val tileBounds = RectI(tileX, tileY, tileX + 512, tileY + 512)
    return AndroidDrawDevice.drawDisplayList(list, Matrix.Scale(zoomScale), tileBounds, null)
}
```

### Android Jetpack Compose Sample Viewer

See `bindings/java/android/viewer-sample/MainActivity.kt` for a ready-to-run Jetpack Compose starter viewer demonstrating document picking, page navigation, zoom, and zero-copy `AndroidDrawDevice` bitmap rendering.

---

## Apple iOS and macOS Swift Package (`XCFramework`)

RuPDF ships an official Swift Package in `bindings/ios/` (`Package.swift`, Swift 5.9+, targeting **iOS 14+** and **macOS 12+**) backed by a size-optimized (`opt-level = "s"`) **`RuPDF.xcframework`** combining:

- **iOS Device:** `aarch64-apple-ios`
- **iOS Simulator:** fat universal binary (`aarch64-apple-ios-sim` + `x86_64-apple-ios`)
- **macOS:** fat universal binary (`aarch64-apple-darwin` + `x86_64-apple-darwin`)

Prebuilt archives (`rupdf-v0.1.0-beta.3-apple-xcframework.zip`) are published with every release on [GitHub Releases](https://github.com/abelokoj/RuPDF/releases).

### Core Swift API (`bindings/ios/Sources/RuPDF/RuPDF.swift`)

| Type | Key Members |
|---|---|
| `RuPDF` | `RuPDF.version` |
| `RuPDFContext` | `init()`, `maxBitmapBytes`, `setMaxDecodedStreamBytes(_:)`, `open(path:)`, `open(data:hint:)` |
| `RuPDFDocument` | `open(path:context:)`, `open(data:hint:context:)`, `format`, `needsPassword`, `authenticate(password:)`, `pageCount`, `metadata(_:)`, `page(at:)` |
| `RuPDFPage` | `index`, `bounds` (`RuPDFRect`), `render(dpi:alpha:) -> RuPDFPixmap`, `extractText(format:)` |
| `RuPDFPixmap` | `width`, `height`, `stride`, `components`, `hasAlpha`, `samples() -> Data`, `encodePng() -> Data` |
| `RuPDFRect` / `RuPDFError` | `Sendable` page geometry rect (`x0, y0, x1, y1, width, height`) &amp; typed `LocalizedError` |

### Swift Example (iOS / macOS)

```swift
import Foundation
import RuPDF

func renderFirstPagePng(pdfData: Data) throws -> (title: String?, png: Data, text: String) {
    let ctx = try RuPDFContext()
    ctx.maxBitmapBytes = 128 * 1024 * 1024

    let doc = try ctx.open(data: pdfData, hint: "report.pdf")
    if doc.needsPassword {
        _ = try doc.authenticate(password: "open-sesame")
    }

    let title = try doc.metadata("title")
    let page = try doc.page(at: 0)
    let pixmap = try page.render(dpi: 150.0, alpha: true)
    let png = try pixmap.encodePng()
    let text = try page.extractText(format: "markdown")
    return (title, png, text)
}
```

### SwiftUI Sample Viewer

See `bindings/ios/SampleViewer/RuPDFViewerApp.swift` for a starter SwiftUI iOS/macOS viewer using `RuPDFDocument` and `RuPDFPage`.
