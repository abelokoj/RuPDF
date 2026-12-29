<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Język:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Szybki. Bezpieczny. Czysty Rust.

Niezależny, w 100% bezpieczny pamięciowo (`#![forbid(unsafe_code)]`) silnik dokumentów zbudowany od podstaw w czystym Ruście bez jakichkolwiek zależności C/C++ w silniku. Obsługuje PDF, Office, e-booki, EPS, SVG, OCR, kody kreskowe, trwałą anonimizację (redaction), podpisy cyfrowe oraz RAG poprzez modularne crate'y `rupdf` i `ruoffice`. Workspace dostarcza CLI z 43 podkomendami, natywną przeglądarkę desktopową GPU, przeglądarkowy WebViewer, odizolowany serwer MCP oraz sześć natywnych wiązań językowych.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="Wydanie v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android i WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Status CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ formatów wejściowych i 35+ wyjściowych"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licencja AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Dlaczego powstał</a> · <a href="#overview">Przegląd</a> · <a href="#independent-benchmarks">Benchmarki</a> · <a href="#download">Pobierz</a> · <a href="#the-tour">Możliwości</a> · <a href="#security-and-safety">Bezpieczeństwo</a> · <a href="#cli-and-sdks">CLI i SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Budowanie</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="Pobierz v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Czytaj dokumentację"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Dlaczego powstał

Niezaufane pliki PDF, dokumenty pakietu Office, czcionki oraz osadzone obrazy należą do najbardziej ryzykownych powierzchni ataku parserów we współczesnym oprogramowaniu. Mimo to większość potoków przetwarzania dokumentów wciąż łączy wieloletnie biblioteki C i C++ do renderowania z osobnymi środowiskami uruchomieniowymi do konwersji Office i OCR. Polegają również na kruchych nakładkach wizualnych zamiast prawdziwej anonimizacji (redaction) oraz blokadach kontekstu na wątek, które utrudniają działanie na serwerach wielordzeniowych i w WebAssembly.

**RuPDF** wybiera czystą kartę. Każdy parser, kodek obrazów, potok zarządzania kolorem ICC, silnik kształtowania OpenType, rasteryzator programowy, silnik układu Office i e-booków, kodek kodów kreskowych, środowisko OCR oraz moduł podpisu kryptograficznego działa w jednym workspace w czystym Ruście z `#![forbid(unsafe_code)]`. Silnik nie ma żadnych zależności C/C++ i udostępnia niemutowalne migawki dokumentów `Send + Sync`. Jeden silnik napędza wielokomendowe CLI z 43 podkomendami, natywną przeglądarkę desktopową GPU, przeglądarkowy WebViewer, odizolowany serwer MCP, modularne crate'y Rust (`rupdf` i `ruoffice`) oraz sześć natywnych wiązań językowych.

> **Status wersji beta (`v0.1.0-beta.1`):** Renderer, odzyskiwanie uszkodzonych plików, silnik anonimizacji (redaction) oraz weryfikator podpisów RuPDF zostały niezależnie przetestowane w porównaniu z MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf i pyHanko. Publiczne API oraz walidacja zgodności z PDF/A wciąż dojrzewają. Do prawnie wiążącej certyfikacji archiwalnej PDF/A uruchamiaj zewnętrzny [`veraPDF`](https://verapdf.org/) obok RuPDF.

---

<a id="overview"></a>

## 🚀 Przegląd

RuPDF łączy dokumenty o stałym układzie, adaptacyjne e-booki, nowoczesne i starsze formaty pakietu Office, grafikę wektorową oraz obrazy rastrowe w jednym wielowątkowym, bezpiecznym potoku w czystym Ruście. Wszystko działa całkowicie offline, bez kompilatorów C/C++ i bez ukrytych połączeń sieciowych.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Bezpieczna szybkość klasy C/C++</h3><p><b>0.21%</b> odsetek odosobnionych odchyleń wizualnych na 572 nieznanych PDF-ach, ex aequo z PDFium i hayro, oraz <b>0 awarii</b> na 3 000 uszkodzonych plików. Zajmuje <b>#1</b> na 1 200 stronach książek (<code>21.2 s</code>, bez czasu uruchomienia) i działa <b>2.55&times; szybciej</b> niż MuPDF CLI na 8 wątkach.</p></td>
<td width="33%" valign="top"><h3>🔐 Bezpieczeństwo i trwała anonimizacja</h3><p>Polityka <code>#![forbid(unsafe_code)]</code> w całym workspace i zero silników C/C++, twarde limity <code>Limits</code>/<code>--timeout</code>, wyczyszczonych <b>36/39</b> miejsc ukrywania danych (z <code>--scrub-attachments</code>) oraz wykrytych <b>16/16</b> ataków fałszowania podpisów.</p></td>
<td width="33%" valign="top"><h3>🖥️ Jeden silnik, wszędzie</h3><p>Z <b>29+</b> formatów wejściowych do <b>35+</b> wyjściowych (PDF, Office, EPS, e-booki, OCR, 21 kodów kreskowych), modularny <code>rupdf</code> i lekki <code>ruoffice</code>, CLI z 43 podkomendami, przeglądarka GPU, WebViewer, serwer MCP i 6 natywnych SDK.</p></td>
</tr>
</table>

### ✨ Co zawiera RuPDF

| Obszar | Najważniejsze funkcje |
| :--- | :--- |
| 🖼️ **Renderowanie i podgląd** | Rasteryzator programowy z dokładnym pokryciem pikseli, zarządzanie kolorem ICC v2/v4, CMYK i nadruk kolorów specjalnych (overprint), pasmowe strumieniowanie 600+ DPI (`rupdf raster`), natywna przeglądarka desktopowa GPU na `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) oraz gotowy przeglądarkowy WebViewer (`apps/webviewer/`). |
| 🔄 **Uniwersalna konwersja** | **29+ formatów wejściowych** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, starsze DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, komiksy, 15+ kodeków graficznych) do **35+ wyjściowych** z presetami jedną flagą (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Edycja, podpisy i anonimizacja** | Niemutowalne migawki `Edit`/`History`, AcroForms i XFDF/FDF/`multifill`, usuwalne pieczęcie i numeracja Batesa, podpisy PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) oraz Ed25519, e-faktury Factur-X/ZUGFeRD i prawdziwa anonimizacja strumienia zawartości z `--scrub-attachments`. |
| 🔍 **Tekst, tabele i RAG** | Ekstrakcja w kolejności czytania i w kolejności strumienia (`--order stream`), 5-strategiczne oceniane wykrywanie tabel, dzielenie na fragmenty RAG z kontekstem nagłówków (`rupdf chunks` oraz `tsv`, `hocr`, `alto`, `exact-html`), wyszukiwanie trigramowe i rozmyte odporne na OCR, a także analiza MathML/wykresów/par klucz–wartość przez `rupdf intel`. |
| 🏷️ **OCR i 21 kodów kreskowych** | Selektywny, neuronowy OCR offline w czystym Ruście (`ocrs`/`rten` i Safetensors) tworzący przeszukiwalne warstwy `ocr.pdf` oraz kodowanie i dekodowanie wszystkich 21 symbolik 1D/2D ISO/IEC i SMPTE z automatycznym prostowaniem pochylenia i usuwaniem szumu. |
| 🧩 **Modularne crate'y i SDK** | 7 addytywnych flag Cargo w `rupdf` + lekki crate biurowy `ruoffice`, wielokomendowe CLI (43 podkomendy), odizolowany serwer MCP z 11 narzędziami (`rupdf-mcp`) oraz wiązania C11, C++20, .NET 8, Python (`abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework i `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Niezależne benchmarki

Wszystkie testy przeprowadzono na **nieznanych wcześniej rzeczywistych plikach PDF**, nigdy nieużywanych podczas tworzenia RuPDF (28 grudnia 2026 r., AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, nieskompresowane wyjście 150 DPI). **Czas uruchamiania procesu został odjęty**, aby uczciwie porównać ustaloną wydajność bibliotek. Pełna metodologia, przedziały ufności, zastrzeżenia oraz pakiety testów regresyjnych CI znajdują się w [Benchmarks &amp; Verification](../benchmarks/index.md).

| Benchmark | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | Inne silniki |
|---|---|---|---|---|
| **Dokładność wizualna** (572 nieznane PDF-y GovDocs1 + SafeDocs, 1 031 stron, odsetek odosobnionych odchyleń, mniej = lepiej) | **`0.21%`** (2 strony, **98.9%** zgodności z MuPDF) | `0.42%` (4 strony) | `0.21%` (2 strony) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (15 stron) |
| **Długie książki** (12 &times; 100 stron = 1 200 stron, bez startu) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **Pliki mieszane** (40 plików &le;8 str., bez startu) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`. 3&ndash;7&times; szybciej niż Ghostscript/pdf.js/PDFBox |
| **Wielowątkowość** (8 wątków, 300 stron, ze startem) | **`3.1 s`** (**2.55&times; szybciej** niż MuPDF CLI) | `7.9 s` | Jednowątkowy | RuPDF 1 wątek `9.3 s` vs MuPDF 1 wątek `11.8 s` |
| **Uszkodzone PDF-y** (3 000 losowo uszkodzonych plików) | **`0` awarii / `0` zawieszeń** (`2,585` otwarto, `415` odrzucono) | `0` awarii (`1,748` otwarto) | `0` awarii (`1,746` otwarto) | Poppler `1` awaria, hayro `612` awarii |
| **Szczytowe RAM przy atakach DoS** (16 złośliwych plików) | **`532 MB`** | — | `5.1 GB` | Typowe RAM dla 40 plików: RuPDF `32 MB` vs PDFBox `247 MB`, pdf.js `514 MB` |
| **Skuteczność anonimizacji** (39 miejsc ukrywania danych) | **`36 / 39`** wyczyszczono | — | — | PyMuPDF `19 / 39` domyślnie, `25 / 39` rozszerzone czyszczenie |
| **Fałszowanie podpisów** (16 sfałszowanych/zmodyfikowanych ataków) | **`16 / 16`** wykryto | — | — | Na równi z `pyHanko 0.38.2` (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 Pobieranie i instalacja

Automatyczne budowania GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) publikują 74 zweryfikowane artefakty (73 pakiety + `SHA256SUMS.txt`) dla wersji **`v0.1.0-beta.1`** na stronie **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**:

| Platforma / Cel | Formaty pakietów (`v0.1.0-beta.1`) | Uwagi |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` i `.zip`, osobny `RuPDF-Viewer-*.msi`/`.zip`, współdzielony `rupdf-c-sdk-*.zip` i statyczny `rupdf-c-static-*.zip` | Wielokomendowe `rupdf.exe` + skrypt `rupdf-raster.cmd` + `rupdf-mcp.exe`. W zestawie szablony Winget (`packaging/winget/`) i Scoop (`packaging/scoop/`) |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, współdzielone i statyczne C/C++ SDK `.tar.gz` | Natywne kompilacje Apple Silicon, Intel i Universal2. Szablony Homebrew formula i cask w `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, statyczny `musl`, `i686`, `armv7`) | CLI oraz osobny `rupdf-viewer` jako `.tar.gz`, `.deb`, `.rpm`, współdzielone i statyczne C/C++ SDK `.tar.gz` | Statyczne binaria musl nie wymagają zewnętrznych bibliotek. Szablony AppImage i Flatpak w `packaging/linux/` |
| **Apple iOS i macOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | Pakiet SwiftPM (`Package.swift`, `RuPDF.xcframework` dla iOS, Simulator, macOS, `opt-level = "s"`), wrapper Swift i przykład SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | Zawiera wszystkie 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + zero-copy `AndroidDrawDevice` + przykład Jetpack Compose |
| **Pakiety językowe** | Python `cp39-abi3` wheels + sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` + czysty `-sources.jar` + paczka JNI, `rupdf-wasm-*.tar.gz` | Gotowe pakiety dla Linux/macOS/Windows. Każdy pobrany plik zweryfikuj za pomocą `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

```toml
[dependencies]
# Pełny silnik (domyślne funkcje: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# Minimalna kompilacja tylko dla PDF (addytywne funkcje, pomiń niepotrzebne):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# Lekki siostrzany crate wyłącznie dla Office (bez zależności JS, OCR i kodów kreskowych):
# ruoffice = "0.1"
```

Zobacz pełny [Przewodnik instalacji](../getting-started/installation.md), aby poznać flagi kompilacji skrośnej, budowanie na Androida z `cargo-ndk` i szablony menedżerów pakietów w `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Przegląd możliwości

### 📄 Renderowanie, edycja i standardy

- **Renderowanie klasy C/C++ w bezpiecznym Ruście.** Stałoprzecinkowe krokowanie DDA linii skanowania, bezblokadowe buforowanie obrysów czcionek przez `OnceLock`, pamięć podręczna L1 na 2 048 glifów oraz bezpośrednie strumieniowanie całej strony (`PdfDocument::interpret_into`) utrzymują wysoką szybkość. Potok obsługuje 8- i 16-bitowy RGB, skalę szarości, CMYK, soft-proofing ICC, overprint, miękkie maski oraz kolorowe glify OpenType SVG/COLR.
- **Niemutowalna edycja PDF z historią migawek.** Tworzenie, łączenie, kompletowanie dwustronne, dzielenie, przycinanie, plakatowanie, linearyzacja (`clean -l`), podzbiory czcionek i spłaszczanie (`bake`) odbywają się poprzez niemutowalne migawki. Edytuj pola AcroForm, masowo wypełniaj formularze z CSV/JSON (`multifill`), wymieniaj FDF/XFDF oraz nakładaj usuwalne otagowane pieczęcie, znaki wodne, nagłówki/stopki i numerację Batesa.
- **Standardy, e-faktury i podpisy kryptograficzne.** Waliduj i konwertuj dokumenty w stronę PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) oraz PDF/X (`1a`/`3`/`4`), a także osadzaj faktury XML Factur-X, ZUGFeRD lub XRechnung oraz portfolio `/Collection`. Składaj lub weryfikuj podpisy SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP i ISO/TS 32004 `/MAC`.

### 🔄 Uniwersalna konwersja, Office i EPS

- **Z 29+ formatów wejściowych do 35+ wyjściowych.** Otwieraj dokumenty o stałym i zmiennym układzie, archiwa, obrazy i pliki biurowe za jednym API `Document`. Zapisuj do PDF, EPS, SVG, PNG, JPEG, JP2, wielostronicowego TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX lub EPUB, albo użyj gotowych profili `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Natywny odczyt i zapis EPS.** `DocumentFormat::Eps` dekoduje nagłówki ASCII `%!PS-Adobe-` EPSF oraz binarne DOS EPS za pomocą ograniczonego czytnika podzbioru grafiki PostScript w czystym Ruście, natomiast `OutputFormat::Eps` generuje czysty `%!PS-Adobe-3.0 EPSF-3.0` z dokładnymi `%%BoundingBox` i `%%HiResBoundingBox`.
- **Lekki crate `ruoffice`, HTML `Story` i szablony Mustache.** Wybierz `ruoffice`, gdy potrzebujesz wyłącznie DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX lub starszych formatów Office bez zależności JS, OCR czy kodów kreskowych. Generuj stronicowane PDF-y z HTML5/CSS/Taffy poprzez `Story` albo wypełniaj szablony Mustache HTML i Word `.docx` poleceniem `rupdf template`.

### 🔍 Ekstrakcja tekstu, OCR i kody kreskowe

- **Tekst strukturalny z wyborem kolejności.** Wydobywaj tekst semantyczny, style i dokładne czworokąty znaków w trybach `ReadingOrder::Automatic`, `Layout`, `Tags` lub czystej kolejności strumienia zawartości (`--order <auto|stream|layout|visual|tags>`). Wykropkowania (dot leaders) i numery stron pozostają domyślnie nienaruszone, dopóki usuwanie żywej paginy nie zostanie jawnie włączone.
- **Tabele, fragmenty RAG i analiza dokumentów.** Korzystaj z 5-strategicznej ekstrakcji tabel (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) oraz dzielenia na fragmenty RAG z kontekstem nagłówków (`rupdf chunks` oraz `tsv`, `hocr`, `alto`, `exact-html`). Do dyspozycji jest także trwałe wyszukiwanie trigramowe lub rozmyte dla OCR (`rupdf grep`) oraz analiza układu, wykresów na tabele, par klucz–wartość i MathML (`rupdf intel`).
- **Offline OCR w czystym Ruście i 21 symbolik kodów kreskowych.** Zamieniaj skany lub obszary rastrowe w przeszukiwalne pliki `ocr.pdf` z użyciem lokalnych wag `.rten` (`ocrs`/`rten`) lub Safetensors bez żadnych automatycznych pobrań. Koduj i dekoduj wszystkie 21 symbolik 1D/2D ISO/IEC i SMPTE z automatycznym prostowaniem pochylenia (deskew) i odszumianiem (despeckle).

### 🖥️ Przeglądarka desktopowa, WebViewer i MCP

- **Natywna przeglądarka desktopowa GPU (`rupdf-viewer`).** Ta wieloplatformowa przeglądarka z kartami oparta na `wgpu`, `winit` i `AccessKit` oferuje ograniczony cache kafelków LRU, tryb ciemny chroniący zdjęcia, tonowanie dwukolorowe oraz Night Light. Dodaje też wyszukiwanie SyncTeX w przód i wstecz, progresywne ładowanie zakresów HTTPS, interaktywne opcje druku (`PrintOptions`), adnotacje, AcroForms i konfigurowalne skróty JSON.
- **Przeglądarkowy WebViewer bez frameworków (`apps/webviewer/`).** Gotowa jasna/ciemna przeglądarka internetowa napędzana przez `@rupdf/wasm` i Web Worker `RenderPool` z obsługą przeciągania i upuszczania, miniatur, powiększenia, podświetlania wyszukiwania, kopiowania tekstu, eksportu PNG oraz paneli metadanych i spisu treści.
- **Odizolowany serwer MCP (`rupdf-mcp`) i wielokomendowe CLI (`rupdf`).** Udostępniaj 11 narzędzi dokumentowych przez JSON-RPC 2.0 stdio w rygorystycznie kanonizowanych piaskownicach `AllowedRoot`. Automatyzuj potoki jednym plikiem binarnym `rupdf` z 43 podkomendami, w tym `rupdf raster` i izolowane skrypty JS `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Bezpieczeństwo i ochrona

Niezaufane dokumenty są traktowane jako wrogie dane wejściowe w każdej warstwie workspace.

- **Bezpieczeństwo w czasie kompilacji i polityka zero C/C++ w silniku.** Wszystkie 20 crate'ów wymuszają `#![forbid(unsafe_code)]` i `#![forbid(unsafe_op_in_unsafe_fn)]`, a `cargo deny` zabrania `cc`, `cmake` i `bindgen` w silniku głównym, CLI, serwerze MCP i WebAssembly.
- **Twarde limity zasobów, limity czasu i rygorystyczne ostrzeżenia.** `Limits` i `CancelToken` ograniczają dekodowane strumienie, wymiary oraz współczynniki kompresji obrazów przed alokacją pamięci, zagnieżdżone rozwinięcia Form XObject, liczbę znaków, głębokość rekurencji i wykonywanie JS. CLI dodaje globalny watchdog `--timeout <secs>` oraz `--strict-warnings`, aby puste lub uszkodzone strony oraz nieobsługiwane kodeki (np. AVIF) nigdy nie przechodziły po cichu.
- **Prawdziwa anonimizacja i bezpieczne domyślne szyfrowanie.** `rupdf redact` przepisuje strumienie zawartości, czyści piksele rastrów oraz normalizuje proste i typograficzne cudzysłowy i myślniki. Polecenie ostrzega o `uninspected_attachments`, obsługuje `--scrub-attachments` i zwraca kod wyjścia `3` przy braku trafień lub niezweryfikowanych załącznikach. Podanie `-U` lub `-O` w `rupdf clean` bez `-E` bezpiecznie wybiera domyślnie `aes-256` (`aes-256-gcm` jest udokumentowany jako eksperymentalne rozszerzenie ISO/TS 32003 o ograniczonym wsparciu w zewnętrznych przeglądarkach).
- **Ciągły fuzzing i testy obciążeniowe.** 13 celów libFuzzer w `fuzz/fuzz_targets/`, bramka CI fuzz-smoke na 2 500 iteracji, bramka soak na 1 000 dokumentów oraz `0` awarii na 3 000 losowo uszkodzonych PDF-ów. Zobacz pełny [Model bezpieczeństwa i ochrony](../reference/security-and-safety.md).

<details>
<summary><b>20 crate'ów w workspace (szczegółowe zestawienie)</b></summary>

<br>

Dwadzieścia crate'ów w czystym Ruście z `#![forbid(unsafe_code)]` (Edition 2024, MSRV 1.93) tworzy jeden przejrzysty i łatwy do audytu workspace:

| Crate | Odpowiedzialność |
|---|---|
| `crates/rupdf` | Zunifikowana wieloformatowa fasada `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, zapis, porównywanie, walidacja, reflow) z 7 addytywnymi funkcjami Cargo |
| `crates/ruoffice` | Lekka fasada Office w czystym Ruście (`OfficeDocument`, `OfficePage`, szablony, opcjonalny `pdf-export`) bez zależności JS, OCR i kodów kreskowych |
| `crates/core` | Geometria (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), archiwa (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Filtry strumieni (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, predyktory), 15+ dekoderów obrazów, kryptografia w czystym Ruście AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Zarządzanie profilami ICC v2/v4, przestrzenie kolorów Device/Calibrated/Lab/Indexed/Separation/DeviceN, soft-proofing, overprint |
| `crates/font` | Parsowanie OpenType/TrueType/CFF/Type 1, kształtowanie HarfRust, mapy Adobe CJK CMap, subsetting czcionek, kolorowe glify (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Odizolowane, opomiarowane środowisko JavaScript (`boa_engine`) z limitami kroków, pamięci i rekurencji |
| `crates/display` | Niezależny od formatu protokół `Device`, nagrywanie/odtwarzanie `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Niezależny parser PDF 1.0–2.0, naprawa XRef, niemutowalny `Edit`/`History`, interpreter, AcroForms, redaction, podpisy PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Stronicowanie HTML5/CSS/Taffy `Story` i `Book`, e-booki (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), pakiety Office, formaty stałe (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), szablony, XFA |
| `crates/render` | Rasteryzator programowy z dokładnym pokryciem, `Pixmap`, strumieniowanie pasmowe, gęste cache'owanie glifów/obrysów, dzielenie na kafelki |
| `crates/stext` | Ekstrakcja tekstu strukturalnego (`TextPage`), odtwarzanie kolejności czytania, 5-strategiczne tabele, wyszukiwanie dokładne/regex/rozmyte, trigramowy `SearchIndex`, MathML |
| `crates/output` | 34 eksportery inne niż PDF (raster, wielostronicowy TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Koder i dekoder wszystkich 21 symbolik 1D/2D w czystym Ruście z prostowaniem Radona i medianowym odszumianiem |
| `crates/ocr` | Selektywny OCR w czystym Ruście (`ocrs`/`rten` + Safetensors), deskew/binaryzacja, wyjścia `ocr.*` oraz inteligencja dokumentowa układu/wykresów/KV |
| `crates/cli` | Wielokomendowe CLI `rupdf` (43 podkomendy, w tym `rupdf raster` i host JS `rupdf run`) oraz osobny plik binarny `rupdf-raster` |
| `crates/viewer` | Wieloplatformowa przeglądarka desktopowa GPU (`wgpu` + `winit` + `AccessKit`) z kartami, trybem ciemnym, SyncTeX, strumieniowaniem HTTPS i oknem druku |
| `crates/mcp` | Serwer Model Context Protocol (MCP) JSON-RPC 2.0 stdio udostępniający 11 narzędzi w piaskownicy `AllowedRoot` |
| `crates/parity` | Różnicowy zestaw testów zgodności, runner 1 017 PDF wild-corpus, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak i benchmarki CI |
| `crates/xtask` | Weryfikacja workspace, pobieranie zewnętrznych korpusów i automatyzacja zadań |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI i SDK

### CLI (`rupdf` i `rupdf raster`)

```bash
# Sprawdź metadane i wyrenderuj strony 1-3 w rozdzielczości 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Konwertuj za pomocą presetów (archive | print | web | rag | editable) albo do/z EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Bezpieczna serwerowa ekstrakcja tekstu w kolejności strumienia z limitem czasu i rygorystycznymi ostrzeżeniami
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Trwała anonimizacja PII + czyszczenie załączników (kod wyjścia 3 przy 0 trafień lub niezweryfikowanych plikach)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Pasmowa rasteryzacja drukarkowa 600 DPI przez wielokomendowe `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` i `ruoffice`)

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
<summary><b>Szybki przegląd wszystkich 6 wiązań językowych i WebViewera</b></summary>

<br>

| Ekosystem | Ścieżka i pakiet | Szybkie budowanie / instalacja | Dokumentacja |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, zwalniający GIL `abi3-py39`) | `pip install rupdf-*.whl` lub `cd bindings/python && maturin develop --release` | [Dokumentacja Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Dokumentacja WASM i TS](../reference/wasm-typescript.md) |
| **Przeglądarkowy WebViewer** | `apps/webviewer/` (startowy WebViewer bez frameworków) | `cd apps/webviewer && npm install && npm start` | [Dokumentacja WASM i TS](../reference/wasm-typescript.md) |
| **Apple iOS i macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + przykład SwiftUI) | Dodaj rozpakowany `rupdf-*-apple-xcframework` jako zależność Swift Package | [Java, Android i iOS](../reference/java-android.md) |
| **Android i JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | Umieść `rupdf-*-android.aar` w `app/libs/` lub uruchom `cd bindings/java && ./gradlew test` | [Java, Android i iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Dokumentacja C, C++ i C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Dokumentacja C, C++ i C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Najczęściej zadawane pytania (FAQ)

<details>
<summary><b>Czy RuPDF linkuje jakiekolwiek biblioteki C lub C++?</b></summary>
<br>
W silniku głównym, CLI, serwerze MCP i kompilacjach WebAssembly nie jest kompilowana ani linkowana żadna biblioteka C ani C++. Przy każdym pushu CI uruchamia <code>cargo deny</code> z polityką <code>deny.toml</code> blokującą <code>cmake</code>, <code>bindgen</code> i <code>cc</code> na platformach desktopowych i <code>wasm32-unknown-unknown</code>, z jednym wąskim wyjątkiem dla systemu okienkowego Wayland na Linuksie w <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Czy mogę odchudzić zależności za pomocą funkcji Cargo lub <code>ruoffice</code>?</b></summary>
<br>
Tak. Główny crate <code>rupdf</code> udostępnia siedem addytywnych flag (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), domyślnie wszystkich włączonych i weryfikowanych w CI z <code>--no-default-features</code>. Użyj bezpośrednio lekkiego crate'a <code>ruoffice</code> (z opcjonalnym <code>pdf-export</code>), jeśli potrzebujesz wyłącznie dokumentów Office i szablonów bez JS, OCR i kodów kreskowych. Obsługuje on DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX oraz starsze DOC/XLS/PPT.
</details>

<details>
<summary><b>Jak RuPDF wypada na tle MuPDF, PDFium i Popplera?</b></summary>
<br>
Na 572 nieznanych wcześniej internetowych PDF-ach z GovDocs1 i SafeDocs (1 031 stron) RuPDF uzyskał <code>0.21%</code> odosobnionych odchyleń wizualnych i <code>98.9%</code> zgodności z MuPDF. Wynik ten dorównuje PDFium i hayro oraz przewyższa MuPDF 1.28.7 (<code>0.42%</code>) i Poppler (<code>1.55%</code>). Po odjęciu czasu startu procesu RuPDF zajął 1. miejsce w teście 12 książek po 100 stron (<code>21.2 s</code> wobec <code>21.5 s</code> dla MuPDF i <code>23.8 s</code> dla PDFium). Na 40 plikach mieszanych osiągnął <code>12.4 s</code>, mieszcząc się w ~10% od MuPDF i PDFium. Na 8 wątkach działał 2.55&times; szybciej niż MuPDF CLI (<code>3.1 s</code> vs <code>7.9 s</code>) i odnotował <code>0</code> awarii na 3 000 uszkodzonych PDF-ów. Pełne dane i zastrzeżenia znajdują się w <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Czy walidator PDF/A w RuPDF wystarcza do prawnie wiążącej certyfikacji archiwalnej?</b></summary>
<br>
Samodzielnie obecnie jeszcze nie. Walidator RuPDF sprawdza składnię strukturalną oraz główne reguły ISO 19005/14289, w tym schematy i właściwości XMP, <code>pdfaid</code>, <code>Interpolate</code>, klucze adnotacji <code>/F</code> i <code>/AP</code>, <code>/CIDSet</code>, funkcje transferu, przezroczystość oraz przekodowanie LZW do Flate. Przy braku błędów zwraca <i>"no issues detected by RuPDF's built-in checks"</i>. Do prawnie wiążącej zgodności archiwalnej uruchamiaj zewnętrzny <a href="https://verapdf.org/"><code>veraPDF</code></a> obok RuPDF.
</details>

<details>
<summary><b>Jak RuPDF chroni serwery przed złośliwymi plikami PDF i niepełną anonimizacją?</b></summary>
<br>
Wszystkie 20 crate'ów zakazują kodu <code>unsafe</code> i egzekwują <code>Limits</code> wraz z kooperacyjnymi budżetami <code>CancelToken</code>. Ograniczają one liczbę pikseli i współczynnik kompresji obrazów przed alokacją, zagnieżdżone Form XObject oraz znaki na stronę, uzupełnione o flagi CLI <code>--timeout &lt;secs&gt;</code> i <code>--strict-warnings</code>. Na 16 wrogich plikach DoS RuPDF osiągnął szczytowo <code>532 MB</code> pamięci podczas rysowania wobec <code>5.1 GB</code> w PDFium. W obszarze prywatności <code>rupdf redact</code> wyczyścił <code>36/39</code> miejsc ukrywania danych, obsługuje <code>--scrub-attachments</code> i normalizuje cudzysłowy oraz myślniki typograficzne. Zwraca również kod wyjścia <code>3</code>, gdy nie znaleziono trafień lub pozostały niezweryfikowane załączniki.
</details>

<details>
<summary><b>Dla jakich platform i wiązań językowych dostępne są gotowe pakiety binarne?</b></summary>
<br>
Każde wydanie na GitHubie dostarcza gotowe archiwa i instalatory CLI, MCP i Viewer dla Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) oraz Linux (<code>x86_64</code>, <code>aarch64</code>, statyczny <code>musl</code>, <code>i686</code>, <code>armv7</code>). Wydania zawierają też współdzielone i statyczne C/C++ SDK, pakiety wheel <code>cp39-abi3</code> dla Pythona, Android AAR z 4 ABI oraz pakiet Swift Package <code>RuPDF.xcframework</code> dla Apple iOS/macOS. Zestaw uzupełniają wieloplatformowy pakiet NuGet dla .NET 8, Java JAR z natywnymi bibliotekami JNI oraz archiwum <code>@rupdf/wasm</code> dla web/bundler/Node.
</details>

<details>
<summary><b>Na jakiej licencji udostępniany jest RuPDF?</b></summary>
<br>
RuPDF jest objęty licencją <b>GNU Affero General Public License v3.0 lub nowszą (<code>AGPL-3.0-or-later</code>)</b>, spójną z dołączonymi czcionkami URW Base 35 (z ich standardowym wyjątkiem na osadzanie w PostScript/PDF). Wszystkie zewnętrzne zależności Rust są weryfikowane według jawnej listy dozwolonych licencji SPDX w <code>deny.toml</code> i opisane w <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Budowanie ze źródeł

Wymaga Rusta `1.93+` (kanał `stable` w [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024). Do budowania bibliotek Rust, CLI, serwera MCP i WebAssembly nie jest wymagany żaden kompilator C ani C++. Na systemie Linux podczas kompilacji `rupdf-viewer` zainstaluj systemowe nagłówki środowiska okienkowego (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Zainstaluj wielokomendowe CLI, przeglądarkę desktopową GPU lub odizolowany serwer MCP
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Pełna weryfikacja workspace: formatowanie, clippy (-D warnings), testy, licencje/polityki i dokumentacja
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Struktura projektu</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Konfiguracja Cargo i aliasy
├── .github/
│   └── workflows/              # Potoki CI, wild-corpus (1 017 PDF), fuzzing oraz 27-zadaniowy pipeline wydań
├── apps/
│   └── webviewer/              # Interaktywny przeglądarkowy WebViewer bez frameworków (@rupdf/wasm + RenderPool)
├── assets/                     # Logo SVG Folded-Forge R oraz arkusz identyfikacji wizualnej
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + nagłówkowy wrapper RAII C++20 (`rupdf.hpp`)
│   ├── csharp/                 # Wiązanie .NET 8 C# gotowe na NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Pakiet SwiftPM (`Package.swift`), wrapper Swift i przykład SwiftUI
│   ├── java/                   # Wiązanie JNI JVM 17+, 4-ABI Android AAR i przykład Jetpack Compose
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3 wheel (`rupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) i Web Worker `RenderPool`
├── crates/                     # 20 crate'ów w czystym Ruście z `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 kodeków kodów kreskowych 1D/2D w czystym Ruście + deskew/despeckle
│   ├── cli/                    # Wielokomendowe CLI `rupdf` (43 podkomendy) + `rupdf-raster`
│   ├── codec/                  # Filtry strumieni, 15+ kodeków obrazów, kryptografia w czystym Ruście
│   ├── color/                  # Zarządzanie kolorem ICC v2/v4, separacje CMYK/spot, overprint
│   ├── core/                   # Geometria, limity, anulowanie, archiwa, wykrywanie 29+ formatów
│   ├── display/                # Niezależne od formatu `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, kształtowanie HarfRust, Adobe CMaps, subsetting
│   ├── js/                     # Opomiarowany, odizolowany silnik JavaScript (`boa_engine`)
│   ├── mcp/                    # Odizolowany serwer Model Context Protocol JSON-RPC 2.0 (11 narzędzi)
│   ├── ocr/                    # Czysty Rust `ocrs`/`rten` i Safetensors OCR + analiza układu/wykresów/KV
│   ├── output/                 # 34 eksportery nie-PDF (raster, TIFF, druk, EPS, SVG, Office, RAG)
│   ├── parity/                 # Różnicowa zgodność, wild-corpus, veraPDF oraz bramki linearyzacji
│   ├── pdf/                    # Niezależny silnik PDF 1.0-2.0, edytor, redaction, podpisy, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, e-booki, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Rasteryzator programowy z dokładnym pokryciem, `Pixmap`, pasma i kafelki
│   ├── ruoffice/               # Lekka fasada Office w czystym Ruście (`OfficeDocument`, szablony, eksport PDF)
│   ├── rupdf/                  # Zunifikowana fasada `Send + Sync` z 7 modularnymi funkcjami Cargo
│   ├── stext/                  # Tekst strukturalny, kolejność czytania, 5-strategiczne tabele, wyszukiwanie trigramowe/rozmyte
│   ├── viewer/                 # Wieloplatformowa przeglądarka desktopowa na `wgpu` + `winit` + `AccessKit`
│   └── xtask/                  # Weryfikacja workspace i automatyzacja zewnętrznych korpusów
├── docs/
│   ├── images/                 # Adaptacyjne ciemne/jasne banery SVG Folded-Forge na stronę główną
│   └── ...                     # 25-stronicowy portal Read the Docs / Material for MkDocs i zlokalizowane README
├── fuzz/                       # 13 odizolowanych celów libFuzzer
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Przypięty manifest SHA-256 zewnętrznego korpusu zgodności i pliki testowe
├── tools/                      # Narzędzia pomocnicze dla wyroczni różnicowych
├── .readthedocs.yaml           # Konfiguracja Read the Docs v2
├── Cargo.toml                  # Manifest workspace 20 crate'ów i linty forbid(unsafe_code)
├── CONTRIBUTING.md             # Zasady niezależnej implementacji i lista kontrolna PR
├── LICENSE                     # GNU Affero General Public License v3.0 lub nowsza
├── THIRD_PARTY_NOTICES.md      # Pełne informacje o zależnościach, czcionkach, CMap i listach glifów
├── deny.toml                   # Polityka zero kompilacji C/C++ oraz lista dozwolonych licencji SPDX
├── mkdocs.yml                  # Konfiguracja Material for MkDocs (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # Przypięty stabilny toolchain Rust + komponenty rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Podziękowania i licencja

RuPDF jest niezależną implementacją. Współtwórcy analizują otwarte specyfikacje i uznane silniki bez kopiowania kodu. Pełne zasady współpracy znajdują się w [`CONTRIBUTING.md`](../../CONTRIBUTING.md), a kompletne przypisania dla zewnętrznych crate'ów, czcionek, map CMap i list glifów w [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Pełny portal dokumentacji użytkownika i API jest dostępny pod adresem **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (źródła w [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** oraz **[fontique](https://github.com/linebender/parley)** zapewniają kształtowanie OpenType, dekodowanie obrysów i wykrywanie czcionek systemowych w czystym Ruście.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** oraz **[comrak](https://github.com/kivikakk/comrak)** obsługują układ HTML5, CSS Flexbox/Grid oraz CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** realizują neuronowy OCR offline w czystym Ruście, a **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** zapewniają natywne wyświetlanie GPU i obsługę czytników ekranu systemu operacyjnego.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` z wyjątkiem Font Exception) oraz **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Udostępniane na licencji **GNU Affero General Public License v3.0 lub nowszej (`AGPL-3.0-or-later`)**. Pełny tekst znajduje się w [`LICENSE`](../../LICENSE).
