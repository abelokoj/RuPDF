<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Мова:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Швидкий. Безпечний. Чистий Rust.

Незалежний, на 100 % безпечний щодо пам'яті (`#![forbid(unsafe_code)]`) рушій для документів, створений з нуля на чистому Rust без жодних C/C++-залежностей ядра. Він охоплює PDF, Office, електронні книги, EPS, SVG, OCR, штрихкоди, приховування даних (redaction), електронний підпис та RAG через модульні крейти `rupdf` і `ruoffice`. Робочий простір включає CLI з 43 підкомандами, нативний GPU-переглядач, браузерний WebViewer, ізольований MCP-сервер і шість нативних мовних прив'язок.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="Реліз v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android та WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Статус CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ вхідних і 35+ вихідних форматів"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Ліцензія AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Навіщо це створено</a> · <a href="#overview">Огляд</a> · <a href="#independent-benchmarks">Бенчмарки</a> · <a href="#download">Завантажити</a> · <a href="#the-tour">Огляд можливостей</a> · <a href="#security-and-safety">Безпека</a> · <a href="#cli-and-sdks">CLI та SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Збірка</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="Завантажити v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Читати документацію"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Навіщо це створено

Недовірені PDF-файли, офісні документи, шрифти та вбудовані зображення залишаються однією з найнебезпечніших поверхонь атаки для парсерів у сучасному програмному забезпеченні. Попри це, більшість конвеєрів обробки документів досі поєднують десятирічні бібліотеки на C та C++ для рендерингу з окремими середовищами виконання для конвертації Office та OCR. Вони також покладаються на крихкі візуальні накладання замість справжнього редагування з приховуванням (redaction) і блокування контексту на потік, які заважають багатоядерним серверам і WebAssembly.

**RuPDF** обирає шлях з чистого аркуша. Кожен парсер, кодек зображень, конвеєр керування кольором ICC, шейпер OpenType, програмний растеризатор, рушій верстки Office та електронних книг, кодек штрихкодів, середовище OCR і криптографічний модуль підпису розміщені в єдиному `#![forbid(unsafe_code)]` робочому просторі на чистому Rust. Рушій не має жодних залежностей на C/C++ і надає незмінні знімки документів `Send + Sync`. Один рушій живить мультикомандну CLI з 43 підкомандами, нативний GPU-переглядач, браузерний WebViewer, ізольований MCP-сервер, модульні Rust-крейти (`rupdf` і `ruoffice`) та шість нативних мовних прив'язок.

> **Статус бета-версії (`v0.1.0-beta.1`):** Рендерер, відновлення пошкоджених файлів, рушій приховування даних (redaction) і перевірку підписів RuPDF незалежно протестовано в порівнянні з MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf і pyHanko. Публічні API та перевірки відповідності PDF/A ще вдосконалюються. Для юридично значущої архівної сертифікації PDF/A запускайте зовнішній [`veraPDF`](https://verapdf.org/) разом із RuPDF.

---

<a id="overview"></a>

## 🚀 Огляд

RuPDF об'єднує документи з фіксованою версткою, перекомпоновувані електронні книги, сучасні й застарілі офісні формати, векторну графіку та растрові зображення за єдиним потокобезпечним конвеєром на чистому Rust. Усе працює повністю офлайн, без компіляторів C/C++ і без прихованих мережевих запитів.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Безпечна швидкість класу C/C++</h3><p><b>0.21%</b> частка ізольованих візуальних відхилень на 572 нових PDF, на рівні PDFium та hayro, і <b>0 збоїв</b> на 3 000 пошкоджених файлів. Посідає <b>#1</b> на 1 200 сторінках книг (<code>21.2 s</code>, без часу запуску) та працює <b>у 2.55&times; швидше</b> за MuPDF CLI у 8 потоків.</p></td>
<td width="33%" valign="top"><h3>🔐 Безпека і справжнє приховування</h3><p>Політика <code>#![forbid(unsafe_code)]</code> на рівні всього робочого простору й нуль C/C++-рушіїв, жорсткі обмеження <code>Limits</code>/<code>--timeout</code>, очищення <b>36/39</b> місць приховування даних (із <code>--scrub-attachments</code>) та виявлення <b>16/16</b> атак підробки підписів.</p></td>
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
| 🧩 **Модульні крейти та SDK** | 7 адитивних Cargo-фіч у `rupdf` + компактний офісний крейт `ruoffice`, мультикомандна CLI (43 підкоманди), ізольований MCP-сервер з 11 інструментами (`rupdf-mcp`), а також прив'язки C11, C++20, .NET 8, Python (`abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework і `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Незалежні бенчмарки

Усі бенчмарки виконано на **реальних раніше не бачених PDF-файлах**, які ніколи не використовувалися під час розробки RuPDF (28 грудня 2026 р., AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, нестиснутий вивід 150 DPI). **Час запуску процесу виключено**, щоб чесно порівнювати сталу пропускну здатність бібліотек. Повну методологію, довірчі інтервали, застереження та набори регресійних CI-тестів див. у [Benchmarks &amp; Verification](../benchmarks/index.md).

| Бенчмарк | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | Інші рушії |
|---|---|---|---|---|
| **Візуальна точність** (572 нові PDF із GovDocs1 + SafeDocs, 1 031 сторінка, частка ізольованих відхилень, що менше, то краще) | **`0.21%`** (2 стор., **98.9%** збіг із MuPDF) | `0.42%` (4 стор.) | `0.21%` (2 стор.) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (15 стор.) |
| **Довгі книги** (12 &times; 100 сторінок = 1 200 сторінок, без старту) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **Змішані файли** (40 файлів &le;8 стор., без старту) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`. У 3&ndash;7&times; швидше за Ghostscript/pdf.js/PDFBox |
| **Багатопотоковість** (8 потоків, 300 сторінок, зі стартом) | **`3.1 s`** (**у 2.55&times; швидше** за MuPDF CLI) | `7.9 s` | Однопотоковий | RuPDF 1 потік `9.3 s` проти MuPDF 1 потік `11.8 s` |
| **Пошкоджені PDF** (3 000 випадково зіпсованих файлів) | **`0` падінь / `0` зависань** (`2,585` відкрито, `415` відхилено) | `0` падінь (`1,748` відкрито) | `0` падінь (`1,746` відкрито) | Poppler `1` падіння, hayro `612` падінь |
| **Пік ОЗП при DoS-рендерингу** (16 ворожих файлів) | **`532 MB`** | — | `5.1 GB` | Типовий ОЗП на 40 файлах: RuPDF `32 MB` проти PDFBox `247 MB`, pdf.js `514 MB` |
| **Повнота приховування (redaction)** (39 місць приховування) | **`36 / 39`** очищено | — | — | PyMuPDF `19 / 39` за замовчуванням, `25 / 39` додаткове очищення |
| **Підробка підписів** (16 атак із модифікацією/підміною) | **`16 / 16`** виявлено | — | — | На рівні `pyHanko 0.38.2` (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 Завантаження та встановлення

Автоматизовані збірки GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) публікують 74 перевірені артефакти (73 пакети + `SHA256SUMS.txt`) для **`v0.1.0-beta.1`** на сторінці **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**:

| Платформа / Ціль | Формати пакетів (`v0.1.0-beta.1`) | Примітки |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` і `.zip`, окремий `RuPDF-Viewer-*.msi`/`.zip`, динамічний `rupdf-c-sdk-*.zip` і статичний `rupdf-c-static-*.zip` | Мультикомандний `rupdf.exe` + обгортка `rupdf-raster.cmd` + `rupdf-mcp.exe`. Включено шаблони Winget (`packaging/winget/`) та Scoop (`packaging/scoop/`) |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, динамічний і статичний C/C++ SDK `.tar.gz` | Нативні збірки для Apple Silicon, Intel і Universal2. Шаблони Homebrew formula та cask у `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, статичний `musl`, `i686`, `armv7`) | CLI й окремий `rupdf-viewer` у `.tar.gz`, `.deb`, `.rpm`, динамічний і статичний C/C++ SDK `.tar.gz` | Статичні musl-бінарники не потребують зовнішніх бібліотек. Шаблони AppImage і Flatpak у `packaging/linux/` |
| **Apple iOS та macOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | Пакет SwiftPM (`Package.swift`, `RuPDF.xcframework` для iOS, Simulator, macOS, `opt-level = "s"`), обгортка Swift і приклад SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | Містить усі 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + zero-copy `AndroidDrawDevice` + приклад Jetpack Compose |
| **Пакети для мов** | Python `cp39-abi3` wheels + sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` + чистий `-sources.jar` + JNI-бандл, `rupdf-wasm-*.tar.gz` | Готові збірки для Linux/macOS/Windows. Перевіряйте кожне завантаження за `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

```toml
[dependencies]
# Повний рушій (стандартні фічі: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# Мінімальна збірка лише для PDF (адитивні фічі, прибирайте зайве):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# Компактний споріднений крейт лише для Office (без залежностей JS, OCR і штрихкодів):
# ruoffice = "0.1"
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
- **Нативне читання й запис EPS.** `DocumentFormat::Eps` декодує ASCII-заголовки `%!PS-Adobe-` EPSF та бінарні DOS EPS за допомогою обмеженого парсера графічної підмножини PostScript на чистому Rust, тоді як `OutputFormat::Eps` генерує чистий `%!PS-Adobe-3.0 EPSF-3.0` із точними `%%BoundingBox` та `%%HiResBoundingBox`.
- **Легкий крейт `ruoffice`, HTML `Story` і шаблони Mustache.** Обирайте `ruoffice`, коли потрібні лише DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX або застарілий Office без залежностей JS, OCR чи штрихкодів. Створюйте багатосторінкові PDF із HTML5/CSS/Taffy через `Story` або заповнюйте Mustache-шаблони HTML і Word `.docx` через `rupdf template`.

### 🔍 Витягування тексту, OCR і штрихкоди

- **Структурований текст із вибором порядку.** Витягуйте семантичний текст, стилі та точні чотирикутники символів у режимах `ReadingOrder::Automatic`, `Layout`, `Tags` або у вихідному порядку потоку контенту (`--order <auto|stream|layout|visual|tags>`). Крапкові заповнювачі (відточини) та номери сторінок зберігаються за замовчуванням, доки вилучення колонтитулів не запитано явно.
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
- **Жорсткі ліміти ресурсів, таймаути та суворі попередження.** `Limits` і `CancelToken` обмежують декодовані потоки, розміри та коефіцієнт стиснення зображень ще до виділення пам'яті, вкладене розгортання Form XObject, кількість символів, глибину рекурсії та виконання JS. CLI додає глобальний сторожовий таймаут `--timeout <secs>` і `--strict-warnings`, щоб порожні або пошкоджені сторінки та непідтримувані декодери (як-от AVIF) ніколи не проходили непоміченими.
- **Справжнє приховування даних і безпечне шифрування за замовчуванням.** `rupdf redact` переписує потоки контенту, очищує пікселі растру та нормалізує прямі й типографічні лапки й тире. Команда попереджає про `uninspected_attachments`, підтримує `--scrub-attachments` і повертає код завершення `3` при нульовій кількості збігів або неперевірених вкладеннях. Передача `-U` або `-O` до `rupdf clean` без `-E` безпечно застосовує `aes-256` за замовчуванням (`aes-256-gcm` задокументовано як експериментальне розширення ISO/TS 32003 з обмеженою підтримкою сторонніх переглядачів).
- **Безперервний фазинг і навантажувальне тестування.** 13 цілей libFuzzer у `fuzz/fuzz_targets/`, CI-перевірка fuzz-smoke на 2 500 ітерацій, soak-перевірка на 1 000 документів і `0` падінь на 3 000 випадково пошкоджених PDF. Докладніше див. [Модель безпеки та захисту](../reference/security-and-safety.md).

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
<summary><b>Короткий довідник з усіх 6 мовних прив'язок і WebViewer</b></summary>

<br>

| Екосистема | Шлях і пакет | Швидка збірка / встановлення | Посібник |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, що звільняє GIL `abi3-py39`) | `pip install rupdf-*.whl` або `cd bindings/python && maturin develop --release` | [Довідник Python](../reference/python.md) |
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
На 572 раніше не бачених веб-PDF із GovDocs1 та SafeDocs (1 031 сторінка) RuPDF досяг частки ізольованих візуальних відхилень <code>0.21%</code> і <code>98.9%</code> збігу з MuPDF. Цей результат дорівнює PDFium та hayro і перевершує MuPDF 1.28.7 (<code>0.42%</code>) та Poppler (<code>1.55%</code>). Без часу запуску процесу RuPDF посів 1-ше місце на 12 книгах по 100 сторінок (<code>21.2 s</code> проти MuPDF <code>21.5 s</code> та PDFium <code>23.8 s</code>). На 40 змішаних файлах він впорався за <code>12.4 s</code>, залишаючись у межах ~10% від MuPDF і PDFium. У 8 потоках він працював у 2.55&times; швидше за MuPDF CLI (<code>3.1 s</code> проти <code>7.9 s</code>) і зафіксував <code>0</code> падінь на 3 000 пошкоджених PDF. Повні дані та застереження див. у <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Чи достатньо PDF/A-валідатора RuPDF для юридично значущої архівної сертифікації?</b></summary>
<br>
Самого лише його на сьогодні недостатньо. Валідатор RuPDF перевіряє структурний синтаксис і основні правила ISO 19005/14289, зокрема схеми й властивості XMP, <code>pdfaid</code>, <code>Interpolate</code>, ключі анотацій <code>/F</code> і <code>/AP</code>, <code>/CIDSet</code>, передавальні функції, прозорість та перекодування LZW у Flate. За відсутності помилок він повідомляє <i>"no issues detected by RuPDF's built-in checks"</i>. Для юридично обов'язкової архівної відповідності запускайте зовнішній <a href="https://verapdf.org/"><code>veraPDF</code></a> разом із RuPDF.
</details>

<details>
<summary><b>Як RuPDF захищає сервери від шкідливих PDF і неповного приховування даних?</b></summary>
<br>
Усі 20 крейтів робочого простору забороняють <code>unsafe</code>-код і застосовують <code>Limits</code> разом із кооперативними бюджетами <code>CancelToken</code>. Вони обмежують кількість пікселів і коефіцієнт стиснення зображень до виділення пам'яті, вкладені Form XObject та символи на сторінку поряд із CLI-прапорцями <code>--timeout &lt;secs&gt;</code> і <code>--strict-warnings</code>. На 16 ворожих DoS-файлах пікове споживання ОЗП RuPDF при малюванні становило <code>532 MB</code> проти <code>5.1 GB</code> у PDFium. Для завдань приватності <code>rupdf redact</code> очищує <code>36/39</code> місць приховування, підтримує <code>--scrub-attachments</code> і нормалізує типографічні лапки й тире. Крім того, команда повертає код виходу <code>3</code>, якщо збігів не знайдено або залишилися неперевірені вкладення.
</details>

<details>
<summary><b>Для яких платформ і мовних прив'язок доступні готові бінарні файли?</b></summary>
<br>
Кожен реліз на GitHub містить готові архіви та інсталятори CLI, MCP і Viewer для Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) і Linux (<code>x86_64</code>, <code>aarch64</code>, статичний <code>musl</code>, <code>i686</code>, <code>armv7</code>). Релізи також постачають динамічні та статичні C/C++ SDK, Python-колеса <code>cp39-abi3</code>, Android AAR для 4 ABI та Swift Package <code>RuPDF.xcframework</code> для Apple iOS/macOS. Завершують матрицю мульти-RID NuGet-пакет .NET 8, Java JAR із мультиплатформними нативними JNI-бібліотеками й архів <code>@rupdf/wasm</code> для web/bundler/Node.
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
│   └── workflows/              # Конвеєри CI, wild-corpus (1 017 PDF), фазингу та релізу з 27 завдань
├── apps/
│   └── webviewer/              # Інтерактивний браузерний WebViewer без фреймворків (@rupdf/wasm + RenderPool)
├── assets/                     # SVG-логотип Folded-Forge R та гайд айдентики
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + header-only C++20 RAII-обгортка (`rupdf.hpp`)
│   ├── csharp/                 # Прив'язка .NET 8 C# із підтримкою NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Пакет SwiftPM (`Package.swift`), обгортка Swift і приклад SwiftUI
│   ├── java/                   # JNI-прив'язка JVM 17+, 4-ABI Android AAR і приклад Jetpack Compose
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3 wheel (`rupdf`)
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
│   └── ...                     # 25-сторінковий портал Read the Docs / Material for MkDocs і локалізовані README
├── fuzz/                       # 13 ізольованих цілей libFuzzer
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Зафіксований SHA-256 маніфест зовнішнього корпусу паритету та фікстури
├── tools/                      # Допоміжні скрипти для диференційних оракулів
├── .readthedocs.yaml           # Конфігурація Read the Docs v2
├── Cargo.toml                  # Маніфест робочого простору з 20 крейтів і лінти forbid(unsafe_code)
├── CONTRIBUTING.md             # Правила незалежної реалізації та чек-ліст PR
├── LICENSE                     # GNU Affero General Public License v3.0 або пізніша
├── THIRD_PARTY_NOTICES.md      # Повні відомості про залежності, шрифти, CMap і списки гліфів
├── deny.toml                   # Політика відсутності C/C++-збірок і список дозволених SPDX-ліцензій
├── mkdocs.yml                  # Конфігурація Material for MkDocs (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # Зафіксований стабільний тулчейн Rust + компоненти rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Подяки та ліцензія

RuPDF є незалежною реалізацією. Контриб'ютори вивчають відкриті специфікації та наявні рушії без копіювання коду. Повні правила участі наведено в [`CONTRIBUTING.md`](../../CONTRIBUTING.md), а вичерпні відомості про сторонні крейти, шрифти, CMap і списки гліфів містяться у [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Повний портал документації користувача й API розміщено на **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (вихідні файли в [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** та **[fontique](https://github.com/linebender/parley)** забезпечують OpenType-шейпінг, декодування контурів і виявлення системних шрифтів на чистому Rust.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** та **[comrak](https://github.com/kivikakk/comrak)** відповідають за верстку HTML5, CSS Flexbox/Grid і CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** реалізують офлайн нейромережевий OCR на чистому Rust, а **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** забезпечують нативний GPU-перегляд і доступність для програм читання з екрана ОС.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` із Font Exception) та **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Ліцензовано за **GNU Affero General Public License v3.0 або пізнішою (`AGPL-3.0-or-later`)**. Повний текст див. у [`LICENSE`](../../LICENSE).
