<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Sprache:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Schnell. Sicher. Reines Rust.

Eine unabhängige, zu 100 % speichersichere (`#![forbid(unsafe_code)]`) Dokumenten-Engine, von Grund auf in reinem Rust und ohne C/C++-Engine-Abhängigkeiten entwickelt. Sie deckt PDF, Office, E-Books, EPS, SVG, OCR, Barcodes, Schwärzung, digitale Signaturen und RAG über die modularen Crates `rupdf` und `ruoffice` ab. Der Workspace liefert eine CLI mit 43 Unterbefehlen, einen GPU-Desktop-Viewer, einen Browser-WebViewer, einen Sandbox-MCP-Server und sechs native Sprachbindungen.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android und WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI-Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Eingabe- und 35+ Ausgabeformate"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Dokumentation"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Lizenz AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Warum es existiert</a> · <a href="#overview">Überblick</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#download">Download</a> · <a href="#the-tour">Rundgang</a> · <a href="#security-and-safety">Sicherheit</a> · <a href="#cli-and-sdks">CLI &amp; SDKs</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Selbst bauen</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.2 herunterladen"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Dokumentation lesen"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Warum es existiert

Nicht vertrauenswürdige PDFs, Office-Dokumente, Schriftarten und eingebettete Bilder gehören zu den risikoreichsten Parser-Angriffsflächen moderner Software. Dennoch kombinieren die meisten Dokumenten-Pipelines noch immer jahrzehntealte C- und C++-Bibliotheken für das Rendering mit separaten Laufzeitumgebungen für Office-Konvertierung und OCR. Zudem stützen sie sich oft auf fragile visuelle Überlagerungen zur Schwärzung sowie Thread-Kontextsperren, die Mehrkern-Server und WebAssembly ausbremsen.

**RuPDF** geht einen konsequent neuen Weg. Jeder Parser, Bild-Codec, jede ICC-Farbpipeline, jeder OpenType-Shaper, Software-Rasterizer, jede Office-/E-Book-Layout-Engine, jeder Barcode-Codec, jede OCR-Laufzeit und jeder kryptografische Signierer lebt in einem einzigen `#![forbid(unsafe_code)]`-Pure-Rust-Workspace. Die Engine kommt ohne C/C++-Abhängigkeiten aus und stellt unveränderliche `Send + Sync`-Dokument-Snapshots bereit. Eine einzige Engine treibt eine Multicall-CLI mit 43 Unterbefehlen, einen nativen GPU-Desktop-Viewer, einen Browser-WebViewer, einen Sandbox-MCP-Server, modulare Rust-Crates (`rupdf` und `ruoffice`) sowie sechs native Sprachbindungen an.

> **Beta-Status (`v0.1.0-beta.2`):** Der Renderer, die Wiederherstellung beschädigter Dateien, die Schwärzungs-Engine und die Signaturprüfung von RuPDF wurden am 28.–29. Dezember 2026 unabhängig gegen MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf und pyHanko geprüft. Öffentliche APIs und PDF/A-Konformitätsprüfungen reifen weiter, und Pakete auf crates.io, PyPI (`pyrupdf`), npm und NuGet sind noch nicht veröffentlicht. Für rechtsverbindliche PDF/A-Archivzertifizierungen sollte neben RuPDF weiterhin externes [`veraPDF`](https://verapdf.org/) ausgeführt werden.

---

<a id="overview"></a>

## 🚀 Überblick

RuPDF vereint Dokumente mit festem Layout, fließende E-Books, moderne und ältere Office-Formate, Vektorgrafiken und Rasterbilder in einer einzigen threadsicheren Pure-Rust-Pipeline. Alles läuft vollständig offline ohne C/C++-Build-Toolchains und ohne stille Netzwerkaufrufe.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Sichere Geschwindigkeit auf C/C++-Niveau</h3><p><b>0.21%</b> isolierte visuelle Ausreißerquote über 572 PDFs, gleichauf mit PDFium &amp; hayro, mit <b>0 Abstürzen</b> bei 5.000 beschädigten Dateien. Gleichauf mit MuPDF &amp; PDFium bei 1.200 Buchseiten (<code>27.7 s</code>, reine Arbeitszeit) und <b>~2.5&times; schneller</b> als die MuPDF-CLI auf 8 Threads.</p></td>
<td width="33%" valign="top"><h3>🔐 Sicherheit &amp; echte Schwärzung</h3><p>Workspace-weites <code>#![forbid(unsafe_code)]</code> und Null-C/C++-Engine-Richtlinie, Interpretationszeit-Grenzen über <code>Limits</code>/<code>--timeout</code>, <b>36/39</b> Standard-Schwärzungen bereinigt (plus <code>/AF</code>-Bereinigung &amp; Nachprüfung nach dem Speichern in <code>beta.2</code>) und <b>16/16</b> Signaturmanipulationen erkannt.</p></td>
<td width="33%" valign="top"><h3>🖥️ Eine Engine, überall einsetzbar</h3><p><b>29+</b> Eingabe- zu <b>35+</b> Ausgabeformaten (PDF, Office, EPS, E-Books, OCR, 21 Barcodes), modulare <code>rupdf</code>- &amp; schlanke <code>ruoffice</code>-Crates, CLI mit 43 Unterbefehlen, GPU-Desktop-Viewer, Browser-WebViewer, MCP-Server und 6 native SDKs.</p></td>
</tr>
</table>

### ✨ Was RuPDF umfasst

| Bereich | Highlights |
| :--- | :--- |
| 🖼️ **Rendering &amp; Anzeige** | Software-Rasterizer mit exakter Flächenabdeckung, ICC-v2/v4-Farbmanagement, CMYK- &amp; Sonderfarben-Überdruck, gestreiftes Streaming bei 600+ DPI (`rupdf raster`), nativer `wgpu` + `winit` + `AccessKit` GPU-Desktop-Viewer (`rupdf-viewer`) sowie einsatzbereiter Browser-WebViewer (`apps/webviewer/`). |
| 🔄 **Universelle Konvertierung** | **29+ Eingabeformate** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, ältere DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, Comics, 15+ Bild-Codecs) in **35+ Ausgabeformate** mit Ein-Flag-Voreinstellungen (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Bearbeitung, Signatur &amp; Schwärzung** | Unveränderliche Snapshot-Bearbeitung `Edit`/`History`, AcroForms &amp; XFDF/FDF/`multifill`, entfernbare Stempel &amp; Bates-Nummerierung, PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) &amp; Ed25519-Signaturen, Factur-X-/ZUGFeRD-E-Rechnungen sowie echte Content-Stream-Schwärzung mit `--scrub-attachments`. |
| 🔍 **Text, Tabellen &amp; RAG** | Extraktion in Lesereihenfolge &amp; Content-Stream-Reihenfolge (`--order stream`), bewertete 5-Strategien-Tabellenerkennung, überschriftenkontextualisiertes RAG-Chunking (`rupdf chunks` sowie `tsv`, `hocr`, `alto`, `exact-html`), Trigramm- &amp; OCR-Fuzzy-Suche sowie MathML-/Diagramm-/Schlüssel-Wert-Analyse via `rupdf intel`. |
| 🏷️ **OCR &amp; 21 Barcodes** | Selektive Offline-Neuronale-OCR in reinem Rust (`ocrs`/`rten` &amp; Safetensors) zur Erzeugung durchsuchbarer `ocr.pdf`-Ebenen sowie Pure-Rust-Kodierung/-Dekodierung aller 21 ISO/IEC- &amp; SMPTE-1D/2D-Barcode-Symbologien mit automatischem Deskew- und Despeckle-Fallback. |
| 🧩 **Modulare Crates &amp; SDKs** | 7 additive Cargo-Features in `rupdf` + schlankes `ruoffice`-Office-Crate, Multicall-CLI mit 43 Unterbefehlen, Sandbox-MCP-Server mit 11 Werkzeugen (`rupdf-mcp`) sowie C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework und `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Unabhängige Benchmarks

Ein unabhängiges Audit hat die Release-Binärdateien am 29. Dezember 2026 gemessen (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, unkomprimierte Ausgabe bei 150 DPI, Median aus 3 Läufen, 2 Läufe bei langen Büchern). Unten werden sowohl die **reine Arbeitszeit** (ohne Prozessstart) als auch **ein Start pro Datei** aufgeführt. Diese Dateien waren am 28. Dezember ungesehen, und die Befunde flossen in `v0.1.0-beta.2` ein, sodass künftige Releases auf einem separaten frischen Korpus bewertet werden. Siehe [Benchmarks &amp; Verification](../benchmarks/index.md) für Konfidenzintervalle, Hinweise und CI-Gates.

| Benchmark | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Andere Engines |
|---|---|---|---|---|
| **Visuelle Genauigkeit** (572 GovDocs1- + SafeDocs-PDFs, 1.031 Seiten, isolierte Ausreißerquote, niedriger ist besser) | **`0.21%`** (2/952 Seiten, **98.9%** Übereinstimmung mit MuPDF) | `0.41%` (4/965 Seiten) | `0.21%` (2/967 Seiten) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 Seiten) |
| **Lange Bücher** (12 &times; 100 Seiten = 1.200 Seiten, reine Arbeitszeit) | `27.7 s` (gleichauf) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Gemischte Dateien, reine Arbeitszeit** (40 Dateien &le;8 S., ohne Startzeit) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Gemischte Dateien, 1 Start/Datei** (40 Dateien &le;8 S., inkl. Startzeit) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Startzeit** (leere Seite / Scan nicht eingebetteter Schriften) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Multithreading** (8 Threads, 300 Seiten, Median aus 3 Läufen, nur CLI) | **`3.7 s`** (**~2.5&times; schneller** als MuPDF-CLI) | `9.0 s` | Single-Threaded | 1 Thread `9.6 s` vs. MuPDF-CLI `13.0 s` (MuPDF-Bibliotheksaufrufer können Seiten direkt parallelisieren) |
| **Beschädigte PDFs** (5.000 zufällig korrumpierte Dateien) | **`0` Abstürze / `0` Hänger** (`4,330` geöffnet, `670` abgelehnt) | `0` Abstürze (`2,919` geöffnet) | `0` Abstürze (`2,892` geöffnet, `1` &gt;15 s) | Poppler `1` Absturz (`2` &gt;15 s), hayro `986` Abstürze. 37 % von 260 nur von RuPDF geöffneten Dateien renderten leer mit Warnungen |
| **DoS-Spitzen-RAM beim Rendern** (16 bösartige Dateien) | **`532 MB`** | — | `5.1 GB` | Typischer RAM bei 40 Dateien beträgt `31 MB` bei RuPDF gegenüber `24 MB` bei MuPDF/PDFium und `20 MB` bei Xpdf |
| **Gründlichkeit der Schwärzung** (39 Versteckorte, Standardmodus) | **`36 / 39`** bereinigt *(ohne `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` Standard, `25 / 39` erweitert. `beta.2` behebt `/AF`-Bereinigung &amp; prüft nach dem Speichern erneut |
| **Signaturmanipulation** (16 gefälschte/veränderte Angriffe) | **`16 / 16`** erkannt | — | — | Gleichauf mit `pyHanko 0.38.2` (`21/21` gültig + manipuliert) |

---

<a id="download"></a><a id="install"></a>

## 📥 Download &amp; Installation

Automatisierte GitHub-Actions-Builds ([`release.yml`](../../.github/workflows/release.yml)) veröffentlichen verifizierte Artefakte und `SHA256SUMS.txt` für **`v0.1.0-beta.2`** unter **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**, abgesichert durch saubere Smoke-Tests unter Debian 12, Node 22, JVM 17 und Python:

| Plattform / Ziel | Paketformate (`v0.1.0-beta.2`) | Hinweise |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` &amp; `.zip`, eigener `RuPDF-Viewer-*.msi`/`.zip`, dynamisches `rupdf-c-sdk-*.zip` &amp; statisches `rupdf-c-static-*.zip` | Multicall `rupdf.exe` + `rupdf-raster.cmd`-Shim + `rupdf-mcp.exe` mit eingebettetem `VERSIONINFO` und Release-Datum. Winget- &amp; Scoop-Vorlagen enthalten |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, dynamisches &amp; statisches C/C++-SDK `.tar.gz` | Native Builds für Apple Silicon, Intel und Universal2. Homebrew-Formel &amp; Cask-Vorlagen unter `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, statisches `musl`, `i686`, `armv7`) | CLI &amp; eigener `rupdf-viewer` als `.tar.gz`, `.deb`, `.rpm`, dynamisches &amp; statisches C/C++-SDK `.tar.gz` | Desktop-Builds zielen auf `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) neben abhängigkeitsfreien statischen `musl`-Builds. AppImage- &amp; Flatpak-Vorlagen enthalten |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM-Paket (`Package.swift`, `RuPDF.xcframework` für iOS, Simulator, macOS, `opt-level = "s"`), Swift-Wrapper und SwiftUI-Beispiel |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Bündelt alle 4 ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + Zero-Copy `AndroidDrawDevice` + Jetpack-Compose-Beispiel |
| **Sprachpakete** | Python `pyrupdf` `cp39-abi3`-Wheels + sauberes sdist, `.NET 8` Multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (entpackt gebündelte JNI-Bibliotheken automatisch) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Vorgefertigt für Linux/macOS/Windows. Jeden Download mit `SHA256SUMS.txt` prüfen |

### Rust (Cargo, Edition 2024, MSRV 1.93)

Crates werden während der Beta-Phase noch nicht auf crates.io veröffentlicht, daher bitte vorerst das gepinnte Git-Release-Tag verwenden:

```toml
[dependencies]
# Vollständige Engine (Standard-Features: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Minimaler reiner PDF-Build (additive Features, nicht Benötigtes weglassen):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Schlankes reines Office-Schwester-Crate (ohne JS-, OCR- oder Barcode-Abhängigkeiten):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Siehe die vollständige [Installationsanleitung](../getting-started/installation.md) für Cross-Kompilierungs-Flags, Android-`cargo-ndk`-Builds und Paketmanager-Vorlagen unter `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Der Rundgang

### 📄 Rendering, Bearbeitung und Standards

- **Rendering auf C/C++-Niveau in sicherem Rust.** Festkomma-DDA-Scanline-Schritte, sperrenfreies `OnceLock`-Umriss-Caching pro Schriftart, ein L1-Glyphen-Cache mit 2.048 Plätzen und direktes Ganzseiten-Streaming (`PdfDocument::interpret_into`) halten das Rendering schnell. Die Pipeline unterstützt 8-Bit/16-Bit RGB, Graustufen, CMYK, ICC-Softproofing, Überdruck, Soft-Masken sowie OpenType-SVG/COLR-Farbglyphen.
- **Unveränderliche PDF-Bearbeitung mit Snapshot-Historie.** Erstellen, Zusammenführen, Duplex-Sortieren, Teilen, Zuschneiden, Posterdruck, Linearisieren (`clean -l`), Schrift-Subsetting und Reduzieren (`bake`) erfolgen über unveränderliche Snapshots. Bearbeiten Sie AcroForm-Widgets, befüllen Sie Stapel aus CSV/JSON (`multifill`), tauschen Sie FDF/XFDF aus und bringen Sie entfernbare getaggte Stempel, Wasserzeichen, Kopf-/Fußzeilen und Bates-Nummern an.
- **Standards, E-Rechnungen und kryptografische Signaturen.** Validieren und konvertieren Sie in Richtung PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) und PDF/X (`1a`/`3`/`4`), und betten Sie Factur-X-, ZUGFeRD- oder XRechnung-XML-Rechnungen sowie `/Collection`-Portfolios ein. Erstellen oder prüfen Sie SHA-256-PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC-3161-TSA, OCSP/CRL-LTV, DocMDP und ISO/TS-32004-`/MAC`-Signaturen.

### 🔄 Universelle Konvertierung, Office und EPS

- **29+ Eingabeformate in 35+ Ausgabeformate.** Öffnen Sie Dokumente mit festem Layout, Fließtext-Formate, Archive, Bilder und Office-Dateien hinter einer einheitlichen `Document`-API. Exportieren Sie nach PDF, EPS, SVG, PNG, JPEG, JP2, mehrseitigem TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX oder EPUB, oder wählen Sie zielorientierte Voreinstellungen mit `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Begrenztes Pure-Rust-EPS-Lesen und -Schreiben.** `DocumentFormat::Eps` dekodiert ASCII-`%!PS-Adobe-`-EPSF und binäre DOS-EPS-Header mit einer begrenzten PostScript-Grafik-Teilmenge (`copy` plus schritt- und tiefenbegrenzter Kontrollfluss, unter Nennung nicht unterstützter Operatoren). `OutputFormat::Eps` gibt sauberes `%!PS-Adobe-3.0 EPSF-3.0` mit exakter `%%BoundingBox` und `%%HiResBoundingBox` aus.
- **Schlankes `ruoffice`-Crate, HTML-`Story` und Mustache-Vorlagen.** Nutzen Sie `ruoffice`, wenn Sie ausschließlich DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX oder Legacy-Office ohne JS-, OCR- oder Barcode-Abhängigkeiten benötigen. Erzeugen Sie paginierte PDFs aus HTML5/CSS/Taffy über `Story`, oder befüllen Sie Mustache-HTML- und Word-`.docx`-Vorlagen über `rupdf template`.

### 🔍 Textextraktion, OCR und Barcodes

- **Strukturierter Text mit wählbarer Reihenfolge.** Extrahieren Sie semantischen Text, Stile und präzise Zeichen-Quads mit `ReadingOrder::Automatic`, `Layout`, `Tags` oder reiner Content-Stream-Reihenfolge (`--order <auto|stream|layout|visual|tags>`). Version `0.1.0-beta.2` ergänzt die Erhaltung von Leerzeichen-Punkt-Glyphen, Buchstabenabstands-Tracking, Grundlinien-Zeilenverknüpfung und seitenweise Klartext-Sortierung.
- **Tabellen, RAG-Chunks und Dokumentenintelligenz.** Nutzen Sie bewertete 5-Strategien-Tabellenextraktion (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) sowie überschriftenkontextualisiertes RAG-Chunking (`rupdf chunks` sowie `tsv`, `hocr`, `alto`, `exact-html`). Ergänzt wird dies durch persistente Trigramm- oder OCR-tolerante Fuzzy-Suche (`rupdf grep`) sowie Layout-, Diagramm-zu-Tabelle-, Schlüssel-Wert- und MathML-Extraktion (`rupdf intel`).
- **Offline-OCR in reinem Rust und 21 Barcode-Symbologien.** Wandeln Sie gescannte Seiten oder reine Bildbereiche mit lokalen `.rten`- (`ocrs`/`rten`) oder Safetensors-Gewichten ganz ohne automatische Downloads in durchsuchbare `ocr.pdf`-Dateien um. Kodieren oder dekodieren Sie alle 21 ISO/IEC- und SMPTE-1D/2D-Barcode-Symbologien mit automatischem Deskew- und Despeckle-Fallback für geneigte oder verrauschte Scans.

### 🖥️ Desktop-Viewer, WebViewer und MCP

- **Nativer GPU-Desktop-Viewer (`rupdf-viewer`).** Dieser plattformübergreifende Multi-Tab-Viewer auf Basis von `wgpu`, `winit` und `AccessKit` bietet einen begrenzten LRU-Kachel-Cache, einen fotoerhaltenden Dunkelmodus, Zweiton-Tönung und Nachtlicht. Hinzu kommen SyncTeX-Vorwärts-/Rückwärtssuche, progressives HTTPS-Range-Laden, interaktive Druckoptionen (`PrintOptions`), Annotationen, AcroForms und anpassbare JSON-Tastenkürzel.
- **Framework-freier Browser-WebViewer (`apps/webviewer/`).** Sofort einsatzfähiger Browser-Viewer im Hell-/Dunkelmodus auf Basis von `@rupdf/wasm` und Web-Worker-`RenderPool` mit Drag-and-Drop, Miniaturansichten, Zoom, Suchhervorhebung, Textkopie, PNG-Export sowie Metadaten-/Gliederungsansichten.
- **Sandbox-MCP-Server (`rupdf-mcp`) und Multicall-CLI (`rupdf`).** Stellen Sie 11 Dokumentenwerkzeuge über JSON-RPC 2.0 stdio innerhalb strikt kanonisierter `AllowedRoot`-Sandboxen bereit. Automatisieren Sie Workflows mit dem 43-Unterbefehle-Multicall-Binary `rupdf`, inklusive `rupdf raster` und Sandbox-JS-Scripting via `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Sicherheit und Schutzmechanismen

Nicht vertrauenswürdige Dokumente werden auf jeder Ebene des Workspaces als feindliche Eingabe behandelt.

- **Sicherheit zur Kompilierzeit und Null-C/C++-Engine-Richtlinie.** Alle 20 Workspace-Crates erzwingen `#![forbid(unsafe_code)]` und `#![forbid(unsafe_op_in_unsafe_fn)]`, während `cargo deny` die Crates `cc`, `cmake` und `bindgen` in Core-Engine-, CLI-, MCP- und WebAssembly-Zielen verbietet.
- **Harte Ressourcengrenzen, Timeouts und strikte Warnungen.** `Limits` und `CancelToken` begrenzen dekodierte Streams, Bilddimensionen und Dekompressionsverhältnisse vor der Speicherzuweisung, Form-XObject-Expansionen zur Interpretationszeit, Display-Events, Zeichenanzahlen, Rekursionstiefe und JS-Ausführung. Die CLI ergänzt ein globales `--timeout <secs>`-Watchdog-Limit und `--strict-warnings`, damit leere oder beschädigte Seiten, leere `.xlsx`-Ausgaben, abgelaufene Signaturzertifikate und nicht unterstützte Decoder (wie AVIF) niemals stillschweigend durchrutschen.
- **Echte Schwärzung und sichere Verschlüsselungsstandards.** `rupdf redact` schreibt Content-Streams um, bereinigt Rasterpixel und normalisiert gerade oder typografische Anführungszeichen sowie Gedankenstriche. Der Befehl warnt bei `uninspected_attachments` (inklusive Dokument- und Seiten-`/AF`-Dateien) und entfernt Anhangsverknüpfungen sowie zugrunde liegende `/EF`-Streams mit `--scrub-attachments`. Ein verpflichtender Nachprüfungs-Scan nach dem Speichern löscht die Ausgabe und beendet mit Code `3`, falls ein geschwärzter Begriff überlebt. Wird `-U` oder `-O` bei `rupdf clean` ohne `-E` angegeben, wird sicher auf `aes-256` zurückgegriffen (`aes-256-gcm` ist als experimentelle ISO/TS-32003-Erweiterung mit begrenzter Drittanbieter-Unterstützung dokumentiert).
- **Kontinuierliches Fuzzing, Dauerbelastungstests und Schwachstellenmeldung.** Dreizehn libFuzzer-Ziele unter `fuzz/fuzz_targets/`, ein CI-Fuzz-Smoke-Gate mit 2.500 Iterationen, ein Soak-Gate mit 1.000 Dokumenten sowie `0` Abstürze über 5.000 zufällig beschädigte PDFs schützen die Parser-Sicherheit. Lesen Sie das vollständige [Sicherheits- und Schutzmodell](../reference/security-and-safety.md) oder melden Sie Schwachstellen vertraulich über [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>Die 20 Workspace-Crates im Überblick</b></summary>

<br>

Zwanzig `#![forbid(unsafe_code)]`-Pure-Rust-Crates (Edition 2024, MSRV 1.93) bilden einen sauberen, prüfbaren Workspace:

| Crate | Zuständigkeit |
|---|---|
| `crates/rupdf` | Einheitliche `Send + Sync`-Multiformat-Fassade (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, Writer, Vergleich, Validierung, Reflow) mit 7 additiven Cargo-Features |
| `crates/ruoffice` | Schlanke Pure-Rust-Office-Fassade (`OfficeDocument`, `OfficePage`, Vorlagen, optionales `pdf-export`) ohne JS-, OCR- oder Barcode-Abhängigkeiten |
| `crates/core` | Geometrie (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), Archive (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Stream-Filter (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, Prädiktoren), 15+ Bilddecoder, Pure-Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC-v2/v4-Profilverwaltung, Device/Calibrated/Lab/Indexed/Separation/DeviceN-Farbräume, Softproofing, Überdruck |
| `crates/font` | OpenType/TrueType/CFF/Type-1-Parsing, HarfRust-Shaping, Adobe-CJK-CMaps, Schrift-Subsetting, Farbglyphen (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Budgetierte Sandbox-JavaScript-Laufzeit (`boa_engine`) mit Schritt-, Speicher- und Rekursionslimits |
| `crates/display` | Formatunabhängiges `Device`-Protokoll, `DisplayList`-Aufzeichnung/-Wiedergabe, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Unabhängiger PDF-1.0–2.0-Parser, XRef-Reparatur, unveränderliches `Edit`/`History`, Interpreter, AcroForms, Schwärzung, PAdES-Signatur, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` &amp; `Book`-Paginierung, E-Books (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office-Suiten, feste Formate (XPS/SVG/EPS/DjVu/OFD/CBZ/Bild), Vorlagen, XFA |
| `crates/render` | Software-Rasterizer mit exakter Flächenabdeckung, `Pixmap`, gestreiftes Streaming, dichtes Glyphen-/Umriss-Caching, Kachelaufteilung |
| `crates/stext` | Strukturierte Textextraktion (`TextPage`), Lesereihenfolge-Rekonstruktion, bewertete 5-Strategien-Tabellen, exakte/Regex/Fuzzy-Suche, Trigramm-`SearchIndex`, MathML |
| `crates/output` | 34 Nicht-PDF-Writer (Raster, mehrseitiges TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Pure-Rust-Encoder &amp; -Decoder für alle 21 1D/2D-Symbologien mit Radon-Deskew- &amp; Median-Despeckle-Fallbacks |
| `crates/ocr` | Selektive Pure-Rust-OCR (`ocrs`/`rten` + Safetensors), Deskew/Binarisierung, `ocr.*`-Ausgaben sowie Layout-/Diagramm-/KV-Dokumentenintelligenz |
| `crates/cli` | Multicall-CLI `rupdf` mit 43 Unterbefehlen (inkl. `rupdf raster` und JS-Host `rupdf run`) sowie eigenständiges `rupdf-raster`-Binary |
| `crates/viewer` | Plattformübergreifender GPU-Desktop-Viewer (`wgpu` + `winit` + `AccessKit`) mit Tabs, Dunkelmodus, SyncTeX, HTTPS-Streaming und Druckdialog |
| `crates/mcp` | Model Context Protocol (MCP) JSON-RPC-2.0-stdio-Server mit 11 `AllowedRoot`-Sandbox-Werkzeugen |
| `crates/parity` | Differenzielles Parity-Testsystem, 1.017-PDF-Wild-Corpus-Runner, `verapdf-accuracy`, `qpdf --check-linearization`, Fuzz-Smoke, Soak und CI-Benchmarks |
| `crates/xtask` | Workspace-Verifikation, Abruf externer Testkorpora und Automatisierungsaufgaben |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI und SDKs

### CLI (`rupdf` &amp; `rupdf raster`)

```bash
# Metadaten prüfen und Seiten 1-3 mit 150 DPI rendern
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Mit Ein-Flag-Voreinstellungen (archive | print | web | rag | editable) oder nach/aus EPS konvertieren
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Serversichere Textextraktion in Stream-Reihenfolge mit kooperativem Timeout & strikten Warnungen
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Dauerhafte PII-Schwärzung + Bereinigung eingebetteter Anhänge (Exit-Code 3 bei 0 Treffern oder ungeprüften Dateien)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Gestreifte 600-DPI-Druckerrasterung über Multicall `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` &amp; `ruoffice`)

```rust
use rupdf::{Document, RenderConfig, TextOptions};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let doc = Document::open("report.pdf")?;
    let page = doc.page(0)?;
    let pix = page.render(&RenderConfig::for_dpi(150.0))?;
    let text = page.text(&TextOptions::semantic())?;
    println!("{}x{} px, {} lines", pix.width(), pix.height(), text.lines().len());
    Ok(())
}
```

```rust
use ruoffice::{OfficeDocument, OfficeOpenOptions, OfficeOptions, TrackedChanges};

let mut office = OfficeOptions::default();
office.tracked_changes = TrackedChanges::ShowMarkup;
let open_opts = OfficeOpenOptions::new().with_office(office);
let doc = OfficeDocument::open_with("proposal.docx", &open_opts)?;
std::fs::write("proposal.pdf", doc.to_pdf()?)?;
```

### Python (`pyrupdf`)

Das offizielle Python-Paket von RuPDF heißt **`pyrupdf`** (nicht `rupdf`, da dieser Name auf PyPI zu einem anderen Projekt gehört). Installieren Sie ein Release-Wheel von GitHub Releases (oder `pip install pyrupdf`, sobald die PyPI-Veröffentlichung aktiv ist):

```python
import pyrupdf

with pyrupdf.open("report.pdf") as doc:
    page = doc[0]
    page.render(dpi=150.0).save("page-1.png")
    print(page.get_text("markdown"))
```

### TypeScript / WebAssembly

```ts
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(pdfBytes, "report.pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
const pngBytes = pix.asPNG();
```

<details>
<summary><b>Kurzübersicht aller 6 Sprachbindungen &amp; des WebViewers</b></summary>

<br>

| Ökosystem | Pfad &amp; Paket | Schnellstart / Installation | Leitfaden |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, GIL-freigebendes `abi3-py39`) | `pip install pyrupdf-*.whl` oder `cd bindings/python && maturin develop --release` | [Python-Referenz](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM- &amp; TS-Referenz](../reference/wasm-typescript.md) |
| **Browser-WebViewer** | `apps/webviewer/` (Framework-freier Starter-Viewer) | `cd apps/webviewer && npm install && npm start` | [WASM- &amp; TS-Referenz](../reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + SwiftUI-Beispiel) | Entpacktes `rupdf-*-apple-xcframework` als Swift-Package-Abhängigkeit einbinden | [Java, Android &amp; iOS](../reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | `rupdf-*-android.aar` in `app/libs/` ablegen oder `cd bindings/java && ./gradlew test` | [Java, Android &amp; iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [C-, C++- &amp; C#-Referenz](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, Header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C-, C++- &amp; C#-Referenz](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Häufig gestellte Fragen (FAQ)

<details>
<summary><b>Linkt RuPDF irgendwelche C- oder C++-Bibliotheken?</b></summary>
<br>
In der Core-Engine, der CLI, dem MCP-Server und den WebAssembly-Builds werden keinerlei C- oder C++-Bibliotheken kompiliert oder gelinkt. Bei jedem Push führt die CI <code>cargo deny</code> mit einer <code>deny.toml</code>-Richtlinie aus, die <code>cmake</code>, <code>bindgen</code> und <code>cc</code> über Desktop- und <code>wasm32-unknown-unknown</code>-Ziele hinweg verbietet, mit einer einzigen eng begrenzten Ausnahme für die Linux-Wayland-Fensterverwaltung in <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Kann ich Abhängigkeiten über Cargo-Features oder <code>ruoffice</code> reduzieren?</b></summary>
<br>
Ja. Das Haupt-Crate <code>rupdf</code> bietet sieben additive Feature-Flags (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), die standardmäßig alle aktiviert sind und in der CI unter <code>--no-default-features</code> geprüft werden. Binden Sie direkt das schlanke <code>ruoffice</code>-Crate ein (mit optionalem <code>pdf-export</code>), wenn Sie ausschließlich Office-Dokumente und Vorlagen ohne JS, OCR oder Barcodes benötigen. Es unterstützt DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX sowie ältere DOC/XLS/PPT-Formate.
</details>

<details>
<summary><b>Wie schneidet RuPDF im Vergleich zu MuPDF, PDFium und Poppler ab?</b></summary>
<br>
Auf 572 GovDocs1- und SafeDocs-Web-PDFs (1.031 Seiten) erzielte RuPDF eine isolierte visuelle Ausreißerquote von <code>0.21%</code> und <code>98.9%</code> Übereinstimmung mit MuPDF. Damit liegt es gleichauf mit PDFium und hayro und bleibt vor MuPDF 1.28.7 (<code>0.41%</code>) und Poppler (<code>1.54%</code>). Bei 12 &times; 100-seitigen Büchern (reine Arbeitszeit) zog RuPDF mit MuPDF und PDFium gleich (<code>27.7 s</code> gegenüber <code>27.8 s</code> und <code>28.1 s</code>). Bei 40 gemischten Dateien lagen MuPDF und PDFium in der reinen Arbeitszeit leicht vorn (<code>11.0 s</code> und <code>10.7 s</code> gegenüber RuPDF <code>11.7 s</code>), während RuPDF pro Datei vor PDFium lag (<code>12.0 s</code> gegenüber <code>13.4 s</code>). Auf 8 Threads lief RuPDF ~2.5&times; schneller als die MuPDF-CLI (<code>3.7 s</code> gegenüber <code>9.0 s</code>, nur CLI) und hatte <code>0</code> Abstürze bei 5.000 beschädigten PDFs. Alle Daten und Hinweise stehen unter <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Reicht der PDF/A-Validator von RuPDF für eine rechtsverbindliche Archivzertifizierung aus?</b></summary>
<br>
Alleinstehend derzeit noch nicht. RuPDF prüft strukturelle Syntax sowie PDF/A- (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) und PDF/UA-Regeln, einschließlich XMP-Eigenschaftswerttypen und RDF-Containerarten. Die CI verfolgt die Genauigkeit fortlaufend gegen den gesamten öffentlichen <code>veraPDF</code>-Korpus. Bei fehlerfreiem Befund meldet er <i>"no issues detected by RuPDF's built-in checks"</i>. Für rechtsverbindliche Archivkonformität führen Sie zusätzlich externes <a href="https://verapdf.org/"><code>veraPDF</code></a> neben RuPDF aus.
</details>

<details>
<summary><b>Wie schützt RuPDF Server vor bösartigen PDFs und unvollständigen Schwärzungen?</b></summary>
<br>
Alle 20 Workspace-Crates verbieten <code>unsafe</code>-Code und erzwingen <code>Limits</code> sowie kooperative <code>CancelToken</code>-Budgets. Diese deckeln Pixelzahlen und Kompressionsverhältnisse vor der Speicherallokation, Form-XObjects zur Interpretationszeit, Display-Events und Zeichen pro Seite, ergänzt durch die CLI-Flags <code>--timeout &lt;secs&gt;</code> und <code>--strict-warnings</code>. Bei 16 bösartigen DoS-Dateien lag der Spitzen-RAM von RuPDF beim Zeichnen bei <code>532 MB</code> gegenüber <code>5.1 GB</code> bei PDFium. Im Datenschutzbereich bereinigte <code>rupdf redact</code> <code>36/39</code> Versteckorte im Standardmodus, entfernt <code>/AF</code>- und <code>/EF</code>-Anhänge mit <code>--scrub-attachments</code> und führt einen verpflichtenden Nachprüfungs-Scan nach dem Speichern aus. Überlebt ein geschwärzter Begriff, gibt es null Treffer oder verbleiben ungeprüfte Anhänge, endet der Befehl mit Code <code>3</code>.
</details>

<details>
<summary><b>Für welche Plattformen und Sprachbindungen gibt es vorgefertigte Binärpakete?</b></summary>
<br>
Jedes GitHub Release enthält vorgefertigte CLI-, MCP- und Viewer-Archive sowie Installer für Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) und Linux (<code>glibc 2.35+</code> für <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> sowie statisches <code>musl</code>). Releases bündeln zudem dynamische und statische C/C++-SDKs, Python-<code>pyrupdf</code>-<code>cp39-abi3</code>-Wheels, ein 4-ABI-Android-AAR und ein Apple-iOS/macOS-<code>RuPDF.xcframework</code>-Swift-Package. Ein Multi-RID-.NET-8-NuGet-Paket, ein Java-JAR mit automatischem Entpacken gebündelter JNI-Bibliotheken sowie ein <code>@rupdf/wasm</code>-Web/Bundler/Node-Archiv vervollständigen die Matrix.
</details>

<details>
<summary><b>Unter welcher Lizenz steht RuPDF?</b></summary>
<br>
RuPDF steht unter der <b>GNU Affero General Public License v3.0 oder neuer (<code>AGPL-3.0-or-later</code>)</b>, passend zu den gebündelten URW-Base-35-Schriften (die der regulären PostScript/PDF-Einbettungsausnahme unterliegen). Alle Rust-Drittanbieterabhängigkeiten werden gegen eine explizite SPDX-Allowlist in <code>deny.toml</code> geprüft und in <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a> dokumentiert.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Selbst bauen

Erfordert Rust `1.93+` (`stable`-Channel in [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024). Für die Rust-Bibliotheken, die CLI, den MCP-Server oder WebAssembly-Builds wird kein C- oder C++-Compiler benötigt. Unter Linux-Desktop installieren Sie zum Kompilieren von `rupdf-viewer` die System-Fenster-Header (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Multicall-CLI, GPU-Desktop-Viewer oder Sandbox-MCP-Server installieren
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Vollständige Workspace-Prüfung: Formatierung, Clippy (-D warnings), Tests, Lizenz-/Policy-Prüfung und Doku
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Projektstruktur</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo-Konfiguration & Aliase
├── .github/
│   └── workflows/              # CI-, GitHub-Pages-Doku-, Wild-Corpus- (1.017 PDFs), Fuzz- und Release-Pipelines
├── apps/
│   └── webviewer/              # Framework-freier interaktiver Browser-WebViewer (@rupdf/wasm + RenderPool)
├── assets/                     # Folded-Forge-R-Markenzeichen-SVG & Identitätsblatt
├── bindings/
│   ├── cpp/                    # C11-ABI (`rupdf_c`) + Header-only C++20-RAII-Wrapper (`rupdf.hpp`)
│   ├── csharp/                 # NativeAOT-fähige .NET-8-C#-Bindung (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM-Paket (`Package.swift`), Swift-Wrapper und SwiftUI-Beispiel
│   ├── java/                   # JVM-17+-JNI-Bindung, 4-ABI-Android-AAR und Jetpack-Compose-Beispiel
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3-Wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly- + TypeScript-SDK (`@rupdf/wasm`) & Web Worker `RenderPool`
├── crates/                     # 20 `#![forbid(unsafe_code)]` Pure-Rust-Workspace-Crates
│   ├── barcode/                # 21 Pure-Rust-1D/2D-Barcode-Codecs + Deskew/Despeckle
│   ├── cli/                    # 43-Unterbefehle-Multicall-CLI `rupdf` + `rupdf-raster`
│   ├── codec/                  # Stream-Filter, 15+ Bild-Codecs, Pure-Rust-Kryptografie
│   ├── color/                  # ICC-v2/v4-Farbmanagement, CMYK-/Sonderfarben-Separationen, Überdruck
│   ├── core/                   # Geometrie, Limits, Abbruchsteuerung, Archive, 29+ Formaterkennung
│   ├── display/                # Formatunabhängiges `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust-Shaping, Adobe-CMaps, Subsetting
│   ├── js/                     # Budgetierte Sandbox-JavaScript-Engine (`boa_engine`)
│   ├── mcp/                    # Sandbox-Model-Context-Protocol-JSON-RPC-2.0-Server (11 Werkzeuge)
│   ├── ocr/                    # Pure-Rust `ocrs`/`rten` & Safetensors OCR + Layout-/Diagramm-/KV-Analyse
│   ├── output/                 # 34 Nicht-PDF-Writer (Raster, TIFF, Druck, EPS, SVG, Office, RAG)
│   ├── parity/                 # Differenzielles Parity-Testsystem, Wild-Corpus-, veraPDF- & Linearisierungs-Gates
│   ├── pdf/                    # Unabhängige PDF-1.0-2.0-Engine, Editor, Schwärzung, Signatur, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, E-Books, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Software-Rasterizer mit exakter Abdeckung, `Pixmap`, Bänder & Kacheln
│   ├── ruoffice/               # Schlanke Pure-Rust-Office-Fassade (`OfficeDocument`, Vorlagen, PDF-Export)
│   ├── rupdf/                  # Einheitliche `Send + Sync`-Hauptfassade mit 7 modularen Cargo-Features
│   ├── stext/                  # Strukturierter Text, Lesereihenfolge, 5-Strategien-Tabellen, Trigramm-/Fuzzy-Suche
│   ├── viewer/                 # Plattformübergreifender `wgpu` + `winit` + `AccessKit` Desktop-Viewer
│   └── xtask/                  # Workspace-Verifikation und Automatisierung externer Korpora
├── docs/
│   ├── images/                 # Adaptive dunkle/helle Folded-Forge-SVG-Startseitenbanner
│   └── ...                     # 25-seitiges GitHub-Pages- / Material-for-MkDocs-Portal & lokalisierte READMEs
├── fuzz/                       # 13 isolierte libFuzzer-Harnesses
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Gepinntes SHA-256-Manifest & Testdateien des externen Parity-Korpus
├── tools/                      # Hilfsskripte für differenzielle Orakel
├── .readthedocs.yaml           # Optionale Read-the-Docs-v2-Spiegelkonfiguration
├── Cargo.toml                  # 20-Crate-Workspace-Manifest & forbid(unsafe_code)-Lints
├── CONTRIBUTING.md             # Regeln für unabhängige Implementierung & PR-Checkliste
├── LICENSE                     # GNU Affero General Public License v3.0 oder neuer
├── SECURITY.md                 # Richtlinie zur Schwachstellenmeldung & unterstützte Versionen
├── THIRD_PARTY_NOTICES.md      # Vollständige Angaben zu Abhängigkeiten, Schriften, CMaps und Glyphenlisten
├── deny.toml                   # Null-C/C++-Build-Richtlinie & SPDX-Lizenz-Allowlist
├── mkdocs.yml                  # Material-for-MkDocs-Konfiguration (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Gepinnte stabile Rust-Toolchain + rustfmt/clippy-Komponenten
```

</details>

---

<a id="credits"></a>

## 📜 Danksagungen &amp; Lizenz

RuPDF ist eine unabhängige Implementierung. Mitwirkende studieren offene Spezifikationen und etablierte Engines, ohne Code zu kopieren. Die vollständigen Beitragsregeln finden sich in [`CONTRIBUTING.md`](../../CONTRIBUTING.md), die Schwachstellenmeldung steht in [`SECURITY.md`](../../SECURITY.md), und alle Angaben zu Drittanbieter-Crates, Schriftarten, CMaps und Glyphenlisten stehen in [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Das vollständige Benutzer- und API-Dokumentationsportal ist unter **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** gehostet (Quellen in [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** und **[fontique](https://github.com/linebender/parley)** für Pure-Rust-OpenType-Shaping, Umrissdekodierung und Systemschrift-Erkennung.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** und **[comrak](https://github.com/kivikakk/comrak)** für HTML5-, CSS-Flexbox/Grid- und CommonMark-Layout.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** für neuronale Offline-OCR in reinem Rust sowie **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** für natives GPU-Rendering und Betriebssystem-Barrierefreiheit via Screenreader.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` mit Font Exception) und **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Lizenziert unter der **GNU Affero General Public License v3.0 oder neuer (`AGPL-3.0-or-later`)**. Siehe [`LICENSE`](../../LICENSE) für den vollständigen Lizenztext.
