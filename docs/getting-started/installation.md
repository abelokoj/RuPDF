# Installation

RuPDF ships prebuilt beta binaries and installers on [GitHub Releases](https://github.com/abelokoj/RuPDF/releases), modular Rust crates (`rupdf` and `ruoffice`), package-manager manifests, and a browser starter WebViewer (`apps/webviewer/`). Native bindings cover Python, C/C++, C# (.NET 8), Java, Android, Apple iOS/macOS, and WebAssembly/TypeScript.

## Which File Should I Download? (`v0.1.0-beta.6`)

Download verified release artifacts directly from **[github.com/abelokoj/RuPDF/releases](https://github.com/abelokoj/RuPDF/releases)** and check every download against `SHA256SUMS.txt`. Pick the row matching your goal:

| Your System / Goal | Take This File | Then Do This |
|---|---|---|
| **Windows desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | Run the installer (supports clean upgrades over older betas) |
| **Windows command line** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | Run the installer, then open a terminal and run `rupdf --version` |
| **macOS desktop viewer** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | Open the `.dmg` and drag `RuPDF Viewer` to Applications |
| **macOS command line** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | Extract and place `rupdf` on your `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | Run `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` (also `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | Run `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` (also `aarch64`) |
| **Older Linux / Alpine / containers** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | Extract and run directly (zero dynamic library dependencies) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b6-cp39-abi3-*.whl` matching your OS | Run `pip install --find-links . pyrupdf --pre` in that folder |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | Run `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | Add to your classpath (auto-extracts and caches bundled JNI libs) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | Place in `app/libs/` and depend via `files("libs/rupdf-v0.1.0-beta.6-android.aar")` |
| **Apple iOS & macOS (SwiftPM)** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | Unzip and add as a local Swift Package dependency |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | Unpack and install with `npm install ./rupdf-wasm-*.tgz` |

!!! note "Upgrading Linux `.deb` from `v0.1.0-beta.2`"
    Uploaded `.deb` and `.rpm` filenames use dots (`rupdf_0.1.0.beta.6_amd64.deb`, `rupdf-0.1.0.beta.6-1.x86_64.rpm`) to match `SHA256SUMS.txt` verbatim on GitHub Releases. Internal package metadata still uses tilde sorting (`0.1.0~beta.6`) so final `0.1.0` upgrades cleanly. Users upgrading a `.deb` directly from `v0.1.0-beta.2` need one downgrade pass (`sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb`).

### Complete Release Matrix (`v0.1.0-beta.6`)

| Platform | Artifacts Included |
|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi`/`.zip` (`rupdf` + `rupdf-raster` shim + `rupdf-mcp`), dedicated desktop GUI installer (`RuPDF-Viewer-*.msi`/`.zip`), shared C/C++ SDK (`rupdf-c-sdk-*.zip`), static C/C++ archive (`rupdf-c-static-*.zip`), plus Winget &amp; Scoop templates. All binaries embed Win32 `VERSIONINFO` metadata and release dates (not Authenticode-signed yet during beta). |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI tarballs (`rupdf` + `rupdf-raster` symlink + `rupdf-mcp`), `RuPDF-Viewer-*.dmg`, shared &amp; static C/C++ SDKs, plus Homebrew formula &amp; cask templates under `packaging/homebrew/`. |
| **Linux** (`x86_64`, `aarch64`, static `musl`, `i686`, `armv7`) | Desktop packages target **`glibc 2.35+`** (Debian 12/13, Ubuntu 22.04+, RHEL 9/10). Filenames use dots (`rupdf_0.1.0.beta.6_amd64.deb`, `rupdf-0.1.0.beta.6-1.x86_64.rpm`) while internal metadata keeps `0.1.0~beta.6` so final `0.1.0` upgrades cleanly. Includes `.deb`, `.rpm`, `.tar.gz`, static `musl` archives, shared &amp; static C/C++ SDKs, plus AppImage &amp; Flatpak templates. |
| **Apple iOS / macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` (`RuPDF.xcframework` + `Package.swift` + Swift wrapper + SwiftUI sample). |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` bundling all **4 ABIs** (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`). |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf` `0.1.0b6` `cp39-abi3` wheels for Linux (`manylinux` + `musllinux`), Windows (`x64`/`x86`/`arm64`), macOS (`arm64`/`x86_64`), plus clean `pyrupdf-0.1.0b6.tar.gz` sdist. |
| **WebAssembly / TS** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` (`web`, `bundler`, and `nodejs` targets + TypeScript declarations). |
| **.NET 8 (C#)** | Multi-RID `RuPDF.0.1.0-beta.6.nupkg` (`win-x64/x86/arm64`, `linux-x64/arm64/arm`, `osx-x64/arm64`). |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` (auto-extracts and caches bundled JNI libs in `<java.io.tmpdir>/rupdf-native/`), clean `-sources.jar`, `-javadoc.jar`, and `rupdf-java-natives-v0.1.0-beta.6.tar.gz`. |

!!! note "Package Registry Pre-Publication Status"
    During the `v0.1.0-beta.6` pre-release cycle, packages are distributed via **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases)** and Git dependencies until crates.io, PyPI (`pyrupdf`), npm (`@rupdf/wasm`), NuGet (`RuPDF`), and Maven Central publication is enabled. Avoid running `pip install rupdf`, because the `rupdf` name on PyPI belongs to an unrelated third-party project.

---

## Prerequisites & Toolchain (Building from Source)

- **Rust Toolchain:** Rust **1.93+** (Rust 2024 edition, enforced via `rust-version = "1.93"` in workspace `Cargo.toml`). Install or update via [rustup](https://rustup.rs/).
- **No C/C++ compiler required** to build the Rust engine (`rupdf`, `ruoffice`), CLI, MCP server, or WebAssembly target. (Building the optional C/C++ wrapper examples uses CMake 3.20+ and a C11/C++20 compiler.)

---

## Rust Libraries (`rupdf` & `ruoffice`)

### Unified `rupdf` Crate & Modular Cargo Features

Add `rupdf` from Git in your `Cargo.toml` until crates.io publication is enabled (all seven additive features are enabled in `default` for out-of-the-box completeness):

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
```

Or pick only the subsystems your application needs with `default-features = false`:

```toml
[dependencies]
# Minimal PDF-only engine (no e-books, Office, OCR, barcodes, JS, or 7z)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
```

| Feature | Default | Enables |
|---|---|---|
| `pdf` | Enabled | PDF 1.0–2.0 parsing, repair, rendering, editing, forms, signing, redaction, PDF/A, PDF/UA, PDF/X (`rupdf-pdf`) |
| `ebooks` | Enabled | EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, EPS, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` unsupported), OFD, comic archives (`rupdf-reflow`) |
| `office` | Enabled | DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX, legacy DOC/XLS/PPT, and Mustache HTML/DOCX templates (`rupdf-reflow`) |
| `ocr` | Enabled | Pure-Rust `ocrs`/`rten` &amp; Safetensors OCR plus layout/chart/KV intelligence (`rupdf-ocr`) |
| `barcode` | Enabled | Pure-Rust 1D/2D encoder &amp; decoder across 21 symbologies (`rupdf-barcode`) |
| `js` | Enabled | Sandboxed JavaScript engine for AcroForm scripts and `rupdf run` (`rupdf-js`) |
| `sevenz` | Enabled | Reading `.cb7` / `.7z` archives (`rupdf-core/sevenz`) |

### Lean Office-Only Sibling Crate (`ruoffice`)

If you only need to read, render, template, extract tables or text from, or convert Office documents (`DOCX`, `XLSX`, `PPTX`, `ODT`, `ODS`, `ODP`, `HWPX`, legacy `.doc`/`.xls`/`.ppt`), depend directly on **`ruoffice`** (`crates/ruoffice`). It omits `rupdf-js`, `rupdf-ocr`, and `rupdf-barcode`:

```toml
[dependencies]
ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }

# Or disable PDF export to omit `rupdf-pdf` as well:
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false }
```

| Feature (`ruoffice`) | Default | Enables |
|---|---|---|
| `pdf-export` | Enabled | `OfficeDocument::to_pdf()` native PDF output via `rupdf-pdf` |

---

## Command-Line, Viewer & MCP Binaries

Build and install workspace binaries directly with Cargo:

=== "CLI (`rupdf` multicall + `rupdf-raster`)"

    ```bash
    cargo install --path crates/cli
    ```

    This installs:

    - **`rupdf`.** 44-subcommand Swiss Army knife for rendering, conversion, editing, signing, redaction, validation, PDF/UA remediation, OCR, barcodes, RAG chunking, and JS automation. It also supports **multicall dispatch**, invoking banded printer rasterization via `rupdf raster <args...>` or a `rupdf-raster` symlink/shim to eliminate duplicate binary size in release packages.
    - **`rupdf-raster`.** Standalone streaming/banded printer rasterizer (`PWG`, `URF`, `PCL`, `PCLm`, `PS`, `TIFF`, `PNG`, `PSD`, `PNM`).

=== "Desktop Viewer (`rupdf-viewer`)"

    ```bash
    cargo install --path crates/viewer
    ```

    Installs **`rupdf-viewer`**, the cross-platform `wgpu` + `winit` + `accesskit` GPU document viewer with pure-Rust HTTPS progressive loading enabled by default (`features = ["https"]`).

    To build without HTTPS networking support:

    ```bash
    cargo install --path crates/viewer --no-default-features
    ```

=== "MCP Server (`rupdf-mcp`)"

    ```bash
    cargo install --path crates/mcp
    ```

    Installs **`rupdf-mcp`**, the newline-delimited JSON-RPC 2.0 stdio [Model Context Protocol](https://modelcontextprotocol.io/) server exposing 11 sandboxed document tools.

=== "Release Build (Workspace)"

    ```bash
    cargo build --release -p rupdf-cli -p rupdf-viewer -p rupdf-mcp
    ```

    Binaries are written to `target/release/` as `rupdf`, `rupdf-raster`, `rupdf-viewer`, and `rupdf-mcp` (`.exe` on Windows).

---

## Python (`pyrupdf`)

Requires **Python 3.9+** (`abi3-py39` wheel, releases the GIL for multi-threaded parallelism). The official package name is **`pyrupdf`** (not `rupdf`, which belongs to an unrelated project on PyPI).

=== "Prebuilt Beta Wheel"

    Download the wheel matching your OS and architecture from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) into a folder and install with `--find-links` (works reliably across PowerShell, `cmd.exe`, and Unix shells without shell wildcard issues):

    ```bash
    pip install --find-links . pyrupdf --pre
    ```

    You can also pass the exact downloaded wheel filename directly to `pip install`. Once PyPI publication is enabled, `pip install pyrupdf` will install directly.

=== "From Source (Maturin)"

    ```bash
    pip install "maturin>=1.7,<2.0"
    cd bindings/python
    maturin develop --release
    ```

    To build a distributable wheel:

    ```bash
    cd bindings/python
    maturin build --release
    pip install --find-links target/wheels pyrupdf --pre
    ```

=== "Verify Installation"

    ```bash
    python -c "import pyrupdf; print(pyrupdf.__version__, pyrupdf.__release_date__)"
    ```

---

## C11 & C++20 (`rupdf_c` / `rupdf.hpp`)

Download the compact shared SDK (`rupdf-c-sdk-<tag>-<os>-<arch>`) or separate static library archive (`rupdf-c-static-<tag>-<os>-<arch>`) from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases), or build from source with **CMake 3.20+** (`bindings/cpp/CMakeLists.txt`):

```bash
# 1. Build the native library (produces librupdf_c.{so,dylib,a} or rupdf_c.{dll,lib})
cargo build --manifest-path bindings/cpp/Cargo.toml --release

# 2. Configure & build C11/C++20 targets with CMake
cmake -S bindings/cpp -B bindings/cpp/build -DRUPDF_RUST_PROFILE=release
cmake --build bindings/cpp/build
```

In your own `CMakeLists.txt`:

```cmake
# Link C11 ABI
target_link_libraries(my_c_app PRIVATE RuPDF::rupdf_c)

# Or link header-only C++20 RAII wrapper (rupdf.hpp)
target_link_libraries(my_cpp_app PRIVATE RuPDF::rupdf_cpp)
```

Pass `-DRUPDF_LINK_STATIC=ON` to link statically against `librupdf_c.a` / `rupdf_c.lib`.

---

## C# / .NET 8 (`RuPDF`)

The C# binding (`bindings/csharp/RuPDF.csproj`) targets **`net8.0`** with full Native AOT (`IsAotCompatible=true`) and trimming compatibility (`EnableTrimAnalyzer=true`), backed by `rupdf_c`.

=== "Prebuilt NuGet Package"

    Download `RuPDF.0.1.0-beta.6.nupkg` from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases), which bundles native libraries for all 8 desktop RIDs (`win-x64`, `win-x86`, `win-arm64`, `linux-x64`, `linux-arm64`, `linux-arm`, `osx-x64`, `osx-arm64`). Reference the prerelease package from a local NuGet feed with `--prerelease`:

    ```bash
    dotnet add package RuPDF --prerelease --source ./local-nupkgs
    ```

=== "From Source"

    ```bash
    # 1. Build the native C-ABI library
    cargo build --manifest-path bindings/cpp/Cargo.toml --release

    # 2. Build and test the .NET 8 assembly
    dotnet build bindings/csharp/RuPDF.csproj -c Release
    dotnet test bindings/csharp/tests/RuPDF.Tests.csproj -c Release
    ```

---

## Java (JVM 17+), Android (4-ABI AAR) & Apple iOS/macOS (`RuPDF.xcframework`)

=== "Desktop JVM (Gradle)"

    ```bash
    # 1. Build the JNI shared library (`librupdf_java.{so,dylib}` / `rupdf_java.dll`)
    cargo build --manifest-path bindings/java/Cargo.toml --release

    # 2. Build JAR & run JUnit 5 tests
    cd bindings/java
    ./gradlew test -Drupdf.library.path=target/release
    ```

=== "Android 4-ABI AAR (API 24+)"

    Download `rupdf-<tag>-android.aar` from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases), pre-built with `opt-level = "s"` across all **4 ABIs** (`arm64-v8a`, `armeabi-v7a`, `x86_64`, and `x86`). Alternatively, cross-compile from source with `cargo-ndk`:

    ```bash
    cargo ndk \
      -t arm64-v8a -t armeabi-v7a -t x86_64 -t x86 \
      -o bindings/java/android/src/main/jniLibs \
      build --release --manifest-path bindings/java/Cargo.toml

    cd bindings/java
    ./gradlew :android:assembleRelease
    ```

    See `bindings/java/android/viewer-sample/MainActivity.kt` for a Jetpack Compose sample viewer.

=== "Apple iOS & macOS XCFramework (SwiftPM)"

    Download `rupdf-<tag>-apple-xcframework.zip` from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases). This ready-to-use Swift Package (`bindings/ios/Package.swift`, iOS 14+ &amp; macOS 12+) includes the `RuPDF` Swift wrapper (`bindings/ios/Sources/RuPDF/RuPDF.swift`). Its `RuPDF.xcframework` is compiled with `opt-level = "s"` for iOS device `arm64`, iOS Simulator `arm64`+`x86_64`, and macOS `arm64`+`x86_64`.

    Add the unpacked package directory as a local Swift Package dependency in Xcode or `Package.swift`:

    ```swift
    dependencies: [
        .package(path: "../RuPDF-apple-xcframework"),
    ]
    ```

    See `bindings/ios/SampleViewer/RuPDFViewerApp.swift` and the [Java, Android &amp; iOS Bindings Reference](../reference/java-android.md#apple-ios-and-macos-swift-package-xcframework) for full API details.

---

## WebAssembly, TypeScript (`@rupdf/wasm`) & Starter WebViewer (`apps/webviewer/`)

Requires Node.js **20+**, `wasm32-unknown-unknown` (`rustup target add wasm32-unknown-unknown`), and `wasm-bindgen-cli` or [wasm-pack](https://drager.github.io/wasm-pack/) when building from source. You can also download `rupdf-wasm-v0.1.0-beta.6.tar.gz` directly from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases).

```bash
cd bindings/wasm
npm install

# Browser / bundler bundle (ES modules + Web Worker pool)
npm run build:wasm && npm run build:ts

# Node.js bundle
npm run build:wasm:node && npm run build:ts
npm test
```

Package exports exposed by `@rupdf/wasm`:

- `@rupdf/wasm`. Core classes (`Document`, `Page`, `Pixmap`, `PDFDocument`, `Story`, `Barcode`, `OcrEngine`, `ProgressiveDocument`, `initRuPdf`).
- `@rupdf/wasm/pool`. `RenderPool` multi-worker parallel rendering/search manager.
- `@rupdf/wasm/worker`. Dedicated Web Worker entry point.

### Running the Starter Browser WebViewer (`apps/webviewer/`)

RuPDF includes a zero-framework, dark/light-mode browser document viewer in `apps/webviewer/` built directly on `@rupdf/wasm` and `RenderPool`. It provides drag-and-drop or file-picker loading, page navigation, zoom, text search &amp; copy, PNG download, and a metadata drawer:

```bash
cd apps/webviewer
npm install
npm start
```
