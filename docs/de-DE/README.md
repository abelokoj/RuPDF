<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Sprache:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Schnell. Sicher. Reines Rust.

**RuPDF liest, rendert, bearbeitet, signiert und schwärzt PDF-Dateien.** Außerdem konvertiert es Office-Dokumente, E-Books, Vektorgrafiken und Bilder in über 35 Ausgabeformate. Alles läuft offline in einer reinen Rust-Engine ohne C- oder C++-Abhängigkeiten als CLI, Desktop-Viewer, Browser-WebViewer, MCP-Server und über sechs Sprachbindungen.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android und WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI-Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Eingabe- und 35+ Ausgabeformate"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Dokumentation"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Lizenz AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Schnellstart</a> · <a href="#features">Funktionen</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Sicherheit</a> · <a href="#build-it-yourself">Selbst bauen</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.4 herunterladen"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Dokumentation lesen"></a>

</div>

---

> **Beta-Status (`v0.1.0-beta.4`):** Bereit für Evaluation, Rendering, Konvertierung, Textextraktion und prüfbare Pipelines. Für rechtsverbindliche PDF/A-Archivzertifizierungen führen Sie neben RuPDF weiterhin externes [`veraPDF`](https://verapdf.org/) aus. Lesen Sie [Bekannte Grenzen](../reference/known-limits.md), [Fehlerbehebung](../guides/troubleshooting.md) und [`CHANGELOG.md`](../../CHANGELOG.md). Die Dokumentation finden Sie auf **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (Spiegel auf [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Welche Datei soll ich herunterladen?

Verifizierte **`v0.1.0-beta.4`**-Binärdateien und `SHA256SUMS.txt` erhalten Sie in den **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** (Registries wie crates.io, PyPI, npm, NuGet und Maven Central sind in der Beta noch nicht aktiv):

| Ihr Ziel | Diese Datei wählen (`v0.1.0-beta.4`) | Nächster Schritt |
|---|---|---|
| **Windows-Desktop-Viewer** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | Installer ausführen (auch für `x86` und `arm64` verfügbar) |
| **Windows-Kommandozeile** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | Installer ausführen, Terminal öffnen und `rupdf --version` starten |
| **macOS-Desktop-Viewer** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | `.dmg` öffnen und `RuPDF Viewer` in Programme ziehen |
| **macOS-Kommandozeile** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | Entpacken und `rupdf` im `PATH` ablegen |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` ausführen (auch `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` ausführen (auch `aarch64`) |
| **Älteres Linux / Alpine / Container** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | Entpacken und direkt ausführen (keine dynamischen Bibliotheken nötig) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b4-cp39-abi3-*.whl` für Ihr OS | `pip install --find-links . pyrupdf --pre` ausführen (**nicht** `rupdf` installieren) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` ausführen |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | Zum Classpath hinzufügen (entpackt und cacht JNI-Bibliotheken automatisch) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | In `app/libs/` ablegen (enthält alle 4 ABIs) |
| **Apple iOS und macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | Entpacken und als lokale Swift-Package-Abhängigkeit einbinden |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | Entpacken und `npm install` auf das enthaltene Archiv anwenden |

Beim Upgrade eines Debian-`.deb`-Pakets von `v0.1.0-beta.2` ist einmalig `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb` nötig. Die Paketmetadaten verwenden `0.1.0~beta.4`, damit das finale `0.1.0` sauber aktualisiert wird. In der vollständigen [Installationsanleitung](../getting-started/installation.md) finden Sie C/C++-SDKs, Cargo-Features und Paketmanager-Vorlagen.

<a id="quickstart"></a>

## ⚡ Schnellstart in 3 Befehlen

```bash
# Seiten mit 150 DPI als PNG rendern
rupdf draw -r 150 -o page-%d.png report.pdf

# Klartext oder Markdown in Lesereihenfolge extrahieren
rupdf draw -F txt -o report.txt report.pdf

# Personenbezogene Daten und alle eingebetteten Anhänge dauerhaft schwärzen (prüft die Ausgabe vor Exit-Code 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Was RuPDF bietet

<p align="center"><a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Vorschau des RuPDF-GPU-Desktop-Viewers mit einem wissenschaftlichen PDF und eingebettetem Vektor-Streudiagramm" width="880"></a></p>

| Bereich | Schwerpunkte |
|---|---|
| 🖼️ **Rendering und Anzeige** | Reiner Rust-Software-Rasterizer, ICC-v2/v4-Farbmanagement, CMYK-Überdruck, Streifen-Streaming ab 600 DPI (`rupdf raster`), nativer GPU-Desktop-Viewer (`rupdf-viewer`) und frameworkfreier Browser-WebViewer (`apps/webviewer/`). |
| 🔄 **29+ Eingänge zu 35+ Ausgängen** | Öffnet PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, älteres DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, Comics und über 15 Bild-Codecs. Exportiert nach PDF, EPS, SVG, Bildern, Druckströmen, Markdown, Office oder EPUB mit `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Bearbeitung, Formulare und Signatur** | Unveränderliche Snapshot-Bearbeitung, AcroForms, CSV/JSON-`multifill`, XFDF/FDF, entfernbare Stempel und Bates-Nummerierung, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD-Rechnungen sowie SHA-256-PAdES- und Ed25519-Signaturen. |
| 🔍 **Text, Tabellen, OCR und RAG** | Seitenweise Textextraktion in Lesereihenfolge (`--order <auto\|stream\|layout\|visual\|tags>`), 5-Strategien-Tabellenerkennung, überschriftenbewusste RAG-Chunks (`rupdf chunks`), Trigramm- und Fuzzy-Suche, Offline-Rust-OCR (`ocrs`/`rten`) und 21 Barcode-Symbologien. |
| 🔐 **Echte Schwärzung und Härtung** | Bereinigung von Inhaltsströmen, Pixeln, Linkzielen, Stream-Formularen, OCGs, Seitenbeschriftungen, JPEG-Metadaten und allen Anhängen mit verpflichtender Nachprüfung nach dem Speichern für Strings, nicht standardisierte PDF-Namen und Streams. Workspace-weites `#![forbid(unsafe_code)]`, `--timeout` und `--strict-warnings`. |
| 🧩 **Modulare Crates, MCP und SDKs** | Einheitliches Crate `rupdf` (7 additive Cargo-Features), schlankes Office-Crate `ruoffice`, CLI mit 43 Unterbefehlen, Sandbox-MCP-Server mit 11 Tools (`rupdf-mcp`) sowie C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift und `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Unabhängige Benchmarks (`v0.1.0-beta.3`, 30. Dezember 2026)

Ein unabhängiges Audit hat am 30. Dezember 2026 die veröffentlichten **`v0.1.0-beta.3`**-Binärdateien gemessen (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI unkomprimiert, ein Thread sofern nicht anders angegeben). Konfidenzintervalle, vollständige Tabellen und Leistungsänderungen von `v0.1.0-beta.4` stehen unter [Benchmarks und Verifikation](../benchmarks/index.md), Einschränkungen unter [Bekannte Grenzen](../reference/known-limits.md).

| Benchmark | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | Hinweise und `v0.1.0-beta.4`-Updates |
|---|---|---|---|---|
| **Visuelle Genauigkeit** (1.509 Dateien, 2.252 Prüfungen) | **`0 / 2.252` (`0,00%`)** | `24 / 2.303` | `3 / 2.294` | `0 / 355` auf 226 ungesehenen GovDocs1-Dateien (Platz 1 gemeinsam mit Xpdf, keine Rückschritte gegenüber `beta.2`) |
| **Lange Bücher** (12 bekannte / 10 neue, 1 Start/Datei) | **`19,1 s`** / **`14,5 s`** | `21,8 s` / `22,4 s` | `22,8 s` / `19,6 s` | Niedrigste Gesamtzeit (hayro `32,8 s` / `26,1 s`). Reine Rechenzeit insgesamt `18,9 s` / `14,2 s` |
| **Gemischte Dateien** (40 bekannte / 40 neue, 1 Start/Datei) | **`9,8 s`** / **`9,4 s`** | `10,1 s` / `10,2 s` | `11,4 s` / `10,2 s` | Reine Rechenzeit betrug PDFium `8,9 s` / `7,7 s`, RuPDF `9,3 s` / `8,5 s`, MuPDF `9,9 s` / `10,0 s`. `beta.4` nutzt gepackte 1-Bit-Scans (`U-08`) sowie schnelle `1:1`- und Vektorpfade |
| **Mehrkern** (300 Seiten, 8 Threads, CLI) | **`2,63 s`** | `8,89 s` | Single-Thread | 1 Thread `7,15 s` gegenüber MuPDF `10,2 s`. `beta.4` ergänzt dynamisches Work-Stealing und gestreifte Einzelseiten-Parallelität |
| **Textgeschwindigkeit** (40 bekannte / 40 neue Dateien) | `2,39 s` / `2,86 s` | `2,19 s` / **`1,80 s`** | `4,06 s` / `3,73 s` | `beta.3` fragte bei Textbefehlen OS-Schriften ab (`U-07`). `beta.4` aktiviert `skip_system_fonts` und `skip_images_and_clips` sowie Base-35-Aliase |
| **Web-Text-Recall** (254 Dateien, Wörter / Reihenfolge) | **`97,98%`** / `93,58%` | `97,11%` / `97,93%` | `97,85%` / **`98,22%`** | `--order stream` erreichte `95,86%` (`beta.4` verfeinert Spalten- und Zeilenreihenfolge sowie Silbentrennung, `U-10`) |
| **Beschädigte PDFs** (4.400 neu korrumpierte Dateien) | **`0` Abstürze / `0` Hänger** (`3.835` geöffnet) | `0` Abstürze (`1` &gt;15 s) | `0` Abstürze (`2` &gt;15 s) | hayro `805` Abstürze, Poppler `10` &gt;15 s. `39%` der nur von RuPDF geöffneten Dateien blieben mit Warnungen leer |
| **Druckfarben** (500 CMYK-Felder, CIE76) | `2,8` Schnitt | **`0,2`** Schnitt | `0,7` Schnitt | Verbessert von `5,8` in `beta.2` (Poppler `5,0`). `beta.4` wechselt auf eine 4D-CMYK-LUT für gestrichenes Papier mit Ziel `< 1,0` |
| **PDF/A und PDF/UA** (voller `veraPDF`-Korpus) | `1.026/1.333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` PDF/A-Fehlalarme, **`10/10`** konvertiert und signiert bestanden `veraPDF`. `beta.4` ergänzt 7 Konverter-Prüfungen und häufig verfehlte Regeln (`U-03`, `U-09`) |
| **Signaturen, Schwärzung und Plots** | **`18/18`** Signaturen, `35/39` ältere Geheimnisse | — | — | `beta.4` entfernt alle Anhänge unter `--scrub-attachments` (`U-04`), prüft alle nicht standardisierten PDF-Namen (`U-06`) und behebt verschachtelte LaTeX/Typst-Plots (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Kurze Codebeispiele

### Rust (`rupdf` und `ruoffice`, Edition 2024, MSRV 1.93)

Die Crates sind während der Beta noch nicht auf crates.io veröffentlicht. Binden Sie daher den fixierten Git-Release-Tag ein:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Minimaler PDF-only-Build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Schlankes Office-Crate (ohne JS-, OCR- oder Barcode-Abhängigkeiten):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
```

```rust
use rupdf::{Document, RenderConfig, TextOptions};

let doc = Document::open("report.pdf")?;
let page = doc.page(0)?;
let pix = page.render(&RenderConfig::for_dpi(150.0))?;
let text = page.text(&TextOptions::semantic())?;
println!("{}x{} px, {} lines", pix.width(), pix.height(), text.lines().len());
```

### Python (`pyrupdf`)

Der offizielle Paketname lautet **`pyrupdf`** (nicht `rupdf`, das auf PyPI zu einem anderen Projekt gehört). Installieren Sie ein heruntergeladenes Wheel mit `pip install --find-links . pyrupdf --pre`:

```python
import pyrupdf

with pyrupdf.open("report.pdf") as doc:
    page = doc[0]
    page.render(dpi=150.0).save("page-1.png")
    print(page.get_text("markdown"))
```

### TypeScript / WebAssembly (`@rupdf/wasm`)

```ts
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(pdfBytes, "report.pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
const pngBytes = pix.asPNG();
```

### Alle Sprachbindungen und Migrationsleitfäden

| Ökosystem | Schnellstart | Dokumentation |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Python-Referenz](../reference/python.md) · [Von PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS und WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM- und TS-Referenz](../reference/wasm-typescript.md) |
| **C11 und C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C-, C++- und C#-Referenz](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C-, C++- und C#-Referenz](../reference/c-cpp-csharp.md) |
| **Java, Android und iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android und iOS](../reference/java-android.md) |
| **Migration von anderen Tools** | Gegenüberstellung von CLI-Befehlen und APIs | [Von MuPDF](../migration/from-mupdf.md) · [Von PDFium, Poppler und qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Sicherheit und Schutz

- **100 % sicheres Rust.** Alle 20 Workspace-Crates erzwingen `#![forbid(unsafe_code)]`, und `cargo deny` verbietet `cc`, `cmake` und `bindgen` für Kern-Engine, CLI, MCP und WebAssembly.
- **Begrenzte Ressourcen und strenge Warnungen.** Harte `Limits`, flache und verschachtelte Form-XObject-Grenzen (`1.000.000`) mit einem Schutz gegen verstärkte Rekursion bei `4.096`, `--timeout <secs>`, `--max-form-expansions` sowie `--strict-warnings` schützen Server vor schädlichen Eingaben.
- **Verifizierte Schwärzung und vertrauliche Meldungen.** `rupdf redact` bereinigt Inhaltsströme, Pixel, Linkziele, Stream-Formularwerte, OCG-Namen, Seitenbeschriftungen, JPEG-Metadaten und alle Anhänge unter `--scrub-attachments`. Es öffnet die Datei erneut und prüft Strings, nicht standardisierte PDF-Namen und Streams vor Exit-Code `0`. Sicherheitslücken melden Sie vertraulich über [`SECURITY.md`](../../SECURITY.md), Details stehen im [Sicherheitsmodell](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Aus dem Quellcode bauen

Erfordert Rust `1.93+` (`stable`-Kanal in [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) ohne C- oder C++-Compiler für Kernbibliotheken, CLI, MCP oder WebAssembly. Für `rupdf-viewer` auf Linux-Desktops installieren Sie die Fenster-Header (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # Multicall-CLI rupdf + rupdf-raster
cargo install --path crates/viewer  # GPU-Desktop-Viewer
cargo install --path crates/mcp     # Sandbox-MCP-Server
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Dokumentation, Danksagung und Lizenz

- **Dokumentation:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (Read-the-Docs-Spiegel auf **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, Quelle in [`docs/index.md`](../index.md)).
- **Projekt-Governance:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) und [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Wichtige Open-Source-Abhängigkeiten:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts und skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs und rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (`AGPL-3.0-or-later` mit Font Exception) sowie Adobe CMap Resources und Glyph List (3-Clause BSD).

Lizenziert unter der **GNU Affero General Public License v3.0 oder neuer (`AGPL-3.0-or-later`)**. Den vollständigen Text finden Sie in [`LICENSE`](../../LICENSE).
