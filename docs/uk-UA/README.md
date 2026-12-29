<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Мова:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Швидкий. Безпечний. Чистий Rust.

Незалежний, на 100 % безпечний щодо пам'яті (`#![forbid(unsafe_code)]`) рушій для документів, створений з нуля на чистому Rust без жодних C/C++-залежностей ядра. Він охоплює PDF, Office, електронні книги, EPS, SVG, OCR, штрихкоди, приховування даних (redaction), електронний підпис та RAG через модульні крейти `rupdf` і `ruoffice`. Робочий простір включає CLI з 43 підкомандами, нативний GPU-переглядач, браузерний WebViewer, ізольований MCP-сервер і шість нативних мовних прив'язок.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Реліз v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android та WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Статус CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ вхідних і 35+ вихідних форматів"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Документація"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Ліцензія AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Навіщо це створено</a> · <a href="#overview">Огляд</a> · <a href="#independent-benchmarks">Бенчмарки</a> · <a href="#download">Завантажити</a> · <a href="#the-tour">Огляд можливостей</a> · <a href="#security-and-safety">Безпека</a> · <a href="#cli-and-sdks">CLI та SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Збірка</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Завантажити v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Читати документацію"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Навіщо це створено

Недовірені PDF-файли, офісні документи, шрифти та вбудовані зображення залишаються однією з найнебезпечніших поверхонь атаки для парсерів у сучасному програмному забезпеченні. Попри це, більшість конвеєрів обробки документів досі поєднують десятирічні бібліотеки на C та C++ для рендерингу з окремими середовищами виконання для конвертації Office та OCR. Вони також покладаються на крихкі візуальні накладання замість справжнього редагування з приховуванням (redaction) і блокування контексту на потік, які заважають багатоядерним серверам і WebAssembly.

**RuPDF** обирає шлях з чистого аркуша. Кожен парсер, кодек зображень, конвеєр керування кольором ICC, шейпер OpenType, програмний растеризатор, рушій верстки Office та електронних книг, кодек штрихкодів, середовище OCR і криптографічний модуль підпису розміщені в єдиному `#![forbid(unsafe_code)]` робочому просторі на чистому Rust. Рушій не має жодних залежностей на C/C++ і надає незмінні знімки документів `Send + Sync`. Один рушій живить мультикомандну CLI з 43 підкомандами, нативний GPU-переглядач, браузерний WebViewer, ізольований MCP-сервер, модульні Rust-крейти (`rupdf` і `ruoffice`) та шість нативних мовних прив'язок.

> **Статус бета-версії (`v0.1.0-beta.2`):** Рендерер, відновлення пошкоджених файлів, рушій приховування даних (redaction) і перевірку підписів RuPDF незалежно перевірено 28–29 грудня 2026 р. у порівнянні з MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf і pyHanko. Публічні API та перевірки відповідності PDF/A ще вдосконалюються, а пакети на crates.io, PyPI (`pyrupdf`), npm і NuGet іще не опубліковані. Для юридично значущої архівної сертифікації PDF/A запускайте зовнішній [`veraPDF`](https://verapdf.org/) разом із RuPDF.

---

<a id="overview"></a>

## 🚀 Огляд

RuPDF об'єднує документи з фіксованою версткою, перекомпоновувані електронні книги, сучасні й застарілі офісні формати, векторну графіку та растрові зображення за єдиним потокобезпечним конвеєром на чистому Rust. Усе працює повністю офлайн, без компіляторів C/C++ і без прихованих мережевих запитів.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Безпечна швидкість класу C/C++</h3><p><b>0.21%</b> частка ізольованих візуальних відхилень на 572 PDF, на рівні PDFium та hayro, із <b>0 збоїв</b> на 5 000 пошкоджених файлів. Нарівні з MuPDF і PDFium на 1 200 сторінках книг (<code>27.7 s</code>, чиста робота) та <b>у ~2.5&times; швидше</b> за MuPDF CLI у 8 потоків.</p></td>
<td width="33%" valign="top"><h3>🔐 Безпека і справжнє приховування</h3><p>Політика <code>#![forbid(unsafe_code)]</code> на рівні всього робочого простору й нуль C/C++-рушіїв, ліміти інтерпретації <code>Limits</code>/<code>--timeout</code>, очищення <b>36/39</b> місць за замовчуванням (плюс очищення <code>/AF</code> і перевірка після збереження в <code>beta.2</code>) та виявлення <b>16/16</b> атак підробки підписів.</p></td>
<td width="33%" valign="top"><h3>🖥️ Один рушій усюди</h3><p>З <b>29+</b> вхідних у <b>35+</b> вихідних форматів (PDF, Office, EPS, електронні книги, OCR, 21 штрихкод), модульний <code>rupdf</code> і легкий <code>ruoffice</code>, CLI з 43 підкомандами, настільний GPU-переглядач, браузерний WebViewer, MCP-сервер і 6 нативних SDK.</p></td>
</tr>
</table>

### ✨ Що входить до RuPDF

| Напрям | Основні можливості |
| :--- | :--- |
| 🖼️ **Рендеринг і перегляд** | Програмний растеризатор із точним обчисленням покриття, керування кольором ICC v2/v4, CMYK та наддрук (overprint) плашкових кольорів, смугове потокове виведення 600+ DPI (`rupdf raster`), нативний настільний GPU-переглядач на `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) і готовий браузерний WebViewer (`apps/webviewer/`). |
| 🔄 **Універсальна конвертація** | **29+ вхідних форматів** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, класичні DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, комікси, 15+ кодеків зображень) у **35+ вихідних форматів** із пресетами одним прапорцем (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Редагування, підписи та redaction** | Незмінні знімки `Edit`/`History`, AcroForms і XFDF/FDF/`multifill`, знімні штампи й наскрізна нумерація Бейтса (Bates), підписи PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) та Ed25519, електронні рахунки Factur-X/ZUGFeRD і справжнє видалення з потоків контенту з `--scrub-attachments`. |
| 🔍 **Текст, таблиці та RAG** | Витягування в порядку читання та порядку потоку контенту (`--order stream`), 5-стратегічне оцінюване розпізнавання таблиць, RAG-чанкінг із контекстом заголовків (`rupdf chunks`, а також `tsv`, `hocr`, `alto`, `exact-html`), триграмний і стійкий до OCR нечіткий пошук, а також витягування MathML/графіків/пар «ключ–значення» через `rupdf intel`. |
| 🏷️ **OCR і 21 формат штрихкодів** | Офлайн-вибірковий нейромережевий OCR на чистому Rust (`ocrs`/`rten` і Safetensors) зі створенням шарів пошуку `ocr.pdf`, а також кодування/декодування всіх 21 1D/2D-символогій ISO/IEC і SMPTE з автоматичним вирівнюванням нахилу й очищенням шуму. |
| 🧩 **Модульні крейти та SDK** | 7 адитивних Cargo-фіч у `rupdf` + компактний офісний крейт `ruoffice`, мультикомандна CLI (43 підкоманди), ізольований MCP-сервер з 11 інструментами (`rupdf-mcp`), а також прив'язки C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework і `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Незалежні бенчмарки

Незалежний аудит виміряв релізні бінарні файли 29 грудня 2026 р. (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, нестиснутий вивід 150 DPI, медіана з 3 прогонів, 2 прогони для довгих книг). Нижче наведено як **чистий час роботи** (без запуску), так і **один запуск на файл**. Ці файли були невідомими 28 грудня, а знайдені зауваження лягли в основу `v0.1.0-beta.2`, тож майбутні релізи оцінюватимуться на окремому свіжому корпусі. Див. [Benchmarks &amp; Verification](../benchmarks/index.md) для довірчих інтервалів, застережень і CI-порогів.

| Бенчмарк | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Інші рушії |
|---|---|---|---|---|
| **Візуальна точність** (572 PDF із GovDocs1 + SafeDocs, 1 031 сторінка, частка ізольованих відхилень, що менше, то краще) | **`0.21%`** (2/952 стор., **98.9%** збіг із MuPDF) | `0.41%` (4/965 стор.) | `0.21%` (2/967 стор.) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 стор.) |
| **Довгі книги** (12 &times; 100 сторінок = 1 200 сторінок, чиста робота) | `27.7 s` (нарівні) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Змішані файли, чиста робота** (40 файлів &le;8 стор., без старту) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Змішані файли, 1 старт/файл** (40 файлів &le;8 стор., зі стартом) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Час запуску** (порожня сторінка / пошук невбудованих шрифтів) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Багатопотоковість** (8 потоків, 300 сторінок, медіана з 3 запусків, лише CLI) | **`3.7 s`** (**у ~2.5&times; швидше** за MuPDF CLI) | `9.0 s` | Однопотоковий | В 1 потік `9.6 s` проти MuPDF CLI `13.0 s` (виклики бібліотеки MuPDF можуть розпаралелювати сторінки напряму) |
| **Пошкоджені PDF** (5 000 випадково зіпсованих файлів) | **`0` падінь / `0` зависань** (`4,330` відкрито, `670` відхилено) | `0` падінь (`2,919` відкрито) | `0` падінь (`2,892` відкрито, `1` &gt;15 s) | Poppler `1` падіння (`2` &gt;15 s), hayro `986` падінь. 37% із 260 файлів, відкритих лише в RuPDF, відрендерилися порожніми з попередженнями |
| **Пік ОЗП при DoS-рендерингу** (16 ворожих файлів) | **`532 MB`** | — | `5.1 GB` | Типове ОЗП на 40 файлах становить `31 MB` у RuPDF проти `24 MB` у MuPDF/PDFium і `20 MB` у Xpdf |
| **Повнота приховування (redaction)** (39 місць приховування, режим за замовчуванням) | **`36 / 39`** очищено *(без `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` за замовчуванням, `25 / 39` додатково. `beta.2` виправляє очищення `/AF` і додає перевірку після збереження |
| **Підробка підписів** (16 атак із модифікацією/підміною) | **`16 / 16`** виявлено | — | — | На рівні `pyHanko 0.38.2` (`21/21` дійсних + підроблених) |

---

<a id="download"></a><a id="install"></a>

## 📥 Завантаження та встановлення

Автоматизовані збірки GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) публікують перевірені артефакти й `SHA256SUMS.txt` для **`v0.1.0-beta.2`** на сторінці **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** після чистих димових тестів у Debian 12, Node 22, JVM 17 та Python:

| Платформа / Ціль | Формати пакетів (`v0.1.0-beta.2`) | Примітки |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` і `.zip`, окремий `RuPDF-Viewer-*.msi`/`.zip`, динамічний `rupdf-c-sdk-*.zip` і статичний `rupdf-c-static-*.zip` | Мультикомандний `rupdf.exe` + обгортка `rupdf-raster.cmd` + `rupdf-mcp.exe` із вбудованим `VERSIONINFO` і датою релізу. Включено шаблони Winget і Scoop |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, динамічний і статичний C/C++ SDK `.tar.gz` | Нативні збірки для Apple Silicon, Intel і Universal2. Шаблони Homebrew formula та cask у `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, статичний `musl`, `i686`, `armv7`) | CLI й окремий `rupdf-viewer` у `.tar.gz`, `.deb`, `.rpm`, динамічний і статичний C/C++ SDK `.tar.gz` | Настільні збірки націлені на `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) поряд зі статичними `musl`-збірками без залежностей. Включено шаблони AppImage і Flatpak |
| **Apple iOS та macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | Пакет SwiftPM (`Package.swift`, `RuPDF.xcframework` для iOS, Simulator, macOS, `opt-level = "s"`), обгортка Swift і приклад SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Містить усі 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + zero-copy `AndroidDrawDevice` + приклад Jetpack Compose |
| **Пакети для мов** | Python `pyrupdf` `cp39-abi3` wheels + чистий sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (автоматично розпаковує вбудовані JNI-бібліотеки) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Готові збірки для Linux/macOS/Windows. Перевіряйте кожне завантаження за `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

Під час бета-циклу крейти ще не опубліковано на crates.io, тож наразі підключайте зафіксований Git-тег релізу:

```toml
[dependencies]
# Повний рушій (стандартні фічі: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Мінімальна збірка лише для PDF (адитивні фічі, прибирайте зайве):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Компактний споріднений крейт лише для Office (без залежностей JS, OCR і штрихкодів):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Повний опис прапорців крос-компіляції, збірки під Android через `cargo-ndk` та шаблонів пакетних менеджерів у `packaging/` див. у [Посібнику зі встановлення](../getting-started/installation.md).

---

<a id="the-tour"></a>

## 🧭 Огляд можливостей

### 📄 Рендеринг, редагування та стандарти

- **Рендеринг класу C/C++ на безпечному Rust.** Фіксовано-точковий DDA-крок рядків сканування, неблокуюче кешування контурів шрифтів через `OnceLock`, L1-кеш гліфів на 2 048 слотів і прямий потоковий рендеринг сторінки (`PdfDocument::interpret_into`) підтримують високу швидкість. Конвеєр підтримує 8/16-бітний RGB, відтінки сірого, CMYK, ICC-кольоропробу, overprint, м'які маски та кольорові гліфи OpenType SVG/COLR.
- **Незмінне редагування PDF з історією знімків.** Створення, об'єднання, двостороннє комплектування, розділення, обрізання, розбиття на постери, лінеаризація (`clean -l`), сабсетинг шрифтів і зведення (`bake`) виконуються через незмінні знімки. Редагуйте віджети AcroForm, пакетно заповнюйте форми з CSV/JSON (`multifill`), обмінюйтесь FDF/XFDF та додавайте знімні теговані штампи, водяні знаки, колонтитули й нумерацію Бейтса.
- **Стандарти, електронні рахунки та криптографічні підписи.** Валідуйте й конвертуйте документи до PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) і PDF/X (`1a`/`3`/`4`), а також вбудовуйте XML-рахунки Factur-X, ZUGFeRD або XRechnung і портфелі `/Collection`. Накладайте чи перевіряйте підписи SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP та ISO/TS 32004 `/MAC`.

### 🔄 Універсальна конвертація, Office та EPS

- **Із 29+ вхідних форматів у 35+ вихідних.** Відкривайте документи з фіксованою й динамічною версткою, архіви, зображення та офісні файли через єдиний `Document` API. Зберігайте у PDF, EPS, SVG, PNG, JPEG, JP2, багатосторінковий TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX або EPUB, або обирайте готові пресети командою `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Обмежене читання й запис EPS.** `DocumentFormat::Eps` декодує ASCII-заголовки `%!PS-Adobe-` EPSF та бінарні DOS EPS в обмеженій підмножині PostScript (`copy` і лімітований потік керування з назвою непідтримуваного оператора). `OutputFormat::Eps` генерує чистий `%!PS-Adobe-3.0 EPSF-3.0` із точними `%%BoundingBox` та `%%HiResBoundingBox`.
- **Легкий крейт `ruoffice`, HTML `Story` і шаблони Mustache.** Обирайте `ruoffice`, коли потрібні лише DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX або застарілий Office без залежностей JS, OCR чи штрихкодів. Створюйте багатосторінкові PDF із HTML5/CSS/Taffy через `Story` або заповнюйте Mustache-шаблони HTML і Word `.docx` через `rupdf template`.

### 🔍 Витягування тексту, OCR і штрихкоди

- **Структурований текст із вибором порядку.** Витягуйте семантичний текст, стилі та точні чотирикутники символів у режимах `ReadingOrder::Automatic`, `Layout`, `Tags` або у вихідному порядку потоку контенту (`--order <auto|stream|layout|visual|tags>`). Версія `0.1.0-beta.2` додає збереження гліфів «пробіл + крапка», трекінг розрядки літер, об'єднання фрагментів на спільній базовій лінії та посторінковий вибір порядку звичайного тексту.
- **Таблиці, RAG-чанки та інтелектуальний аналіз документів.** Запускайте 5-стратегічне витягування таблиць (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) і RAG-чанкінг із контекстом заголовків (`rupdf chunks`, а також `tsv`, `hocr`, `alto`, `exact-html`). Додатково доступні постійний триграмний і OCR-нечіткий пошук (`rupdf grep`), а також витягування макета, таблиць із діаграм, пар «ключ–значення» й MathML (`rupdf intel`).
- **Офлайн-OCR на чистому Rust і 21 формат штрихкодів.** Перетворюйте скановані сторінки або растрові ділянки на PDF із текстовим шаром пошуку `ocr.pdf`, використовуючи локальні ваги `.rten` (`ocrs`/`rten`) або Safetensors без жодних автоматичних завантажень. Кодуйте й декодуйте всі 21 1D/2D-символогію ISO/IEC та SMPTE з автоматичним вирівнюванням нахилу (deskew) і фільтрацією шуму (despeckle).

### 🖥️ Настільний переглядач, WebViewer і MCP

- **Нативний настільний GPU-переглядач (`rupdf-viewer`).** Цей кросплатформний багатовкладковий переглядач на `wgpu`, `winit` і `AccessKit` пропонує обмежений LRU-кеш тайлів, темний режим зі збереженням фотографій, двоколірне тонування та Night Light. Він додає прямий і зворотний пошук SyncTeX, прогресивне HTTPS-завантаження діапазонів, інтерактивні параметри друку (`PrintOptions`), анотації, AcroForms і гнучкі JSON-комбінації клавіш.
- **Браузерний WebViewer без фреймворків (`apps/webviewer/`).** Готовий світлий/темний вебпереглядач на базі `@rupdf/wasm` і Web Worker `RenderPool` із drag-and-drop, мініатюрами, масштабуванням, підсвічуванням пошуку, копіюванням тексту, експортом PNG та панелями метаданих і змісту.
- **Ізольований MCP-сервер (`rupdf-mcp`) і мультикомандна CLI (`rupdf`).** Надавайте 11 інструментів роботи з документами через JSON-RPC 2.0 stdio у суворо канонізованих пісочницях `AllowedRoot`. Автоматизуйте робочі процеси через єдиний бінарник `rupdf` із 43 підкомандами, включно з `rupdf raster` та ізольованим JS-скриптингом `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Безпека та захист

Недовірені документи розглядаються як ворожий ввід на кожному рівні робочого простору.

- **Безпека на етапі компіляції та нуль C/C++-рушіїв.** Усі 20 крейтів робочого простору вимагають `#![forbid(unsafe_code)]` і `#![forbid(unsafe_op_in_unsafe_fn)]`, а `cargo deny` забороняє `cc`, `cmake` та `bindgen` для основного рушія, CLI, MCP-сервера і WebAssembly.
- **Жорсткі ліміти ресурсів, таймаути та суворі попередження.** `Limits` і `CancelToken` обмежують потоки, розміри й стиснення зображень до алокації, розгортання Form XObject, події, кількість символів, рекурсію та JS. CLI додає глобальний сторожовий таймаут `--timeout <secs>` і `--strict-warnings`, щоб порожні або пошкоджені сторінки, порожні файли `.xlsx`, прострочені сертифікати підпису та непідтримувані декодери (як-от AVIF) ніколи не проходили непоміченими.
- **Справжнє приховування даних і безпечне шифрування за замовчуванням.** `rupdf redact` переписує потоки контенту, очищує пікселі растру та нормалізує прямі й типографічні лапки й тире. Команда попереджає про `uninspected_attachments` (включно з файлами `/AF` документа і сторінок) і видаляє посилання на вкладення разом із потоками `/EF` за прапорця `--scrub-attachments`. Обов'язкове повторне сканування після збереження видаляє вихідний файл і завершує роботу з кодом `3`, якщо вцілів будь-який прихований термін. Передача `-U` або `-O` до `rupdf clean` без `-E` безпечно застосовує `aes-256` за замовчуванням (`aes-256-gcm` задокументовано як експериментальне розширення ISO/TS 32003 з обмеженою підтримкою сторонніх переглядачів).
- **Безперервний фазинг, навантажувальне тестування і повідомлення про вразливості.** Тринадцять цілей libFuzzer у `fuzz/fuzz_targets/`, CI-перевірка fuzz-smoke на 2 500 ітерацій, soak-перевірка на 1 000 документів і `0` падінь на 5 000 випадково пошкоджених PDF захищають безпеку парсерів. Докладніше див. [Модель безпеки та захисту](../reference/security-and-safety.md) або повідомляйте про вразливості конфіденційно через [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>20 крейтів робочого простору докладніше</b></summary>

<br>

Двадцять `#![forbid(unsafe_code)]` крейтів на чистому Rust (Edition 2024, MSRV 1.93) утворюють чистий, прозорий для аудиту робочий простір:

| Крейт | Призначення |
|---|---|
| `crates/rupdf` | Єдиний `Send + Sync` мультиформатний фасад (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, експорт, порівняння, валідація, reflow) із 7 адитивними фічами Cargo |
| `crates/ruoffice` | Компактний офісний фасад на чистому Rust (`OfficeDocument`, `OfficePage`, шаблони, опціональний `pdf-export`) без залежностей JS, OCR і штрихкодів |
| `crates/core` | Геометрія (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), архіви (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Потокові фільтри (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, предиктори), 15+ декодерів зображень, чистий Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Керування профілями ICC v2/v4, колірні простори Device/Calibrated/Lab/Indexed/Separation/DeviceN, кольоропроба, overprint |
| `crates/font` | Парсинг OpenType/TrueType/CFF/Type 1, шейпінг HarfRust, Adobe CJK CMaps, сабсетинг шрифтів, кольорові гліфи (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Ізольоване середовище JavaScript (`boa_engine`) з бюджетами кроків, пам'яті та рекурсії |
| `crates/display` | Незалежний від формату протокол `Device`, запис/відтворення `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Незалежний парсер PDF 1.0–2.0, відновлення XRef, незмінний `Edit`/`History`, інтерпретатор, AcroForms, redaction, підписи PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Пагінація HTML5/CSS/Taffy `Story` і `Book`, електронні книги (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office, фіксовані формати (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), шаблони, XFA |
| `crates/render` | Програмний растеризатор із точним покриттям площі, `Pixmap`, смугове потокове виведення, щільне кешування гліфів/контурів, розбиття на тайли |
| `crates/stext` | Витягування структурованого тексту (`TextPage`), відновлення порядку читання, 5-стратегічні таблиці, точний/regex/нечіткий пошук, триграмний `SearchIndex`, MathML |
| `crates/output` | 34 не-PDF генератори виводу (растр, багатосторінковий TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Кодер і декодер усіх 21 1D/2D-символогій на чистому Rust із вирівнюванням Радона та медіанним очищенням шуму |
| `crates/ocr` | Вибірковий OCR на чистому Rust (`ocrs`/`rten` + Safetensors), deskew/бінаризація, виводи `ocr.*` та інтелектуальний аналіз макета/діаграм/KV |
| `crates/cli` | Мультикомандна CLI `rupdf` з 43 підкомандами (включно з `rupdf raster` та JS-хостом `rupdf run`) і окремий бінарник `rupdf-raster` |
| `crates/viewer` | Кросплатформний настільний GPU-переглядач (`wgpu` + `winit` + `AccessKit`) із вкладками, темним режимом, SyncTeX, HTTPS-потоком і діалогом друку |
| `crates/mcp` | Сервер Model Context Protocol (MCP) JSON-RPC 2.0 stdio з 11 інструментами в пісочниці `AllowedRoot` |
| `crates/parity` | Диференційний паритетний стенд, прогін 1 017 PDF wild-corpus, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak і CI-бенчмарки |
| `crates/xtask` | Верифікація робочого простору, завантаження зовнішніх корпусів і завдання автоматизації |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI та SDK

### CLI (`rupdf` і `rupdf raster`)

```bash
# Перегляд метаданих і рендеринг сторінок 1-3 у 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Конвертація з пресетами (archive | print | web | rag | editable) або у/з EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Безпечне для сервера витягування тексту в порядку потоку з кооперативним таймаутом і суворими попередженнями
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Безповоротне приховування персональних даних + очищення вкладень (код виходу 3 при 0 збігів чи неперевірених файлах)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Смугова 600-DPI растеризація для друку через мультикомандний `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` і `ruoffice`)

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

Офіційний Python-пакет RuPDF називається **`pyrupdf`** (не `rupdf`, оскільки ця назва на PyPI належить іншому проєкту). Встановіть релізний wheel із GitHub Releases (або виконайте `pip install pyrupdf`, щойно запрацює публікація на PyPI):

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
<summary><b>Короткий довідник з усіх 6 мовних прив'язок і WebViewer</b></summary>

<br>

| Екосистема | Шлях і пакет | Швидка збірка / встановлення | Посібник |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, що звільняє GIL `abi3-py39`) | `pip install pyrupdf-*.whl` або `cd bindings/python && maturin develop --release` | [Довідник Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Довідник WASM і TS](../reference/wasm-typescript.md) |
| **Браузерний WebViewer** | `apps/webviewer/` (стартовий переглядач без фреймворків) | `cd apps/webviewer && npm install && npm start` | [Довідник WASM і TS](../reference/wasm-typescript.md) |
| **Apple iOS і macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + приклад SwiftUI) | Додайте розпакований `rupdf-*-apple-xcframework` як залежність Swift Package | [Java, Android та iOS](../reference/java-android.md) |
| **Android і JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | Додайте `rupdf-*-android.aar` у `app/libs/` або запустіть `cd bindings/java && ./gradlew test` | [Java, Android та iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Довідник C, C++ і C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Довідник C, C++ і C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Часті запитання (FAQ)

<details>
<summary><b>Чи лінкує RuPDF якісь бібліотеки на C або C++?</b></summary>
<br>
У ядрі рушія, CLI, MCP-сервері та збірках WebAssembly не компілюється і не лінкується жодна бібліотека на C чи C++. Під час кожного пушу CI запускає <code>cargo deny</code> із політикою <code>deny.toml</code>, що забороняє <code>cmake</code>, <code>bindgen</code> і <code>cc</code> для десктопних платформ і <code>wasm32-unknown-unknown</code>, дозволяючи один вузький виняток для віконної підсистеми Linux Wayland у <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Чи можна скоротити залежності за допомогою Cargo-фіч або <code>ruoffice</code>?</b></summary>
<br>
Так. Головний крейт <code>rupdf</code> надає сім адитивних прапорців (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), які всі увімкнено за замовчуванням і перевіряються в CI з <code>--no-default-features</code>. Підключайте безпосередньо компактний крейт <code>ruoffice</code> (з опціональним <code>pdf-export</code>), якщо вам потрібні лише офісні документи і шаблони без JS, OCR чи штрихкодів. Він охоплює DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX і застарілі DOC/XLS/PPT.
</details>

<details>
<summary><b>Як RuPDF порівнюється з MuPDF, PDFium і Poppler?</b></summary>
<br>
На 572 веб-PDF із GovDocs1 та SafeDocs (1 031 сторінка) RuPDF досяг частки ізольованих візуальних відхилень <code>0.21%</code> і <code>98.9%</code> збігу з MuPDF. Цей результат дорівнює PDFium та hayro і перевершує MuPDF 1.28.7 (<code>0.41%</code>) та Poppler (<code>1.54%</code>). На 12 книгах по 100 сторінок (чиста робота) RuPDF показав рівний час із MuPDF і PDFium (<code>27.7 s</code> проти <code>27.8 s</code> і <code>28.1 s</code>). На 40 змішаних файлах MuPDF і PDFium трохи випередили за чистою роботою (<code>11.0 s</code> і <code>10.7 s</code> проти <code>11.7 s</code> у RuPDF), натомість за часом на файл RuPDF випередив PDFium (<code>12.0 s</code> проти <code>13.4 s</code>). У 8 потоках RuPDF працював у ~2.5&times; швидше за MuPDF CLI (<code>3.7 s</code> проти <code>9.0 s</code>, лише CLI) і зафіксував <code>0</code> падінь на 5 000 пошкоджених PDF. Повні дані та застереження див. у <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Чи достатньо PDF/A-валідатора RuPDF для юридично значущої архівної сертифікації?</b></summary>
<br>
Самого лише його на сьогодні недостатньо. RuPDF перевіряє структурний синтаксис і правила PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) та PDF/UA, включно з типами значень властивостей XMP і видами RDF-контейнерів. CI постійно відстежує точність на всьому публічному корпусі <code>veraPDF</code>. За відсутності помилок він повідомляє <i>"no issues detected by RuPDF's built-in checks"</i>. Для юридично обов'язкової архівної відповідності запускайте зовнішній <a href="https://verapdf.org/"><code>veraPDF</code></a> разом із RuPDF.
</details>

<details>
<summary><b>Як RuPDF захищає сервери від шкідливих PDF і неповного приховування даних?</b></summary>
<br>
Усі 20 крейтів робочого простору забороняють <code>unsafe</code>-код і застосовують <code>Limits</code> разом із кооперативними бюджетами <code>CancelToken</code>. Вони обмежують кількість пікселів і коефіцієнт стиснення зображень до виділення пам'яті, розгортання Form XObject під час інтерпретації, події відтворення та символи на сторінку поряд із CLI-прапорцями <code>--timeout &lt;secs&gt;</code> і <code>--strict-warnings</code>. На 16 ворожих DoS-файлах пікове споживання ОЗП RuPDF при малюванні становило <code>532 MB</code> проти <code>5.1 GB</code> у PDFium. Для завдань приватності <code>rupdf redact</code> очистив <code>36/39</code> місць приховування у режимі за замовчуванням, видаляє вкладення <code>/AF</code> і <code>/EF</code> із <code>--scrub-attachments</code> та виконує обов'язкову перевірку після збереження. Якщо прихований термін зберігся, збігів не знайдено або залишилися неперевірені вкладення, команда завершується з кодом <code>3</code>.
</details>

<details>
<summary><b>Для яких платформ і мовних прив'язок доступні готові бінарні файли?</b></summary>
<br>
Кожен реліз на GitHub містить готові архіви та інсталятори CLI, MCP і Viewer для Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) і Linux (<code>glibc 2.35+</code> для <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> плюс статичний <code>musl</code>). Релізи також постачають динамічні та статичні C/C++ SDK, Python-колеса <code>pyrupdf</code> <code>cp39-abi3</code>, Android AAR для 4 ABI та Swift Package <code>RuPDF.xcframework</code> для Apple iOS/macOS. Завершують матрицю мульти-RID NuGet-пакет .NET 8, Java JAR з автоматичним витягуванням вбудованих нативних JNI-бібліотек й архів <code>@rupdf/wasm</code> для web/bundler/Node.
</details>

<details>
<summary><b>Під якою ліцензією поширюється RuPDF?</b></summary>
<br>
RuPDF поширюється під ліцензією <b>GNU Affero General Public License v3.0 або пізнішою (<code>AGPL-3.0-or-later</code>)</b>, що узгоджується з вбудованими шрифтами URW Base 35 (які мають стандартний виняток на вбудовування в PostScript/PDF). Усі сторонні Rust-залежності перевіряються за явним списком дозволених SPDX-ліцензій у <code>deny.toml</code> і задокументовані у <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Збірка власноруч

Потрібен Rust `1.93+` (канал `stable` у [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024). Компілятор C або C++ не потрібен для бібліотек Rust, CLI, MCP-сервера чи збірок WebAssembly. На настільному Linux під час компіляції `rupdf-viewer` встановіть системні заголовки віконної підсистеми (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Встановити мультикомандну CLI, настільний GPU-переглядач або ізольований MCP-сервер
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Повна перевірка робочого простору: форматування, clippy (-D warnings), тести, ліцензії/політики та документація
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Структура проєкту</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Конфігурація Cargo та псевдоніми
├── .github/
│   └── workflows/              # Конвеєри CI, документації GitHub Pages, wild-corpus (1 017 PDF), фазингу та релізу
├── apps/
│   └── webviewer/              # Інтерактивний браузерний WebViewer без фреймворків (@rupdf/wasm + RenderPool)
├── assets/                     # SVG-логотип Folded-Forge R та гайд айдентики
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + header-only C++20 RAII-обгортка (`rupdf.hpp`)
│   ├── csharp/                 # Прив'язка .NET 8 C# із підтримкою NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Пакет SwiftPM (`Package.swift`), обгортка Swift і приклад SwiftUI
│   ├── java/                   # JNI-прив'язка JVM 17+, 4-ABI Android AAR і приклад Jetpack Compose
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) і Web Worker `RenderPool`
├── crates/                     # 20 `#![forbid(unsafe_code)]` крейтів на чистому Rust
│   ├── barcode/                # 21 кодек 1D/2D-штрихкодів на чистому Rust + deskew/despeckle
│   ├── cli/                    # Мультикомандна CLI `rupdf` (43 підкоманди) + `rupdf-raster`
│   ├── codec/                  # Потокові фільтри, 15+ кодеків зображень, криптографія на чистому Rust
│   ├── color/                  # Керування кольором ICC v2/v4, кольороподіл CMYK/spot, overprint
│   ├── core/                   # Геометрія, ліміти, скасування, архіви, визначення 29+ форматів
│   ├── display/                # Незалежний від формату `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, шейпінг HarfRust, Adobe CMaps, сабсетинг
│   ├── js/                     # Ізольований рушій JavaScript із бюджетами (`boa_engine`)
│   ├── mcp/                    # Ізольований сервер Model Context Protocol JSON-RPC 2.0 (11 інструментів)
│   ├── ocr/                    # Чистий Rust `ocrs`/`rten` і Safetensors OCR + аналіз макета/діаграм/KV
│   ├── output/                 # 34 не-PDF генератори виводу (растр, TIFF, друк, EPS, SVG, Office, RAG)
│   ├── parity/                 # Диференційний паритет, wild-corpus, veraPDF і перевірки лінеаризації
│   ├── pdf/                    # Незалежний рушій PDF 1.0-2.0, редактор, redaction, підписи, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, електронні книги, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Програмний растеризатор із точним покриттям, `Pixmap`, смуги й тайли
│   ├── ruoffice/               # Компактний фасад Office на чистому Rust (`OfficeDocument`, шаблони, експорт PDF)
│   ├── rupdf/                  # Єдиний `Send + Sync` парасольковий фасад із 7 модульними Cargo-фічами
│   ├── stext/                  # Структурований текст, порядок читання, 5-стратегічні таблиці, триграмний/нечіткий пошук
│   ├── viewer/                 # Кросплатформний настільний переглядач на `wgpu` + `winit` + `AccessKit`
│   └── xtask/                  # Верифікація робочого простору й автоматизація зовнішніх корпусів
├── docs/
│   ├── images/                 # Адаптивні темні/світлі SVG-банери Folded-Forge для головної сторінки
│   └── ...                     # 25-сторінковий портал GitHub Pages / Material for MkDocs і локалізовані README
├── fuzz/                       # 13 ізольованих цілей libFuzzer
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Зафіксований SHA-256 маніфест зовнішнього корпусу паритету та фікстури
├── tools/                      # Допоміжні скрипти для диференційних оракулів
├── .readthedocs.yaml           # Опціональна конфігурація дзеркала Read the Docs v2
├── Cargo.toml                  # Маніфест робочого простору з 20 крейтів і лінти forbid(unsafe_code)
├── CONTRIBUTING.md             # Правила незалежної реалізації та чек-ліст PR
├── LICENSE                     # GNU Affero General Public License v3.0 або пізніша
├── SECURITY.md                 # Політика повідомлень про вразливості та підтримувані версії
├── THIRD_PARTY_NOTICES.md      # Повні відомості про залежності, шрифти, CMap і списки гліфів
├── deny.toml                   # Політика відсутності C/C++-збірок і список дозволених SPDX-ліцензій
├── mkdocs.yml                  # Конфігурація Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Зафіксований стабільний тулчейн Rust + компоненти rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Подяки та ліцензія

RuPDF є незалежною реалізацією. Контриб'ютори вивчають відкриті специфікації та наявні рушії без копіювання коду. Повні правила участі наведено в [`CONTRIBUTING.md`](../../CONTRIBUTING.md), політика повідомлень про вразливості міститься у [`SECURITY.md`](../../SECURITY.md), а відомості про сторонні крейти, шрифти, CMap і списки гліфів містяться у [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Повний портал документації користувача й API розміщено на **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (вихідні файли в [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** та **[fontique](https://github.com/linebender/parley)** забезпечують OpenType-шейпинг, декодування контурів і виявлення системних шрифтів на чистому Rust.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** та **[comrak](https://github.com/kivikakk/comrak)** відповідають за верстку HTML5, CSS Flexbox/Grid і CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** реалізують офлайн нейромережевий OCR на чистому Rust, а **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** забезпечують нативний GPU-перегляд і доступність для програм читання з екрана ОС.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` із Font Exception) та **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Ліцензовано за **GNU Affero General Public License v3.0 або пізнішою (`AGPL-3.0-or-later`)**. Повний текст див. у [`LICENSE`](../../LICENSE).
