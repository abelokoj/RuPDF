<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Język:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Szybko. Bezpiecznie. Czysty Rust.

**RuPDF odczytuje, renderuje, edytuje, podpisuje i redaguje pliki PDF.** Konwertuje również dokumenty biurowe, e-booki, grafikę wektorową i obrazy do ponad 35 formatów wyjściowych. Wszystko działa offline w jednym silniku w czystym Ruście bez zależności C i C++ jako CLI, przeglądarka desktopowa, przeglądarkowy WebViewer, serwer MCP i sześć wiązań językowych.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.5-168349?style=flat-square&logo=github&logoColor=white" alt="Wydanie v0.1.0-beta.5"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android i WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Status CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ formatów wejściowych i 35+ wyjściowych"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Dokumentacja"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licencja AGPL-3.0-or-later"></a>

<a href="#download">Pobierz</a> · <a href="#quickstart">Szybki start</a> · <a href="#features">Funkcje</a> · <a href="#independent-benchmarks">Benchmarki</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Bezpieczeństwo</a> · <a href="#build-it-yourself">Budowanie</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.5-168349?style=for-the-badge&logo=github&logoColor=white" alt="Pobierz v0.1.0-beta.5"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Czytaj dokumentację"></a>

</div>

---

> **Status beta (`v0.1.0-beta.5`):** Gotowa do testów, renderowania PDF, ekstrakcji tekstu, zweryfikowanej redakcji i konwersji dokumentów. Zapis PDF/A i PDF/UA pozostaje w aktywnej fazie beta. Krytyczne pliki archiwalne lub dostępne weryfikuj więc zewnętrznym [`veraPDF`](https://verapdf.org/) (oraz czytnikiem ekranu lub PAC dla PDF/UA). Przeczytaj [Znane ograniczenia](../reference/known-limits.md), [Rozwiązywanie problemów](../guides/troubleshooting.md) oraz [`CHANGELOG.md`](../../CHANGELOG.md). Dokumentacja znajduje się na **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (kopia lustrzana na [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Podgląd natywnej przeglądarki desktopowej GPU RuPDF wyświetlającej naukowy dokument PDF z osadzonym wektorowym wykresem punktowym" width="900"></a>
</p>
<p align="center"><em><strong>Natywna przeglądarka desktopowa GPU RuPDF (<code>rupdf-viewer</code>).</strong> Renderowanie w wielu kartach, natychmiastowe wyszukiwanie, zarządzanie kolorami ICC, adnotacje, AcroForms i redakcja (<a href="../guides/viewer.md">Przewodnik przeglądarki</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Który plik pobrać?

Zweryfikowane pliki binarne **`v0.1.0-beta.5`** i `SHA256SUMS.txt` pobierzesz z **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5)** (rejestry crates.io, PyPI, npm, NuGet i Maven Central nie są jeszcze aktywne w fazie beta):

| Twój cel | Wybierz ten plik (`v0.1.0-beta.5`) | Kolejny krok |
|---|---|---|
| **Przeglądarka desktopowa Windows** | `RuPDF-Viewer-v0.1.0-beta.5-windows-x64.msi` | Uruchom instalator (dostępne także `x86` i `arm64`) |
| **Wiersz poleceń Windows** | `rupdf-v0.1.0-beta.5-windows-x64.msi` | Uruchom instalator, otwórz terminal i wpisz `rupdf --version` |
| **Przeglądarka desktopowa macOS** | `RuPDF-Viewer-v0.1.0-beta.5-macos-universal.dmg` | Otwórz `.dmg` i przeciągnij `RuPDF Viewer` do Applications |
| **Wiersz poleceń macOS** | `rupdf-v0.1.0-beta.5-macos-universal.tar.gz` | Rozpakuj i umieść `rupdf` w `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.5_amd64.deb` | Wykonaj `sudo apt install ./rupdf_0.1.0.beta.5_amd64.deb` (także `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.5-1.x86_64.rpm` | Wykonaj `sudo dnf install ./rupdf-0.1.0.beta.5-1.x86_64.rpm` (także `aarch64`) |
| **Starszy Linux / Alpine / kontenery** | `rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` | Rozpakuj i uruchom bezpośrednio (zero bibliotek dynamicznych) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b5-cp39-abi3-*.whl` dla Twojego OS | Wykonaj `pip install --find-links . pyrupdf --pre` (**nie** instaluj `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.5.nupkg` | Wykonaj `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.5.jar` | Dodaj do classpath (automatycznie wypakowuje i keszuje biblioteki JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.5-android.aar` | Umieść w `app/libs/` (zawiera wszystkie 4 ABI) |
| **Apple iOS i macOS** | `rupdf-v0.1.0-beta.5-apple-xcframework.zip` | Rozpakuj i dodaj jako lokalną zależność Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.5.tar.gz` | Rozpakuj i uruchom `npm install` na dołączonym archiwum |

Aktualizacja pakietu Debian `.deb` z wersji `v0.1.0-beta.2` wymaga jednorazowo polecenia `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb`. Metadane pakietu używają wersji `0.1.0~beta.5`, aby finalne wydanie `0.1.0` aktualizowało się czysto. Pełny [Przewodnik instalacji](../getting-started/installation.md) opisuje SDK C/C++, funkcje Cargo i szablony menedżerów pakietów.

<a id="quickstart"></a>

## ⚡ Szybki start w 3 poleceniach

```bash
# Wyrenderuj strony do PNG w rozdzielczości 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Wyodrębnij zwykły tekst w kolejności czytania (dodaj --keep-hyphens, aby zachować łączniki na końcu wierszy)
rupdf draw -F txt -o report.txt report.pdf

# Trwale usuń dane osobowe i wszystkie osadzone załączniki (weryfikuje wynik przed kodem wyjścia 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Co zawiera RuPDF

| Obszar | Najważniejsze możliwości |
|---|---|
| 🖼️ **Renderowanie i podgląd** | Programowy rasteryzator w czystym Ruście, zarządzanie kolorami ICC v2/v4, nadruk CMYK, pasmowy streaming 600+ DPI (`rupdf raster`), natywna przeglądarka GPU (`rupdf-viewer`) oraz bezframeworkowy WebViewer w przeglądarce (`apps/webviewer/`). |
| 🔄 **29+ wejść na 35+ wyjść** | Otwiera PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, starsze DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` nieobsługiwane), OFD, komiksy i ponad 15 kodeków obrazów. Eksportuje do PDF, EPS, SVG, obrazów, strumieni druku, Markdown, Office lub EPUB z `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Edycja, formularze i podpisy** | Edycja niemutowalnych migawek, zachowujące tagi `merge`/`split`/`resize`, AcroForms, `multifill`, XFDF/FDF, pieczęcie i numeracja Batesa, walidacja i zapis beta PDF/A (`1b`–`4f`) oraz PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD oraz podpisy SHA-256 PAdES i Ed25519. |
| 🔍 **Tekst, tabele, OCR i RAG** | Stronicowana ekstrakcja tekstu w kolejności czytania (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), 5 strategii wykrywania tabel, fragmenty RAG świadome nagłówków (`rupdf chunks`), wyszukiwanie trigramowe i rozmyte, offline OCR w Ruście (`ocrs`/`rten`) oraz 21 symbologii kodów kreskowych. |
| 🔐 **Prawdziwa redakcja i utwardzenie** | Czyszczenie strumieni treści, pikseli, celów łączy, strumieniowych pól formularzy, warstw OCG, etykiet stron, metadanych JPEG oraz wszystkich załączników z obowiązkową weryfikacją po zapisie dla ciągów znaków, niestandardowych nazw PDF i strumieni. Globalne `#![forbid(unsafe_code)]`, `--timeout` i `--strict-warnings`. |
| 🧩 **Modułowe skrzynki, MCP i SDK** | Zunifikowany pakiet `rupdf` (7 addytywnych cech Cargo), lekki pakiet biurowy `ruoffice`, CLI z 44 podpoleceniami (`rupdf`, w tym `pdfua` i `raster`), izolowany serwer MCP z 11 narzędziami (`rupdf-mcp`) oraz C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift i `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Niezależne benchmarki (`v0.1.0-beta.4`, 31 grudnia 2026 r.)

Niezależny audyt przetestował opublikowane binaria **`v0.1.0-beta.4`** 31 grudnia 2026 r. (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, jeden wątek przy renderowaniu, o ile nie podano inaczej). Pełne tabele, konwersje i poprawki w `v0.1.0-beta.5` znajdziesz w [Benchmarkach i weryfikacji](../benchmarks/index.md), a zastrzeżenia w [Znanych ograniczeniach](../reference/known-limits.md).

| Benchmark | RuPDF `beta.4` | MuPDF `1.28.7` | PDFium `162.0` | Uwagi i aktualizacje `v0.1.0-beta.5` |
|---|---|---|---|---|
| **Mieszane pliki** (40 nowych / 40 znanych, 1 start/plik) | **`8,6 s`** / **`10,7 s`** | `11,6 s` / `12,0 s` | `13,4 s` / `14,0 s` | 1. miejsce łącznie we wszystkich 8 kolumnach szybkości. Suma samej pracy `8,4 s` / `10,5 s` (hayro `13,3 s` / `13,8 s`) |
| **Długie dokumenty** (10 nowych / 12 znanych, 1 start/plik) | **`22,0 s`** / **`25,0 s`** | `25,5 s` / `31,7 s` | `46,2 s` / `33,0 s` | Suma samej pracy `21,9 s` / `24,9 s` (hayro `33,1 s` / `40,4 s`). Skany ~2&times; szybsze niż w `beta.3` |
| **Wielowątkowość** (300 stron, 8 wątków, CLI) | **`2,7 s`** | `12,8 s` | Jednowątkowy | 1 wątek `8,3 s` wobec `13,5 s` w MuPDF. Szczytowy RAM dla 40 nowych plików spadł ze `156 MB` do **`92 MB`** (typowo `28 MB`) |
| **Szybkość tekstu** (40 nowych / 40 znanych plików) | **`0,89 s`** / **`0,90 s`** | `1,61 s` / `1,95 s` | `3,39 s` / `3,74 s` | Domyślnie wielowątkowo. 1 wątek `-T 1` `1,50 s` wobec `1,51 s` w MuPDF (`beta.3` miała `2,16 s`) |
| **Dokładność wizualna** (233 nieznane / 1 283 wcześniejsze) | **`0 / 404`** / `1 / 1 902` | `1 / 407` / `25 / 1 955` | `0 / 416` / `3 / 1 939` | `0` nieznanych odchyleń w GovDocs1. Jedyna wcześniejsza różnica trafnie pogrubiła `Arial Black` |
| **Dokładność tekstu** (254 WWW / 15 artykułów, słowa i kolejność) | `97,67%` / `93,57%` & `95,47%` / `96,51%` | `97,11%` / `97,93%` & `94,13%` / `98,17%` | `97,85%` / **`98,22%`** & `94,28%` / `98,06%` | Kolejność w artykułach wzrosła z `93,75%` do `96,51%`. `beta.5` dodaje `--keep-hyphens` (`V-19`) i kolejność WWW z tagów (`U-10`) |
| **Uszkodzone PDF-y** (3 800 nowych uszkodzonych plików) | **`0` awarii / `0` zawieszeń** (`3 339` otwarto) | `0` awarii (`2` &gt;15 s) | `0` awarii (`1` &gt;15 s) | Otwarto `88%` (hayro `708` awarii, Poppler `1` awaria). `42%` plików otwartych tylko przez RuPDF było pustych z ostrzeżeniami |
| **Redakcja i podpisy** (63 kryjówki / 18 podpisów) | **`0` wycieków** (`54` czyste, `9` odrzucone), **`18/18`** podpisów | — | — | Zero wycieków w 45 starych i 18 nowych miejscach. CI `beta.5` potwierdza `0,0000%` różnicy pikseli `clean -S` CFF w `mutool` i `pdftoppm` (`V-17`) |
| **Kolory druku** (500 pól CMYK, CIE76) | `4,0` śr. (`beta.3` `2,8`) | **`0,2`** śr. | `0,7` śr. | Regresja ciemnego `K` w `beta.4` (`V-18`). CI `beta.5` mierzy **`1,418`** śr. (`1,210` przy `K=100%`) względem `mutool` i `pdfium` |
| **PDF/A i PDF/UA** (pełny korpus `veraPDF`) | **`1 162/1 333`** PDF/A (`87%`), `140/240` PDF/UA | — | — | CI `beta.5` osiąga **`89,27%`** (`1 348 TP / 37 FP`, `0` FP dla PDF/UA), **`37/37`** zapisu UA-1 i **`37/37`** UA-2 oraz **`0,00`** MAE `DjVuLibre` |

---

<a id="cli-and-sdks"></a>

## 💻 Krótkie przykłady kodu

### Rust (`rupdf` i `ruoffice`, Edition 2024, MSRV 1.93)

W fazie beta pakiety nie są jeszcze opublikowane na crates.io, więc korzystaj z przypiętego tagu wydania w Git:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
# Minimalna kompilacja tylko dla PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5", default-features = false, features = ["pdf"] }
# Lekki pakiet biurowy (bez zależności JS, OCR i kodów kreskowych):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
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

Oficjalna nazwa pakietu to **`pyrupdf`** (nie `rupdf`, która należy do niezwiązanego projektu na PyPI). Pobrany plik wheel zainstaluj poleceniem `pip install --find-links . pyrupdf --pre`:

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

### Wszystkie wiązania językowe i przewodniki migracji

| Ekosystem | Szybki start | Dokumentacja |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Dokumentacja Pythona](../reference/python.md) · [Migracja z PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS i WebViewer** | `cd apps/webviewer && npm install && npm start` | [Dokumentacja WASM i TS](../reference/wasm-typescript.md) |
| **C11 i C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Dokumentacja C, C++ i C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Dokumentacja C, C++ i C#](../reference/c-cpp-csharp.md) |
| **Java, Android i iOS** | `rupdf-java-0.1.0-beta.5.jar`, `rupdf-v0.1.0-beta.5-android.aar`, `RuPDF.xcframework` | [Java, Android i iOS](../reference/java-android.md) |
| **Migracja z innych narzędzi** | Zestawienia poleceń CLI i API | [Migracja z MuPDF](../migration/from-mupdf.md) · [Migracja z PDFium, Poppler i qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Bezpieczeństwo i ochrona

- **W 100 % bezpieczny silnik w Ruście.** Wszystkie 20 pakietów przestrzeni roboczej wymuszają `#![forbid(unsafe_code)]`, a `cargo deny` blokuje `cc`, `cmake` i `bindgen` dla silnika, CLI, MCP oraz WebAssembly.
- **Ograniczone zasoby i surowe ostrzeżenia.** Twarde `Limits`, limity płaskich i zagnieżdżonych obiektów Form XObject (`1 000 000`) z ochroną przed wzmacnianą rekurencją na poziomie `4 096`, `--timeout <secs>`, `--max-form-expansions` oraz `--strict-warnings` chronią serwery przed złośliwymi danymi wejściowymi.
- **Zweryfikowana redakcja i poufne zgłoszenia.** `rupdf redact` usuwa strumienie treści, piksele, cele łączy, strumieniowe wartości formularzy, nazwy OCG, etykiety stron, metadane JPEG oraz wszystkie załączniki przy `--scrub-attachments`. Następnie ponownie otwiera plik i weryfikuje ciągi znaków, niestandardowe nazwy PDF i strumienie przed kodem wyjścia `0`. Luki zgłaszaj poufnie przez [`SECURITY.md`](../../SECURITY.md) i zapoznaj się z [Modelem bezpieczeństwa](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Budowanie ze źródeł

Wymaga Rusta `1.93+` (kanał `stable` w [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) bez kompilatorów C ani C++ dla bibliotek głównych, CLI, MCP czy WebAssembly. Do kompilacji `rupdf-viewer` na pulpicie Linux zainstaluj systemowe nagłówki okienkowe (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # wielofunkcyjne CLI rupdf + rupdf-raster
cargo install --path crates/viewer  # desktopowa przeglądarka GPU
cargo install --path crates/mcp     # izolowany serwer MCP
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Dokumentacja, podziękowania i licencja

- **Dokumentacja:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (kopia lustrzana Read the Docs na **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, źródła w [`docs/index.md`](../index.md)).
- **Zarządzanie projektem:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) oraz [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Kluczowe zależności open source:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts i skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs i rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) oraz [AccessKit](https://github.com/AccessKit/accesskit). Projekt korzysta też z fontów URW Base 35 (`AGPL-3.0-or-later` z Font Exception), Adobe CMap Resources i Glyph List (3-Clause BSD).

Udostępniane na licencji **GNU Affero General Public License v3.0 lub nowszej (`AGPL-3.0-or-later`)**. Pełną treść znajdziesz w [`LICENSE`](../../LICENSE).
