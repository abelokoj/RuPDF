<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Lingua:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Veloce. Sicuro. Rust puro.

**RuPDF legge, renderizza, modifica, firma e oscura file PDF.** Converte anche suite Office, e-book, grafica vettoriale e immagini in oltre 35 formati. Tutto gira offline in un unico motore Rust puro senza dipendenze C o C++, con CLI, visualizzatore desktop, WebViewer, server MCP e sei binding di linguaggi.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="Rilascio v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Stato CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Oltre 29 formati in ingresso e oltre 35 in uscita"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edizione 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentazione"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licenza AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Avvio rapido</a> · <a href="#features">Funzioni</a> · <a href="#independent-benchmarks">Benchmark</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Sicurezza</a> · <a href="#build-it-yourself">Compila</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="Scarica v0.1.0-beta.4"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Leggi la documentazione"></a>

</div>

---

> **Stato beta (`v0.1.0-beta.4`):** Pronto per valutazione, rendering, conversione, estrazione di testo e pipeline verificabili. Per una certificazione archivistica PDF/A legalmente vincolante, esegui [`veraPDF`](https://verapdf.org/) esterno insieme a RuPDF. Consulta [Limiti noti](../reference/known-limits.md), [Risoluzione dei problemi](../guides/troubleshooting.md) e [`CHANGELOG.md`](../../CHANGELOG.md). La documentazione è online su **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (mirror su [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Quale file devo scaricare?

Ottieni i binari verificati **`v0.1.0-beta.4`** e `SHA256SUMS.txt` su **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** (registri come crates.io, PyPI, npm, NuGet e Maven Central non sono ancora attivi in beta):

| Il tuo obiettivo | Scarica questo file (`v0.1.0-beta.4`) | Passo successivo |
|---|---|---|
| **Visualizzatore desktop Windows** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | Avvia l'installer (disponibile anche per `x86` e `arm64`) |
| **Riga di comando Windows** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | Avvia l'installer, apri un terminale ed esegui `rupdf --version` |
| **Visualizzatore desktop macOS** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | Apri il `.dmg` e trascina `RuPDF Viewer` in Applicazioni |
| **Riga di comando macOS** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | Estrai l'archivio e aggiungi `rupdf` al tuo `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | Esegui `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` (anche `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | Esegui `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` (anche `aarch64`) |
| **Linux datati / Alpine / container** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | Estrai ed esegui direttamente (zero librerie dinamiche) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b4-cp39-abi3-*.whl` per il tuo SO | Esegui `pip install --find-links . pyrupdf --pre` (**non** installare `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | Esegui `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | Aggiungi al classpath (estrae e memorizza in cache le librerie JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | Inserisci in `app/libs/` (include tutte e 4 le ABI) |
| **Apple iOS e macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | Estrai e aggiungi come dipendenza locale Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | Estrai ed esegui `npm install` sull'archivio incluso |

L'aggiornamento di un pacchetto Debian `.deb` da `v0.1.0-beta.2` richiede una sola volta `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb`. I metadati del pacchetto usano `0.1.0~beta.4` così la versione finale `0.1.0` si aggiorna senza problemi. Consulta la [Guida all'installazione](../getting-started/installation.md) completa per gli SDK C/C++, le feature Cargo e i modelli per i gestori di pacchetti.

<a id="quickstart"></a>

## ⚡ Avvio rapido in 3 comandi

```bash
# Renderizza le pagine in PNG a 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Estrai testo semplice o Markdown in ordine di lettura
rupdf draw -F txt -o report.txt report.pdf

# Rimuovi PII e tutti gli allegati incorporati in modo permanente (verifica l'output prima di uscire con 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Cosa include RuPDF

<p align="center"><a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Anteprima del visualizzatore desktop GPU RuPDF che mostra un PDF scientifico con un grafico a dispersione vettoriale incorporato" width="880"></a></p>

| Area | Punti chiave |
|---|---|
| 🖼️ **Rendering e visualizzazione** | Rasterizzatore software in Rust puro, gestione colore ICC v2/v4, sovrastampa CMYK, streaming a bande a 600+ DPI (`rupdf raster`), visualizzatore desktop GPU (`rupdf-viewer`) e WebViewer senza framework (`apps/webviewer/`). |
| 🔄 **29+ ingressi in 35+ uscite** | Apre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legacy, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, fumetti e 15+ codec immagine. Esporta in PDF, EPS, SVG, immagini, flussi di stampa, Markdown, Office o EPUB con `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Modifica, moduli e firma** | Modifica immutabile a snapshot, AcroForm, `multifill` CSV/JSON, XFDF/FDF, timbri rimovibili e numerazione Bates, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, fatture Factur-X/ZUGFeRD e firme SHA-256 PAdES / Ed25519. |
| 🔍 **Testo, tabelle, OCR e RAG** | Estrazione in ordine di lettura per pagina (`--order <auto\|stream\|layout\|visual\|tags>`), rilevamento tabelle a 5 strategie, chunk RAG con intestazioni (`rupdf chunks`), ricerca per trigrammi e fuzzy, OCR offline (`ocrs`/`rten`) e 21 simbologie di codici a barre. |
| 🔐 **Oscuramento reale e sicurezza** | Pulizia di flussi di contenuto, pixel, destinazioni di link, moduli in flusso, livelli OCG, etichette di pagina, metadati JPEG e tutti gli allegati. Verifica obbligatoria dopo il salvataggio su stringhe, nomi PDF non standard e flussi. `#![forbid(unsafe_code)]` nell'intero workspace, `--timeout` e `--strict-warnings`. |
| 🧩 **Crate modulari, MCP e SDK** | Crate unificato `rupdf` (7 feature Cargo additive), crate leggero `ruoffice`, CLI da 43 sottocomandi, server MCP isolato con 11 strumenti (`rupdf-mcp`) e binding C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmark indipendenti (`v0.1.0-beta.3`, 30 dicembre 2026)

Un audit indipendente ha misurato i binari pubblicati **`v0.1.0-beta.3`** il 30 dicembre 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI non compresso, singolo thread salvo diversa indicazione). Consulta [Benchmark e verifica](../benchmarks/index.md) per intervalli di confidenza, tabelle complete e miglioramenti prestazionali della `v0.1.0-beta.4`, e [Limiti noti](../reference/known-limits.md) per le avvertenze.

| Benchmark | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | Note e aggiornamenti `v0.1.0-beta.4` |
|---|---|---|---|---|
| **Precisione visiva** (1,509 file, 2,252 controlli) | **`0 / 2,252` (`0.00%`)** | `24 / 2,303` | `3 / 2,294` | `0 / 355` su 226 file GovDocs1 inediti (1° a pari merito con Xpdf, zero regressioni rispetto a `beta.2`) |
| **Libri lunghi** (12 noti / 10 nuovi, 1 avvio/file) | **`19.1 s`** / **`14.5 s`** | `21.8 s` / `22.4 s` | `22.8 s` / `19.6 s` | Totale più basso (hayro `32.8 s` / `26.1 s`). Totali solo lavoro `18.9 s` / `14.2 s` |
| **File misti** (40 noti / 40 nuovi, 1 avvio/file) | **`9.8 s`** / **`9.4 s`** | `10.1 s` / `10.2 s` | `11.4 s` / `10.2 s` | Nel solo lavoro, PDFium `8.9 s` / `7.7 s`, RuPDF `9.3 s` / `8.5 s` e MuPDF `9.9 s` / `10.0 s`. `beta.4` abilita scansioni 1-bit compatte (`U-08`) e percorsi rapidi `1:1` e vettoriali |
| **Multi-thread** (300 pagine, 8 thread, CLI) | **`2.63 s`** | `8.89 s` | Single-thread | 1 thread `7.15 s` vs `10.2 s` MuPDF. `beta.4` aggiunge work-stealing dinamico e parallelismo a bande su singola pagina |
| **Velocità testo** (40 file noti / 40 nuovi) | `2.39 s` / `2.86 s` | `2.19 s` / **`1.80 s`** | `4.06 s` / `3.73 s` | `beta.3` interrogava i font di sistema nei comandi di testo (`U-07`). `beta.4` attiva `skip_system_fonts`, `skip_images_and_clips` e gli alias Base 35 |
| **Richiamo testo web** (254 file, parole / ordine) | **`97.98%`** / `93.58%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | `--order stream` ha raggiunto `95.86%` (`beta.4` affina l'ordine di colonne e righe e la ricongiunzione dei trattini, `U-10`) |
| **PDF danneggiati** (4,400 file corrotti nuovi) | **`0` crash / `0` blocchi** (`3,835` aperti) | `0` crash (`1` &gt;15 s) | `0` crash (`2` &gt;15 s) | hayro `805` crash, Poppler `10` &gt;15 s. Il `39%` dei file aperti solo da RuPDF è uscito vuoto con avvisi |
| **Colori di stampa** (500 campioni CMYK, CIE76) | `2.8` media | **`0.2`** media | `0.7` media | Migliorato da `5.8` in `beta.2` (Poppler `5.0`). `beta.4` passa a una LUT CMYK 4D per carta patinata con obiettivo `< 1.0` |
| **PDF/A e PDF/UA** (corpus completo `veraPDF`) | `1,026/1,333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` falsi allarmi PDF/A, **`10/10`** convertiti e firmati hanno superato `veraPDF`. `beta.4` aggiunge 7 controlli al convertitore e le principali regole mancate (`U-03`, `U-09`) |
| **Firme, oscuramento e grafici** | **`18/18`** firme, `35/39` vecchi segreti | — | — | `beta.4` rimuove tutti gli allegati con `--scrub-attachments` (`U-04`), verifica tutti i nomi PDF non standard (`U-06`) e corregge i grafici LaTeX/Typst annidati (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Esempi rapidi di codice

### Rust (`rupdf` e `ruoffice`, Edizione 2024, MSRV 1.93)

I crate non sono ancora pubblicati su crates.io durante la beta, quindi dipendi dal tag Git fissato:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Build minimale solo PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Crate leggero solo Office (senza JS, OCR né codici a barre):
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

Il nome ufficiale del pacchetto è **`pyrupdf`** (non `rupdf`, che appartiene a un altro progetto su PyPI). Installa un wheel scaricato con `pip install --find-links . pyrupdf --pre`:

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

### Tutti i binding e le guide di migrazione

| Ecosistema | Avvio rapido | Documentazione |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Riferimento Python](../reference/python.md) · [Da PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS e WebViewer** | `cd apps/webviewer && npm install && npm start` | [Riferimento WASM e TS](../reference/wasm-typescript.md) |
| **C11 e C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Riferimento C, C++ e C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Riferimento C, C++ e C#](../reference/c-cpp-csharp.md) |
| **Java, Android e iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android e iOS](../reference/java-android.md) |
| **Migrazione da altri strumenti** | Tabelle affiancate di CLI e API | [Da MuPDF](../migration/from-mupdf.md) · [Da PDFium, Poppler e qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Sicurezza e affidabilità

- **Motore 100% Rust sicuro.** Tutti i 20 crate del workspace impongono `#![forbid(unsafe_code)]`, e `cargo deny` vieta `cc`, `cmake` e `bindgen` nei target di motore centrale, CLI, MCP e WebAssembly.
- **Risorse limitate e avvisi rigorosi.** `Limits` rigidi, soglie per Form XObject piatti e annidati (`1,000,000`) con una guardia contro la ricorsione amplificata a `4,096`, `--timeout <secs>`, `--max-form-expansions` e `--strict-warnings` proteggono i server da file ostili.
- **Oscuramento verificato e segnalazione privata.** `rupdf redact` ripulisce flussi di contenuto, pixel, destinazioni di link, moduli in flusso, nomi OCG, etichette di pagina, metadati JPEG e tutti gli allegati con `--scrub-attachments`. Poi riapre e verifica stringhe, nomi PDF non standard e flussi prima di uscire con `0`. Segnala vulnerabilità privatamente tramite [`SECURITY.md`](../../SECURITY.md) e leggi il [Modello di sicurezza](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Compila da sorgente

Richiede Rust `1.93+` (canale `stable` in [`rust-toolchain.toml`](../../rust-toolchain.toml), Edizione 2024) senza compilatori C o C++ per le librerie centrali, CLI, MCP o WebAssembly. Su desktop Linux per compilare `rupdf-viewer`, installa gli header grafici di sistema (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # CLI multicall rupdf + rupdf-raster
cargo install --path crates/viewer  # Visualizzatore desktop GPU
cargo install --path crates/mcp     # Server MCP in sandbox
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Documentazione, crediti e licenza

- **Documentazione:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (mirror su Read the Docs in **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, sorgente in [`docs/index.md`](../index.md)).
- **Governance del progetto:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) e [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Principali dipendenze open source:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts e skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs e rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) e [AccessKit](https://github.com/AccessKit/accesskit). Include i font URW Base 35 (`AGPL-3.0-or-later` con eccezione font) e Adobe CMap Resources & Glyph List (BSD a 3 clausole).

Distribuito con licenza **GNU Affero General Public License v3.0 o successiva (`AGPL-3.0-or-later`)**. Consulta [`LICENSE`](../../LICENSE) per il testo integrale.
