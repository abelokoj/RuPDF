<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Lingua:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Veloce. Sicuro. Rust puro.

Un motore documentale indipendente e 100% sicuro in memoria (`#![forbid(unsafe_code)]`), scritto da zero in Rust puro con zero dipendenze da motori C/C++. Copre PDF, Office, e-book, EPS, SVG, OCR, codici a barre, oscuramento permanente, firma digitale e RAG tramite i crate modulari `rupdf` e `ruoffice`. Il workspace include una CLI da 43 sottocomandi, un visualizzatore desktop GPU, un WebViewer per browser, un server MCP in sandbox e sei binding nativi di linguaggi.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Stato CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Oltre 29 formati in ingresso e oltre 35 in uscita"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edizione 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licenza AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Perché esiste</a> · <a href="#overview">Panoramica</a> · <a href="#independent-benchmarks">Benchmark</a> · <a href="#download">Download</a> · <a href="#the-tour">Tour</a> · <a href="#security-and-safety">Sicurezza</a> · <a href="#cli-and-sdks">CLI e SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Compila</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="Scarica v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Leggi la documentazione"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Perché esiste

PDF, suite Office, font e immagini incorporate provenienti da fonti non attendibili rappresentano una delle superfici di parsing più esposte a rischi nel software moderno. Eppure la maggior parte delle pipeline documentali combina ancora librerie C e C++ vecchie di decenni per il rendering con runtime separati per la conversione Office e l'OCR. Si affida inoltre a sovrapposizioni visive fragili per l'oscuramento e a lock di contesto per thread che ostacolano server multi-core e WebAssembly.

**RuPDF** sceglie un approccio da zero. Ogni parser, codec d'immagine, pipeline colore ICC, shaper OpenType, rasterizzatore software, motore di impaginazione Office ed e-book, codec per codici a barre, runtime OCR e firmatario crittografico risiede in un unico workspace in Rust puro con `#![forbid(unsafe_code)]`. Il motore ha zero dipendenze C/C++ ed espone snapshot di documento immutabili `Send + Sync`. Un solo motore alimenta una CLI multicall con 43 sottocomandi, un visualizzatore desktop GPU nativo, un WebViewer per browser, un server MCP isolato in sandbox, crate Rust modulari (`rupdf` e `ruoffice`) e sei binding nativi di linguaggi.

> **Stato beta (`v0.1.0-beta.1`):** Il renderer, il recupero di file danneggiati, il motore di oscuramento e il verificatore di firme di RuPDF sono stati testati in modo indipendente rispetto a MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf e pyHanko. Le API pubbliche e i controlli di conformità PDF/A stanno ancora maturando. Per una certificazione archivistica PDF/A legalmente vincolante, esegui lo strumento esterno [`veraPDF`](https://verapdf.org/) insieme a RuPDF.

---

<a id="overview"></a>

## 🚀 Panoramica

RuPDF unifica documenti a layout fisso, e-book adattabili, suite Office moderne e legacy, grafica vettoriale e immagini raster dietro un'unica pipeline thread-safe in Rust puro. Tutto funziona offline, senza toolchain di compilazione C/C++ e senza chiamate di rete silenziose.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Velocità di classe C/C++ in sicurezza</h3><p><b>0.21%</b> di tasso di anomalie visive isolate su 572 PDF mai visti prima, alla pari con PDFium e hayro, con <b>0 crash</b> su 3,000 file danneggiati. Si classifica <b>#1</b> su 1,200 pagine di libri (<code>21.2 s</code>, avvio escluso) ed è <b>2.55&times; più veloce</b> di MuPDF CLI su 8 thread.</p></td>
<td width="33%" valign="top"><h3>🔐 Sicurezza e vero oscuramento</h3><p>Policy globale <code>#![forbid(unsafe_code)]</code> e zero motori C/C++, limiti rigidi <code>Limits</code>/<code>--timeout</code>, <b>36/39</b> nascondigli di oscuramento ripuliti (con <code>--scrub-attachments</code>) e <b>16/16</b> attacchi di manomissione delle firme rilevati.</p></td>
<td width="33%" valign="top"><h3>🖥️ Un solo motore, ovunque</h3><p><b>Oltre 29</b> formati in ingresso verso <b>oltre 35</b> in uscita (PDF, Office, EPS, e-book, OCR, 21 codici a barre), crate modulari <code>rupdf</code> e leggero <code>ruoffice</code>, CLI a 43 sottocomandi, visualizzatore desktop GPU, WebViewer, server MCP e 6 SDK nativi.</p></td>
</tr>
</table>

### ✨ Cosa include RuPDF

| Area | Punti di forza |
| :--- | :--- |
| 🖼️ **Rendering e visualizzazione** | Rasterizzatore software a copertura esatta, gestione del colore ICC v2/v4, sovrastampa CMYK e tinte piatte, streaming a bande a 600+ DPI (`rupdf raster`), visualizzatore desktop GPU nativo con `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) e WebViewer iniziale per browser (`apps/webviewer/`). |
| 🔄 **Conversione universale** | **Oltre 29 formati in ingresso** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legacy, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, fumetti e oltre 15 codec d'immagine) verso **oltre 35 uscite** tramite preset a singolo flag (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Modifica, firma e oscuramento** | Snapshot immutabili `Edit`/`History`, AcroForm e XFDF/FDF/`multifill`, timbri rimovibili e numerazione Bates, firme PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) ed Ed25519, fatture elettroniche Factur-X/ZUGFeRD e vero oscuramento sul flusso di contenuto con `--scrub-attachments`. |
| 🔍 **Testo, tabelle e RAG** | Estrazione in ordine di lettura e ordine del flusso di contenuto (`--order stream`), rilevamento tabelle a punteggio con 5 strategie, chunking RAG contestualizzato sui titoli (`rupdf chunks` più `tsv`, `hocr`, `alto`, `exact-html`), ricerca a trigrammi e fuzzy sensibile all'OCR, e `rupdf intel` per MathML, grafici e coppie chiave-valore. |
| 🏷️ **OCR e 21 codici a barre** | OCR neurale selettivo offline in Rust puro (`ocrs`/`rten` e Safetensors) che genera livelli `ocr.pdf` ricercabili, più codifica e decodifica in Rust puro di tutte le 21 simbologie di codici a barre 1D/2D ISO/IEC e SMPTE con fallback automatici per inclinazione e rumore. |
| 🧩 **Crate modulari e SDK** | 7 feature Cargo additive su `rupdf` + crate snello `ruoffice` dedicato a Office, CLI multicall da 43 sottocomandi, server MCP isolato con 11 strumenti (`rupdf-mcp`), oltre a C11, C++20, .NET 8, Python (`abi3-py39`), Java, Android AAR a 4 ABI, Apple iOS/macOS XCFramework e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmark indipendenti

Tutti i benchmark sono stati eseguiti su **PDF reali mai visti prima**, mai utilizzati durante lo sviluppo di RuPDF (28 dicembre 2026, AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, output non compresso a 150 DPI). **Il tempo di avvio per processo è stato rimosso** per confrontare equamente il throughput a regime delle librerie. Consulta [Benchmark e verifica](../benchmarks/index.md) per la metodologia completa, gli intervalli di confidenza, le avvertenze e le suite di regressione CI.

| Benchmark | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | Altri motori |
|---|---|---|---|---|
| **Precisione visiva** (572 PDF inediti GovDocs1 + SafeDocs, 1,031 pagine, tasso di anomalie isolate, più basso è meglio) | **`0.21%`** (2 pagine, **98.9%** di accordo con MuPDF) | `0.42%` (4 pagine) | `0.21%` (2 pagine) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (15 pagine) |
| **Libri lunghi** (12 &times; 100 pagine = 1,200 pagine, avvio escluso) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **File misti** (40 file &le;8 p., avvio escluso) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`. 3&ndash;7&times; più veloce di Ghostscript/pdf.js/PDFBox |
| **Multi-thread** (8 thread, 300 pagine, avvio incluso) | **`3.1 s`** (**2.55&times; più veloce** di MuPDF CLI) | `7.9 s` | Single-thread | RuPDF 1 thread `9.3 s` vs MuPDF 1 thread `11.8 s` |
| **PDF danneggiati** (3,000 file corrotti casualmente) | **`0` crash / `0` blocchi** (`2,585` aperti, `415` rifiutati) | `0` crash (`1,748` aperti) | `0` crash (`1,746` aperti) | Poppler `1` crash, hayro `612` crash |
| **Picco RAM di rendering su DoS ostili** (16 file avversari) | **`532 MB`** | — | `5.1 GB` | RAM tipica su 40 file: RuPDF `32 MB` vs PDFBox `247 MB`, pdf.js `514 MB` |
| **Completezza dell'oscuramento** (39 nascondigli) | **`36 / 39`** ripuliti | — | — | PyMuPDF `19 / 39` predefinito, `25 / 39` pulizia extra |
| **Manomissione delle firme** (16 attacchi contraffatti/modificati) | **`16 / 16`** rilevati | — | — | Alla pari con `pyHanko 0.38.2` (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 Download e installazione

Le build automatizzate di GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) pubblicano 74 artefatti verificati (73 pacchetti + `SHA256SUMS.txt`) per **`v0.1.0-beta.1`** su **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**:

| Piattaforma / Target | Formati di pacchetto (`v0.1.0-beta.1`) | Note |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` e `.zip`, `RuPDF-Viewer-*.msi`/`.zip` dedicato, SDK C condiviso `rupdf-c-sdk-*.zip` e statico `rupdf-c-static-*.zip` | `rupdf.exe` multicall + shim `rupdf-raster.cmd` + `rupdf-mcp.exe`. Template Winget (`packaging/winget/`) e Scoop (`packaging/scoop/`) inclusi |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, SDK C/C++ condiviso e statico `.tar.gz` | Build native Apple Silicon, Intel e Universal2. Template formula e cask Homebrew in `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, `musl` statico, `i686`, `armv7`) | CLI e `rupdf-viewer` dedicato `.tar.gz`, `.deb`, `.rpm`, SDK C/C++ condiviso e statico `.tar.gz` | I binari `musl` statici non richiedono librerie di runtime. Template AppImage e Flatpak in `packaging/linux/` |
| **SDK Apple iOS e macOS** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | Pacchetto SwiftPM (`Package.swift`, `RuPDF.xcframework` per iOS, Simulator e macOS, `opt-level = "s"`), wrapper Swift ed esempio SwiftUI |
| **SDK Android** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | Include tutte e 4 le ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + `AndroidDrawDevice` zero-copy + esempio Jetpack Compose |
| **Pacchetti di linguaggio** | Wheel Python `cp39-abi3` + sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` + `-sources.jar` pulito + bundle JNI, `rupdf-wasm-*.tar.gz` | Precompilati per Linux/macOS/Windows. Verifica ogni download con `SHA256SUMS.txt` |

### Rust (Cargo, Edizione 2024, MSRV 1.93)

```toml
[dependencies]
# Motore completo (feature predefinite: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# Build minima solo PDF (feature additive, ometti ciò che non ti serve):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# Crate gemello snello solo per Office (senza dipendenze JS, OCR o codici a barre):
# ruoffice = "0.1"
```

Consulta la [Guida all'installazione](../getting-started/installation.md) completa per i flag di cross-compilazione, le build Android `cargo-ndk` e i template dei gestori di pacchetti in `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Il tour

### 📄 Rendering, modifica e standard

- **Rendering di classe C/C++ in Rust sicuro.** L'avanzamento DDA a virgola fissa per scanline, la cache dei contorni per font priva di lock con `OnceLock`, una cache L1 da 2,048 glifi e lo streaming diretto di intere pagine (`PdfDocument::interpret_into`) mantengono veloce il rendering. La pipeline supporta RGB, Gray e CMYK a 8/16 bit, soft-proofing ICC, sovrastampa, maschere morbide e glifi a colori OpenType SVG/COLR.
- **Modifica PDF immutabile con cronologia degli snapshot.** Crea, unisci, fascicola fronte-retro, dividi, ritaglia, suddividi in poster, linearizza (`clean -l`), genera subset di font e appiattisci (`bake`) tramite snapshot immutabili. Modifica widget AcroForm, compila in blocco da CSV/JSON (`multifill`), scambia FDF/XFDF e applica timbri con tag rimovibili, filigrane, intestazioni/piè di pagina e numerazione Bates.
- **Standard, fatture elettroniche e firma crittografica.** Valida e converti verso PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) e PDF/X (`1a`/`3`/`4`), e incorpora fatture XML Factur-X, ZUGFeRD o XRechnung e portfolio `/Collection`. Applica o verifica firme SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP e `/MAC` ISO/TS 32004.

### 🔄 Conversione universale, Office ed EPS

- **Oltre 29 formati in ingresso verso oltre 35 in uscita.** Apri formati a layout fisso, adattabili, archivi, immagini e Office dietro un'unica API `Document`. Esporta in PDF, EPS, SVG, PNG, JPEG, JP2, TIFF multipagina, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX o EPUB, oppure scegli profili mirati con `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Lettura e scrittura EPS native.** `DocumentFormat::Eps` decodifica intestazioni ASCII `%!PS-Adobe-` EPSF e binarie DOS EPS tramite un lettore limitato in Rust puro del sottoinsieme grafico PostScript, mentre `OutputFormat::Eps` emette `%!PS-Adobe-3.0 EPSF-3.0` pulito con `%%BoundingBox` e `%%HiResBoundingBox` esatti.
- **Crate leggero `ruoffice`, `Story` HTML e template Mustache.** Dipendi da `ruoffice` quando ti servono solo DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX o Office legacy senza dipendenze JS, OCR o codici a barre. Genera PDF impaginati da HTML5/CSS/Taffy tramite `Story`, oppure compila template Mustache HTML e Word `.docx` con `rupdf template`.

### 🔍 Estrazione del testo, OCR e codici a barre

- **Testo strutturato con ordinamento selezionabile.** Estrai testo semantico, stili e quadrilateri precisi dei caratteri con `ReadingOrder::Automatic`, `Layout`, `Tags` o ordine puro del flusso di contenuto (`--order <auto|stream|layout|visual|tags>`). Puntini di riempimento e numeri di pagina restano intatti per impostazione predefinita, salvo richiesta esplicita di rimozione di intestazioni e piè di pagina.
- **Tabelle, chunk RAG e document intelligence.** Esegui l'estrazione di tabelle a punteggio con 5 strategie (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) e il chunking RAG contestualizzato sui titoli (`rupdf chunks` più `tsv`, `hocr`, `alto`, `exact-html`). Aggiungi ricerca persistente a trigrammi o fuzzy sensibile all'OCR (`rupdf grep`) ed estrazione di layout, grafici-in-tabella, coppie chiave-valore e MathML (`rupdf intel`).
- **OCR offline in Rust puro e 21 simbologie di codici a barre.** Trasforma pagine scansionate o regioni di sole immagini in file `ocr.pdf` ricercabili usando pesi neurali locali `.rten` (`ocrs`/`rten`) o Safetensors senza download automatici. Codifica o decodifica tutte le 21 simbologie di codici a barre 1D/2D ISO/IEC e SMPTE con raddrizzamento e riduzione automatica del rumore per scansioni inclinate o rumorose.

### 🖥️ Visualizzatore desktop, WebViewer e MCP

- **Visualizzatore desktop GPU nativo (`rupdf-viewer`).** Questo visualizzatore multi-scheda multipiattaforma con `wgpu`, `winit` e `AccessKit` integra una cache LRU limitata dei tile, modalità scura che preserva le foto, tinta bicolore e Luce notturna. Aggiunge ricerca diretta/inversa SyncTeX, caricamento progressivo a intervalli HTTPS, finestra interattiva delle opzioni di stampa (`PrintOptions`), annotazioni, AcroForm e mappature dei tasti JSON personalizzabili.
- **WebViewer per browser senza framework (`apps/webviewer/`).** Visualizzatore pronto all'uso in tema scuro/chiaro basato su `@rupdf/wasm` e `RenderPool` con Web Worker, dotato di drag-and-drop, miniature, zoom, evidenziazione delle ricerche, copia del testo, esportazione PNG e pannelli per metadati e indice.
- **Server MCP in sandbox (`rupdf-mcp`) e CLI multicall (`rupdf`).** Esponi 11 strumenti documentali su JSON-RPC 2.0 stdio all'interno di sandbox `AllowedRoot` rigidamente canonizzati. Automatizza i flussi di lavoro tramite il binario multicall `rupdf` da 43 sottocomandi, inclusi `rupdf raster` e l'esecuzione JS isolata `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Sicurezza e protezione

I documenti non attendibili vengono trattati come input ostili in ogni livello del workspace.

- **Sicurezza a tempo di compilazione e policy zero motori C/C++.** Tutti i 20 crate del workspace impongono `#![forbid(unsafe_code)]` e `#![forbid(unsafe_op_in_unsafe_fn)]`, mentre `cargo deny` vieta `cc`, `cmake` e `bindgen` sui target del motore principale, della CLI, di MCP e di WebAssembly.
- **Limiti rigidi delle risorse, timeout e avvisi rigorosi.** `Limits` e `CancelToken` limitano flussi decodificati, dimensioni e rapporti di decompressione delle immagini prima dell'allocazione, espansione annidata dei Form XObject, conteggio dei caratteri, profondità di ricorsione ed esecuzione JS. La CLI aggiunge il timeout globale `--timeout <secs>` con watchdog e `--strict-warnings` affinché pagine vuote o danneggiate e decoder non supportati (come AVIF) non passino mai sotto silenzio.
- **Vero oscuramento e cifratura sicura per impostazione predefinita.** `rupdf redact` riscrive i flussi di contenuto, pulisce i pixel raster e normalizza virgolette dritte o tipografiche e trattini. Segnala `uninspected_attachments`, supporta `--scrub-attachments` e restituisce codice di uscita `3` in caso di zero corrispondenze o allegati non ispezionati. Passare `-U` o `-O` a `rupdf clean` senza `-E` imposta automaticamente in sicurezza `aes-256` (`aes-256-gcm` è documentato come estensione sperimentale ISO/TS 32003 con supporto limitato nei visualizzatori di terze parti).
- **Fuzzing continuo e soak test avversari.** 13 target libFuzzer in `fuzz/fuzz_targets/`, un controllo CI fuzz-smoke da 2,500 iterazioni, un soak gate su 1,000 documenti e `0` crash su 3,000 PDF danneggiati casualmente. Leggi il [Modello di sicurezza e protezione](../reference/security-and-safety.md) completo.

<details>
<summary><b>I 20 crate del workspace, in dettaglio</b></summary>

<br>

Venti crate in Rust puro `#![forbid(unsafe_code)]` (Edizione 2024, MSRV 1.93) formano un unico workspace pulito e verificabile:

| Crate | Responsabilità |
|---|---|
| `crates/rupdf` | Facciata multiformato unificata `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, writer, confronto, validazione, reflow) con 7 feature Cargo additive |
| `crates/ruoffice` | Facciata Office snella in Rust puro (`OfficeDocument`, `OfficePage`, template, `pdf-export` opzionale) senza dipendenze JS, OCR o codici a barre |
| `crates/core` | Geometria (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), archivi (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Filtri di flusso (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, predittori), oltre 15 decoder immagine, crittografia in Rust puro AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Gestione profili ICC v2/v4, spazi colore Device/Calibrated/Lab/Indexed/Separation/DeviceN, soft-proofing, sovrastampa |
| `crates/font` | Parsing OpenType/TrueType/CFF/Type 1, shaping HarfRust, CMap CJK Adobe, subsetting dei font, glifi colore (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Runtime JavaScript misurato e isolato in sandbox (`boa_engine`) con budget di passi, memoria e ricorsione |
| `crates/display` | Protocollo `Device` indipendente dal formato, registrazione/riproduzione `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Parser indipendente PDF 1.0–2.0, riparazione XRef, `Edit`/`History` immutabile, interprete, AcroForm, oscuramento, firma PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Impaginazione `Story` e `Book` HTML5/CSS/Taffy, e-book (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), suite Office, formati fissi (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), template, XFA |
| `crates/render` | Rasterizzatore software a copertura d'area esatta, `Pixmap`, streaming a bande, cache densa di glifi/contorni, suddivisione in tile |
| `crates/stext` | Estrazione testo strutturato (`TextPage`), ricostruzione dell'ordine di lettura, tabelle a punteggio a 5 strategie, ricerca esatta/regex/fuzzy, `SearchIndex` a trigrammi, MathML |
| `crates/output` | 34 writer non PDF (raster, TIFF multipagina, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Encoder e decoder in Rust puro per tutte le 21 simbologie 1D/2D con raddrizzamento di Radon e filtro mediano contro il rumore |
| `crates/ocr` | OCR selettivo in Rust puro (`ocrs`/`rten` + Safetensors), raddrizzamento/binarizzazione, output `ocr.*` e intelligenza layout/grafici/chiave-valore |
| `crates/cli` | CLI multicall `rupdf` da 43 sottocomandi (inclusi `rupdf raster` e host JS `rupdf run`) più binario autonomo `rupdf-raster` |
| `crates/viewer` | Visualizzatore desktop GPU multipiattaforma (`wgpu` + `winit` + `AccessKit`) con schede, modalità scura, SyncTeX, streaming HTTPS e finestra di stampa |
| `crates/mcp` | Server stdio JSON-RPC 2.0 Model Context Protocol (MCP) che espone 11 strumenti isolati da `AllowedRoot` |
| `crates/parity` | Suite di parità differenziale, runner wild-corpus da 1,017 PDF, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak e benchmark CI |
| `crates/xtask` | Verifica del workspace, recupero dei corpus esterni e automazione |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI e SDK

### CLI (`rupdf` e `rupdf raster`)

```bash
# Ispeziona i metadati e renderizza le pagine 1-3 a 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Converti con preset a flag singolo (archive | print | web | rag | editable) o verso/da EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Estrazione testo sicura per server in ordine di flusso con timeout cooperativo e avvisi rigorosi
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Oscuramento permanente di PII + pulizia allegati incorporati (esce con 3 su 0 corrispondenze o allegati non ispezionati)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Rasterizzazione di stampa a bande a 600 DPI tramite il multicall `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` e `ruoffice`)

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

### Python

```python
import rupdf

with rupdf.open("report.pdf") as doc:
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
<summary><b>Riferimento rapido dei 6 binding di linguaggio e del WebViewer</b></summary>

<br>

| Ecosistema | Percorso e pacchetto | Build / Installazione rapida | Guida |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, `abi3-py39` con rilascio del GIL) | `pip install rupdf-*.whl` oppure `cd bindings/python && maturin develop --release` | [Riferimento Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, `RenderPool` su Web Worker) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Riferimento WASM e TS](../reference/wasm-typescript.md) |
| **WebViewer per browser** | `apps/webviewer/` (visualizzatore iniziale senza framework) | `cd apps/webviewer && npm install && npm start` | [Riferimento WASM e TS](../reference/wasm-typescript.md) |
| **Apple iOS e macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + esempio SwiftUI) | Aggiungi `rupdf-*-apple-xcframework` estratto come dipendenza Swift Package | [Java, Android e iOS](../reference/java-android.md) |
| **Android e JVM 17+** | `bindings/java` (`org.rupdf`, AAR `org.rupdf.android` a 4 ABI) | Inserisci `rupdf-*-android.aar` in `app/libs/` oppure `cd bindings/java && ./gradlew test` | [Java, Android e iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Riferimento C, C++ e C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, `rupdf.hpp` header-only) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Riferimento C, C++ e C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>RuPDF collega librerie C o C++?</b></summary>
<br>
Nessuna libreria C o C++ viene compilata o collegata nel motore principale, nella CLI, nel server MCP o nelle build WebAssembly. A ogni push, la CI esegue <code>cargo deny</code> con una policy <code>deny.toml</code> che vieta <code>cmake</code>, <code>bindgen</code> e <code>cc</code> sui target desktop e <code>wasm32-unknown-unknown</code>, consentendo una sola eccezione circoscritta per Wayland su Linux in <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Posso ridurre le dipendenze con le feature Cargo o con <code>ruoffice</code>?</b></summary>
<br>
Sì. Il crate principale <code>rupdf</code> espone sette feature flag additive (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), tutte attive per impostazione predefinita e verificate con <code>--no-default-features</code> in CI. Dipendi direttamente dal crate leggero <code>ruoffice</code> (con <code>pdf-export</code> opzionale) se ti servono solo documenti Office e template senza JS, OCR o codici a barre. Copre DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX e DOC/XLS/PPT legacy.
</details>

<details>
<summary><b>Come si confronta RuPDF con MuPDF, PDFium e Poppler?</b></summary>
<br>
Su 572 PDF web inediti di GovDocs1 e SafeDocs (1,031 pagine), RuPDF ha raggiunto un tasso di anomalie visive isolate dello <code>0.21%</code> e il <code>98.9%</code> di accordo con MuPDF. È alla pari con PDFium e hayro e batte MuPDF 1.28.7 (<code>0.42%</code>) e Poppler (<code>1.55%</code>). Escludendo il tempo di avvio del processo, RuPDF si è classificato #1 su 12 &times; libri da 100 pagine (<code>21.2 s</code> contro i <code>21.5 s</code> di MuPDF e i <code>23.8 s</code> di PDFium). Su 40 file misti ha chiuso in <code>12.4 s</code>, restando entro ~10% da MuPDF e PDFium. È risultato 2.55&times; più veloce di MuPDF CLI su 8 thread (<code>3.1 s</code> vs <code>7.9 s</code>) e ha registrato <code>0</code> crash su 3,000 PDF danneggiati. Consulta <a href="../benchmarks/index.md">Benchmark e verifica</a> per dati completi e precisazioni.
</details>

<details>
<summary><b>Il validatore PDF/A di RuPDF è sufficiente per una certificazione archivistica legalmente vincolante?</b></summary>
<br>
Non da solo, al momento. Il validatore di RuPDF controlla la sintassi strutturale più le principali regole ISO 19005/14289, tra cui schemi e proprietà XMP, <code>pdfaid</code>, <code>Interpolate</code>, annotazioni <code>/F</code> e <code>/AP</code>, <code>/CIDSet</code>, funzioni di trasferimento, trasparenza e ricodifica da LZW a Flate. Quando è conforme, segnala <i>"no issues detected by RuPDF's built-in checks"</i>. Per una conformità archivistica legalmente vincolante, esegui lo strumento esterno <a href="https://verapdf.org/"><code>veraPDF</code></a> insieme a RuPDF.
</details>

<details>
<summary><b>Come protegge RuPDF i server da PDF ostili e oscuramenti incompleti?</b></summary>
<br>
Tutti i 20 crate del workspace vietano il codice <code>unsafe</code> e applicano <code>Limits</code> insieme a budget cooperativi <code>CancelToken</code>. Questi limitano i pixel e i rapporti di compressione delle immagini prima dell'allocazione, i Form XObject annidati e i caratteri per pagina, accanto a <code>--timeout &lt;secs&gt;</code> e <code>--strict-warnings</code> nella CLI. Su 16 file DoS ostili, RuPDF ha raggiunto un picco di <code>532 MB</code> di memoria di disegno contro i <code>5.1 GB</code> di PDFium. Per i flussi di privacy, <code>rupdf redact</code> ha ripulito <code>36/39</code> nascondigli, supporta <code>--scrub-attachments</code> e normalizza virgolette e trattini tipografici. Restituisce anche codice di uscita <code>3</code> se non trova corrispondenze o rimangono allegati non ispezionati.
</details>

<details>
<summary><b>Quali piattaforme e binding di linguaggio dispongono di binari precompilati?</b></summary>
<br>
Ogni GitHub Release fornisce archivi e installer precompilati CLI, MCP e Viewer per Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) e Linux (<code>x86_64</code>, <code>aarch64</code>, <code>musl</code> statico, <code>i686</code>, <code>armv7</code>). I rilasci includono anche SDK C/C++ condivisi e statici, wheel Python <code>cp39-abi3</code>, un AAR Android a 4 ABI e uno Swift Package <code>RuPDF.xcframework</code> per Apple iOS/macOS. Un pacchetto NuGet .NET 8 multi-RID, un JAR Java con librerie native JNI multipiattaforma e un tarball <code>@rupdf/wasm</code> per web/bundler/Node completano la matrice.
</details>

<details>
<summary><b>Con quale licenza è distribuito RuPDF?</b></summary>
<br>
RuPDF è distribuito sotto la licenza <b>GNU Affero General Public License v3.0 o successiva (<code>AGPL-3.0-or-later</code>)</b>, in linea con i font URW Base 35 inclusi (che recano la consueta eccezione di incorporamento PostScript/PDF). Tutte le dipendenze Rust di terze parti sono verificate rispetto a una allowlist SPDX esplicita in <code>deny.toml</code> e documentate in <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Compila da sorgente

Richiede Rust `1.93+` (canale `stable` in [`rust-toolchain.toml`](../../rust-toolchain.toml), Edizione 2024). Non è necessario alcun compilatore C o C++ per le librerie Rust, la CLI, il server MCP o le build WebAssembly. Su Linux desktop, per compilare `rupdf-viewer`, installa gli header del sistema di finestre (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Installa la CLI multicall, il visualizzatore desktop GPU o il server MCP in sandbox
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Verifica completa del workspace: formattazione, clippy (-D warnings), test, licenze/policy e documentazione
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Struttura del progetto</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Configurazione e alias Cargo
├── .github/
│   └── workflows/              # Pipeline CI, wild-corpus (1,017 PDF), fuzz e release a 27 job
├── apps/
│   └── webviewer/              # WebViewer interattivo per browser senza framework (@rupdf/wasm + RenderPool)
├── assets/                     # Marchio vettoriale Folded-Forge R in SVG e scheda di identità
├── bindings/
│   ├── cpp/                    # ABI C11 (`rupdf_c`) + wrapper RAII C++20 header-only (`rupdf.hpp`)
│   ├── csharp/                 # Binding C# .NET 8 pronto per NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Pacchetto SwiftPM (`Package.swift`), wrapper Swift ed esempio SwiftUI
│   ├── java/                   # Binding JNI JVM 17+, AAR Android a 4 ABI ed esempio Jetpack Compose
│   ├── python/                 # Wheel PyO3 `abi3-py39` in Rust puro (`rupdf`)
│   └── wasm/                   # SDK WebAssembly + TypeScript (`@rupdf/wasm`) e `RenderPool` su Web Worker
├── crates/                     # 20 crate di workspace in Rust puro `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 codec per codici a barre 1D/2D in Rust puro + deskew/despeckle
│   ├── cli/                    # CLI multicall `rupdf` da 43 sottocomandi + `rupdf-raster`
│   ├── codec/                  # Filtri di flusso, oltre 15 codec d'immagine, crittografia in Rust puro
│   ├── color/                  # Gestione colore ICC v2/v4, separazioni CMYK/tinte piatte, sovrastampa
│   ├── core/                   # Geometria, limiti, cancellazione, archivi, rilevamento di oltre 29 formati
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` indipendenti dal formato
│   ├── font/                   # OpenType/CFF/Type 1, shaping HarfRust, CMap Adobe, subsetting
│   ├── js/                     # Motore JavaScript misurato e isolato (`boa_engine`)
│   ├── mcp/                    # Server isolato Model Context Protocol JSON-RPC 2.0 (11 strumenti)
│   ├── ocr/                    # OCR `ocrs`/`rten` e Safetensors in Rust puro + intelligenza layout/grafici/KV
│   ├── output/                 # 34 writer non PDF (raster, TIFF, stampa, EPS, SVG, Office, RAG)
│   ├── parity/                 # Parità differenziale, wild-corpus, controlli veraPDF e linearizzazione
│   ├── pdf/                    # Motore indipendente PDF 1.0-2.0, editor, oscuramento, firma, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, e-book, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Rasterizzatore software a copertura esatta, `Pixmap`, bande e tile
│   ├── ruoffice/               # Facciata Office snella in Rust puro (`OfficeDocument`, template, esportazione PDF)
│   ├── rupdf/                  # Facciata unificata `Send + Sync` con 7 feature Cargo modulari
│   ├── stext/                  # Testo strutturato, ordine di lettura, tabelle a 5 strategie, ricerca trigrammi/fuzzy
│   ├── viewer/                 # Visualizzatore desktop multipiattaforma (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # Verifica del workspace e automazione dei corpus esterni
├── docs/
│   ├── images/                 # Banner SVG adattivi scuro/chiaro Folded-Forge per la homepage
│   └── ...                     # Portale da 25 pagine Read the Docs / Material for MkDocs e README localizzati
├── fuzz/                       # 13 harness libFuzzer isolati
├── packaging/                  # WiX MSI Windows, Info.plist macOS, RPM/AppImage/Flatpak Linux, Homebrew, Winget, Scoop
├── parity/                     # Manifesto del corpus esterno bloccato con SHA-256 e fixture
├── tools/                      # Utility per oracolo differenziale
├── .readthedocs.yaml           # Configurazione Read the Docs v2
├── Cargo.toml                  # Manifesto del workspace da 20 crate e lint forbid(unsafe_code)
├── CONTRIBUTING.md             # Regole di implementazione indipendente e checklist PR
├── LICENSE                     # GNU Affero General Public License v3.0 o successiva
├── THIRD_PARTY_NOTICES.md      # Attribuzione completa di dipendenze, font, CMap ed elenchi di glifi
├── deny.toml                   # Policy di build zero C/C++ e allowlist licenze SPDX
├── mkdocs.yml                  # Configurazione Material for MkDocs (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # Toolchain Rust stable bloccata + componenti rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Crediti e licenza

RuPDF è un'implementazione indipendente. Chi contribuisce studia le specifiche aperte e i motori consolidati senza copiare codice. Le regole complete di contribuzione si trovano in [`CONTRIBUTING.md`](../../CONTRIBUTING.md), e le attribuzioni complete di crate di terze parti, font, CMap ed elenchi di glifi si trovano in [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Il portale completo di documentazione utente e API è ospitato su **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (sorgenti in [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts e skrifa](https://github.com/googlefonts/fontations)** e **[fontique](https://github.com/linebender/parley)** per lo shaping OpenType, la decodifica dei contorni e il rilevamento dei font di sistema in Rust puro.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** e **[comrak](https://github.com/kivikakk/comrak)** per il layout HTML5, CSS Flexbox/Grid e CommonMark.
- **[ocrs e rten](https://github.com/robertknight/ocrs)** per l'OCR neurale offline in Rust puro, e **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** per la visualizzazione GPU nativa e l'accessibilità degli screen reader di sistema.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` con Font Exception) e **Adobe CMap Resources &amp; Glyph List** (BSD a 3 clausole).

Concesso in licenza secondo la **GNU Affero General Public License v3.0 o successiva (`AGPL-3.0-or-later`)**. Consulta [`LICENSE`](../../LICENSE) per il testo integrale.
