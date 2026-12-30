<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Lingua:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Veloce. Sicuro. Rust puro.

**RuPDF legge, renderizza, modifica, firma e oscura file PDF.** Converte anche suite Office, e-book, grafica vettoriale e immagini in oltre 35 formati. Tutto gira offline in un unico motore Rust puro senza dipendenze C o C++, con CLI, visualizzatore desktop, WebViewer, server MCP e sei binding di linguaggi.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Rilascio v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Stato CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Oltre 29 formati in ingresso e oltre 35 in uscita"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edizione 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentazione"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licenza AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Avvio rapido</a> · <a href="#features">Funzioni</a> · <a href="#independent-benchmarks">Benchmark</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Sicurezza</a> · <a href="#build-it-yourself">Compila</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="Scarica v0.1.0-beta.3"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Leggi la documentazione"></a>

</div>

---

> **Stato beta (`v0.1.0-beta.3`):** Pronto per valutazione, rendering, conversione, estrazione di testo e pipeline verificabili. Per una certificazione archivistica PDF/A legalmente vincolante, esegui [`veraPDF`](https://verapdf.org/) esterno insieme a RuPDF. Consulta [Limiti noti](../reference/known-limits.md), [Risoluzione dei problemi](../guides/troubleshooting.md) e [`CHANGELOG.md`](../../CHANGELOG.md). La documentazione è online su **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (mirror su [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Quale file devo scaricare?

Ottieni i binari verificati **`v0.1.0-beta.3`** e `SHA256SUMS.txt` su **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** (registri come crates.io, PyPI, npm, NuGet e Maven Central non sono ancora attivi in beta):

| Il tuo obiettivo | Scarica questo file (`v0.1.0-beta.3`) | Passo successivo |
|---|---|---|
| **Visualizzatore desktop Windows** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | Avvia l'installer (disponibile anche per `x86` e `arm64`) |
| **Riga di comando Windows** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | Avvia l'installer, apri un terminale ed esegui `rupdf --version` |
| **Visualizzatore desktop macOS** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | Apri il `.dmg` e trascina `RuPDF Viewer` in Applicazioni |
| **Riga di comando macOS** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | Estrai l'archivio e aggiungi `rupdf` al tuo `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | Esegui `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | Esegui `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` |
| **Linux datati / Alpine / container** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | Estrai ed esegui direttamente (zero librerie dinamiche) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b3-cp39-abi3-*.whl` per il tuo SO | Esegui `pip install --find-links . pyrupdf --pre` (**non** installare `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | Esegui `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | Aggiungi al classpath (estrae e memorizza in cache le librerie JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | Inserisci in `app/libs/` (include tutte e 4 le ABI) |
| **Apple iOS e macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | Estrai e aggiungi come dipendenza locale Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | Estrai ed esegui `npm install` sull'archivio incluso |

Consulta la [Guida all'installazione](../getting-started/installation.md) completa per gli SDK C/C++, le feature Cargo e i modelli per i gestori di pacchetti.

<a id="quickstart"></a>

## ⚡ Avvio rapido in 3 comandi

```bash
# Renderizza le pagine in PNG a 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Estrai testo semplice o Markdown in ordine di lettura
rupdf draw -F txt -o report.txt report.pdf

# Rimuovi PII e allegati in modo permanente (verifica l'output prima di uscire con 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Cosa include RuPDF

| Area | Punti chiave |
|---|---|
| 🖼️ **Rendering e visualizzazione** | Rasterizzatore software in Rust puro, gestione colore ICC v2/v4, sovrastampa CMYK, streaming a bande a 600+ DPI (`rupdf raster`), visualizzatore desktop GPU (`rupdf-viewer`) e WebViewer senza framework (`apps/webviewer/`). |
| 🔄 **29+ ingressi in 35+ uscite** | Apre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legacy, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, fumetti e 15+ codec immagine. Esporta in PDF, EPS, SVG, immagini, flussi di stampa, Markdown, Office o EPUB con `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Modifica, moduli e firma** | Modifica immutabile a snapshot, AcroForm, `multifill` CSV/JSON, XFDF/FDF, timbri rimovibili e numerazione Bates, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, fatture Factur-X/ZUGFeRD e firme SHA-256 PAdES / Ed25519. |
| 🔍 **Testo, tabelle, OCR e RAG** | Estrazione in ordine di lettura per pagina (`--order <auto\|stream\|layout\|visual\|tags>`), rilevamento tabelle a 5 strategie, chunk RAG con intestazioni (`rupdf chunks`), ricerca per trigrammi e fuzzy, OCR offline (`ocrs`/`rten`) e 21 simbologie di codici a barre. |
| 🔐 **Oscuramento reale e sicurezza** | Pulizia di flussi di contenuto, pixel, destinazioni di link, moduli in flusso, livelli OCG, etichette di pagina e metadati JPEG con verifica obbligatoria dopo il salvataggio. `#![forbid(unsafe_code)]` nell'intero workspace, `--timeout` e `--strict-warnings`. |
| 🧩 **Crate modulari, MCP e SDK** | Crate unificato `rupdf` (7 feature Cargo additive), crate leggero `ruoffice`, CLI da 43 sottocomandi, server MCP isolato con 11 strumenti (`rupdf-mcp`) e binding C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmark indipendenti (`v0.1.0-beta.2`, 30 dicembre 2026)

Un audit indipendente ha misurato i binari pubblicati **`v0.1.0-beta.2`** il 30 dicembre 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI non compresso, singolo thread salvo diversa indicazione). Consulta [Benchmark e verifica](../benchmarks/index.md) per gli intervalli di confidenza, le tabelle di precisione e i controlli CI, e [Limiti noti](../reference/known-limits.md) per le avvertenze complete.

| Benchmark | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | Note e aggiornamenti `v0.1.0-beta.3` |
|---|---|---|---|---|
| **12 libri lunghi** (1,200 pagine, solo lavoro) | **`19.8 s`** | `23.4 s` | `23.2 s` | Totale più rapido (`beta.1` `22.4 s`, hayro `34.4 s`). Quasi parità per libro con MuPDF (rapporto `0.98`) |
| **40 file misti, solo lavoro** (&le;8 p., processo attivo) | `9.65 s` | `10.17 s` | **`9.08 s`** | `12%` più veloce della `beta.1` (`10.94 s`). Parità statistica tra i primi tre |
| **40 file misti, 1 avvio/file** (script CLI) | **`9.90 s`** | `10.36 s` | `11.49 s` | Rapporto per file di `0.77` vs PDFium e `1.05` vs MuPDF |
| **Multi-thread** (300 pagine, 8 thread, solo CLI) | **`2.69 s`** | `8.51 s` | Single-thread | 1 thread `7.29 s` vs `10.2 s` MuPDF. Chi usa la libreria C di MuPDF può parallelizzare le pagine direttamente |
| **Avvio** (pagina vuota / font PDF standard) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3` elimina i rallentamenti a freddo da scansione disco per altri font di sistema mancanti (`T-06`) |
| **Richiamo testo web** (254 file, parole / con ordine) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | Miglior richiamo parole su 10 strumenti (questo corpus ha guidato `beta.2`). `beta.3` migliora l'ordine (`T-11`) |
| **PDF danneggiati** (5,200 file corrotti nuovi) | **`0` crash / `0` blocchi** (`4,521` aperti) | `0` crash (`2` &gt;15 s) | `0` crash (`4` &gt;15 s) | Poppler `3` crash, hayro `1,001` crash. Il `36%` dei file aperti solo da RuPDF è uscito vuoto con avvisi |
| **Precisione visiva** (711 file nuovi / 572 noti) | `1.59%` / `0.42%` *(regressione CMYK)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | Tutti i 15 scostamenti nuovi di `beta.2` venivano dalle tinte CMYK chiare (`beta.1` ne aveva `0`). Risolto in `beta.3` (`T-02`) |
| **PDF/A e PDF/UA** (corpus completo `veraPDF`) | `965/1,333` PDF/A (`72%`), `79/240` PDF/UA | — | — | `8%` falsi allarmi PDF/A. `beta.3` aggiunge autoverifica del convertitore, font `/AP` e regole chiave (`T-04`, `T-05`) |
| **Firme e oscuramento** | **`21/21`** firme, `34/39` vecchi segreti | — | — | Alla pari con `pyHanko 0.38.2`. `beta.3` chiude 3 nuove fughe silenziose (`T-03`) e porta il limite piatto a 1M (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Esempi rapidi di codice

### Rust (`rupdf` e `ruoffice`, Edizione 2024, MSRV 1.93)

I crate non sono ancora pubblicati su crates.io durante la beta, quindi dipendi dal tag Git fissato:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# Build minimale solo PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# Crate leggero solo Office (senza JS, OCR né codici a barre):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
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
| **Java, Android e iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java, Android e iOS](../reference/java-android.md) |
| **Migrazione da altri strumenti** | Tabelle affiancate di CLI e API | [Da MuPDF](../migration/from-mupdf.md) · [Da PDFium, Poppler e qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Sicurezza e affidabilità

- **Motore 100% Rust sicuro.** Tutti i 20 crate del workspace impongono `#![forbid(unsafe_code)]`, e `cargo deny` vieta `cc`, `cmake` e `bindgen` nei target di motore centrale, CLI, MCP e WebAssembly.
- **Risorse limitate e avvisi rigorosi.** `Limits` rigidi, soglie per Form XObject piatti (`1,000,000`) e annidati (`4,096`), `--timeout <secs>`, `--max-form-expansions` e `--strict-warnings` proteggono i server da file ostili.
- **Oscuramento verificato e segnalazione privata.** `rupdf redact` ripulisce flussi, pixel, destinazioni di link, moduli in flusso, nomi OCG, etichette di pagina, commenti JPEG e `--scrub-attachments` opzionale. Poi riapre e scansiona il file prima di uscire con `0`. Segnala vulnerabilità privatamente tramite [`SECURITY.md`](../../SECURITY.md) e leggi il [Modello di sicurezza](../reference/security-and-safety.md).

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
