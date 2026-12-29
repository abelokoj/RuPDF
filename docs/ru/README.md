<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Язык:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Быстрый. Безопасный. Чистый Rust.

Независимый, на 100 % безопасный по памяти (`#![forbid(unsafe_code)]`) движок для работы с документами, созданный с нуля на чистом Rust без C/C++-зависимостей ядра. Он охватывает PDF, Office, электронные книги, EPS, SVG, OCR, штрихкоды, вымарывание данных (redaction), электронные подписи и RAG через модульные крейты `rupdf` и `ruoffice`. Рабочее пространство включает CLI из 43 подкоманд, нативный GPU-просмотрщик, браузерный WebViewer, изолированный MCP-сервер и шесть нативных языковых привязок.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Релиз v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android и WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Статус CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ входных и 35+ выходных форматов"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Документация"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Лицензия AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Зачем это нужно</a> · <a href="#overview">Обзор</a> · <a href="#independent-benchmarks">Бенчмарки</a> · <a href="#download">Скачать</a> · <a href="#the-tour">Возможности</a> · <a href="#security-and-safety">Безопасность</a> · <a href="#cli-and-sdks">CLI и SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Сборка</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Скачать v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Читать документацию"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Зачем это нужно

Недоверенные PDF-файлы, офисные документы, шрифты и встроенные изображения остаются одной из самых опасных поверхностей атаки в современном ПО. Тем не менее большинство конвейеров обработки документов до сих пор соединяют многолетние C- и C++-библиотеки для рендеринга с отдельными средами выполнения для конвертации Office и OCR. Они также опираются на хрупкие визуальные перекрытия вместо настоящего обезличивания (redaction) и потоковые блокировки контекста, мешающие многоядерным серверам и WebAssembly.

**RuPDF** предлагает чистый подход с нуля. Каждый парсер, кодек изображений, конвейер управления цветом ICC, движок OpenType-шейпинга, программный растеризатор, движок вёрстки Office и электронных книг, кодек штрихкодов, среда OCR и криптографический модуль подписи находятся внутри единого `#![forbid(unsafe_code)]` рабочего пространства на чистом Rust. Движок не имеет зависимостей на C/C++ и предоставляет неизменяемые снимки документов `Send + Sync`. Один движок лежит в основе мультикомандной CLI из 43 подкоманд, нативного GPU-просмотрщика, браузерного WebViewer, изолированного MCP-сервера, модульных Rust-крейтов (`rupdf` и `ruoffice`) и шести нативных языковых привязок.

> **Статус бета-версии (`v0.1.0-beta.2`):** Рендерер, восстановление повреждённых файлов, движок вымарывания (redaction) и модуль проверки подписей RuPDF прошли независимый аудит 28–29 декабря 2026 г. в сравнении с MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf и pyHanko. Публичные API и проверки соответствия PDF/A продолжают развиваться, а пакеты на crates.io, PyPI (`pyrupdf`), npm и NuGet ещё не опубликованы. Для юридически значимой архивной сертификации PDF/A запускайте внешний [`veraPDF`](https://verapdf.org/) совместно с RuPDF.

---

<a id="overview"></a>

## 🚀 Обзор

RuPDF объединяет документы с фиксированной вёрсткой, перекомпонуемые электронные книги, современные и устаревшие форматы Office, векторную графику и растровые изображения в едином потокобезопасном конвейере на чистом Rust. Всё работает полностью офлайн, без C/C++-компиляторов и скрытых сетевых запросов.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Безопасная скорость уровня C/C++</h3><p><b>0.21%</b> доля изолированных визуальных отклонений на 572 PDF, наравне с PDFium и hayro, при <b>0 сбоев</b> на 5 000 повреждённых файлов. Наравне с MuPDF и PDFium на 1 200 книжных страницах (<code>27.7 s</code>, чистая работа) и <b>в ~2.5&times; быстрее</b> MuPDF CLI в 8 потоков.</p></td>
<td width="33%" valign="top"><h3>🔐 Безопасность и настоящее вымарывание</h3><p>Глобальная политика <code>#![forbid(unsafe_code)]</code> и отсутствие C/C++-движков, лимиты времени интерпретации <code>Limits</code>/<code>--timeout</code>, очистка <b>36/39</b> мест по умолчанию (плюс очистка <code>/AF</code> и проверка после сохранения в <code>beta.2</code>) и выявление <b>16/16</b> атак с подделкой подписей.</p></td>
<td width="33%" valign="top"><h3>🖥️ Один движок повсюду</h3><p>Из <b>29+</b> входных в <b>35+</b> выходных форматов (PDF, Office, EPS, электронные книги, OCR, 21 штрихкод), модульный <code>rupdf</code> и компактный <code>ruoffice</code>, CLI с 43 подкомандами, настольный GPU-просмотрщик, браузерный WebViewer, MCP-сервер и 6 нативных SDK.</p></td>
</tr>
</table>

### ✨ Что входит в RuPDF

| Область | Ключевые возможности |
| :--- | :--- |
| 🖼️ **Рендеринг и просмотр** | Программный растеризатор с точным вычислением покрытия, управление цветом ICC v2/v4, CMYK и наложение плашечных красок (overprint), полосная потоковая отрисовка 600+ DPI (`rupdf raster`), нативный настольный GPU-просмотрщик на `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) и стартовый браузерный WebViewer (`apps/webviewer/`). |
| 🔄 **Универсальная конвертация** | **29+ входных форматов** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, классические DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, комиксы, 15+ графических кодеков) в **35+ выходных форматов** с пресетами одним флагом (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Редактирование, подписи и вымарывание** | Неизменяемые снимки `Edit`/`History`, AcroForms и XFDF/FDF/`multifill`, удаляемые штампы и сквозная нумерация Бейтса (Bates), подписи PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) и Ed25519, электронные счета Factur-X/ZUGFeRD и настоящее удаление данных из потоков контента с `--scrub-attachments`. |
| 🔍 **Текст, таблицы и RAG** | Извлечение в порядке чтения и порядке потока контента (`--order stream`), 5-стратегическое распознавание таблиц с оценкой качества, чанкинг для RAG с контекстом заголовков (`rupdf chunks`, а также `tsv`, `hocr`, `alto`, `exact-html`), триграммный и OCR-устойчивый нечёткий поиск, а также извлечение MathML/графиков/пар «ключ–значение» через `rupdf intel`. |
| 🏷️ **OCR и 21 формат штрихкодов** | Офлайн-выборочный нейросетевой OCR на чистом Rust (`ocrs`/`rten` и Safetensors) с созданием текстовых слоёв `ocr.pdf`, а также кодирование/декодирование всех 21 1D/2D-символогий ISO/IEC и SMPTE с автоматическим выравниванием наклона и удалением шума. |
| 🧩 **Модульные крейты и SDK** | 7 аддитивных Cargo-фич в `rupdf` + лёгкий офисный крейт `ruoffice`, мультикомандная CLI (43 подкоманды), изолированный MCP-сервер с 11 инструментами (`rupdf-mcp`), а также привязки C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework и `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Независимые бенчмарки

Независимый аудит измерил релизные бинарники 29 декабря 2026 г. (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, вывод 150 DPI без сжатия, медиана из 3 прогонов, 2 прогона для длинных книг). Ниже приведены как **чистое время работы** (без старта), так и **один запуск на файл**. Эти файлы были не видены 28 декабря, а найденные замечания легли в основу `v0.1.0-beta.2`, поэтому будущие релизы будут проверяться на отдельном свежем корпусе. См. [Benchmarks &amp; Verification](../benchmarks/index.md) для доверительных интервалов, оговорок и CI-порогов.

| Бенчмарк | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Другие движки |
|---|---|---|---|---|
| **Визуальная точность** (572 PDF из GovDocs1 + SafeDocs, 1 031 страница, доля изолированных отклонений, чем меньше, тем лучше) | **`0.21%`** (2/952 стр., **98.9%** совпадение с MuPDF) | `0.41%` (4/965 стр.) | `0.21%` (2/967 стр.) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 стр.) |
| **Объёмные книги** (12 &times; 100 страниц = 1 200 страниц, чистая работа) | `27.7 s` (наравне) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Смешанные файлы, чистая работа** (40 файлов &le;8 стр., без старта) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Смешанные файлы, 1 старт/файл** (40 файлов &le;8 стр., со стартом) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Время запуска** (пустая страница / поиск невстроенных шрифтов) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Многопоточность** (8 потоков, 300 страниц, медиана из 3 запусков, только CLI) | **`3.7 s`** (**в ~2.5&times; быстрее** MuPDF CLI) | `9.0 s` | Однопоточный | В 1 поток `9.6 s` против MuPDF CLI `13.0 s` (вызовы библиотеки MuPDF могут распараллеливать страницы напрямую) |
| **Повреждённые PDF** (5 000 случайно испорченных файлов) | **`0` падений / `0` зависаний** (`4,330` открыто, `670` отклонено) | `0` падений (`2,919` открыто) | `0` падений (`2,892` открыто, `1` &gt;15 s) | Poppler `1` падение (`2` &gt;15 s), hayro `986` падений. 37% из 260 файлов, открытых только в RuPDF, отрендерились пустыми с предупреждениями |
| **Пик ОЗУ при DoS-рендеринге** (16 вредоносных файлов) | **`532 MB`** | — | `5.1 GB` | Типичное ОЗУ на 40 файлах составляет `31 MB` у RuPDF против `24 MB` у MuPDF/PDFium и `20 MB` у Xpdf |
| **Полнота вымарывания (redaction)** (39 мест скрытия, режим по умолчанию) | **`36 / 39`** очищено *(без `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` по умолчанию, `25 / 39` дополнительно. `beta.2` исправляет очистку `/AF` и добавляет проверку после сохранения |
| **Подделка подписей** (16 атак с модификацией/подменой) | **`16 / 16`** выявлено | — | — | На уровне `pyHanko 0.38.2` (`21/21` валидных + поддельных) |

---

<a id="download"></a><a id="install"></a>

## 📥 Скачать и установить

Автоматизированные сборки GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) публикуют проверенные артефакты и `SHA256SUMS.txt` для **`v0.1.0-beta.2`** на странице **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** после чистых дымовых тестов в Debian 12, Node 22, JVM 17 и Python:

| Платформа / Цель | Форматы пакетов (`v0.1.0-beta.2`) | Примечания |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` и `.zip`, отдельный `RuPDF-Viewer-*.msi`/`.zip`, динамический `rupdf-c-sdk-*.zip` и статический `rupdf-c-static-*.zip` | Мультикомандный `rupdf.exe` + обёртка `rupdf-raster.cmd` + `rupdf-mcp.exe` со встроенным `VERSIONINFO` и датой релиза. Включены шаблоны Winget и Scoop |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, динамический и статический C/C++ SDK `.tar.gz` | Нативные сборки для Apple Silicon, Intel и Universal2. Шаблоны Homebrew formula и cask в `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, статический `musl`, `i686`, `armv7`) | CLI и отдельный `rupdf-viewer` в `.tar.gz`, `.deb`, `.rpm`, динамический и статический C/C++ SDK `.tar.gz` | Настольные сборки ориентированы на `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) наряду со статическими `musl`-сборками без зависимостей. Включены шаблоны AppImage и Flatpak |
| **Apple iOS и macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | Пакет SwiftPM (`Package.swift`, `RuPDF.xcframework` для iOS, Simulator, macOS, `opt-level = "s"`), обёртка Swift и пример на SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Включает все 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + zero-copy `AndroidDrawDevice` + пример на Jetpack Compose |
| **Пакеты для языков** | Python `pyrupdf` `cp39-abi3` wheels + чистый sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (автоматически распаковывает встроенные JNI-библиотеки) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Готовые сборки для Linux/macOS/Windows. Проверяйте каждый файл по `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

Во время бета-цикла крейты ещё не опубликованы на crates.io, поэтому пока подключайте зафиксированный Git-тег релиза:

```toml
[dependencies]
# Полный движок (фичи по умолчанию: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Минимальная сборка только для PDF (аддитивные фичи, отключайте ненужное):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Компактный родственный крейт только для Office (без зависимостей JS, OCR и штрихкодов):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Подробности о флагах кросс-компиляции, сборке под Android с `cargo-ndk` и шаблонах пакетных менеджеров в `packaging/` см. в полном [Руководстве по установке](../getting-started/installation.md).

---

<a id="the-tour"></a>

## 🧭 Обзор возможностей

### 📄 Рендеринг, редактирование и стандарты

- **Рендеринг уровня C/C++ на безопасном Rust.** Фиксированно-точечный DDA-шаг по строкам, неблокирующее кэширование контуров шрифтов через `OnceLock`, L1-кэш глифов на 2 048 слотов и прямая потоковая отрисовка страниц (`PdfDocument::interpret_into`) сохраняют высокую скорость. Конвейер поддерживает 8/16-битный RGB, оттенки серого, CMYK, ICC-цветопробу, overprint, мягкие маски и цветные глифы OpenType SVG/COLR.
- **Неизменяемое редактирование PDF с историей снимков.** Создание, объединение, двусторонняя подборка, разделение, обрезка, разбиение на постеры, линеаризация (`clean -l`), сабсеттинг шрифтов и сведение (`bake`) выполняются через неизменяемые снимки. Редактируйте виджеты AcroForm, заполняйте формы пакетом из CSV/JSON (`multifill`), обменивайтесь FDF/XFDF и добавляйте удаляемые размеченные штампы, водяные знаки, колонтитулы и нумерацию Бейтса.
- **Стандарты, электронные счета и криптографические подписи.** Валидируйте и преобразуйте файлы в сторону PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) и PDF/X (`1a`/`3`/`4`), а также встраивайте XML-счета Factur-X, ZUGFeRD или XRechnung и портфели `/Collection`. Создавайте и проверяйте подписи SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP и ISO/TS 32004 `/MAC`.

### 🔄 Универсальная конвертация, Office и EPS

- **Из 29+ входных форматов в 35+ выходных.** Открывайте форматы с фиксированной и перекомпонуемой вёрсткой, архивы, изображения и офисные документы через единый `Document` API. Сохраняйте в PDF, EPS, SVG, PNG, JPEG, JP2, многостраничный TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX или EPUB, либо выбирайте готовые профили через `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Ограниченное чтение и запись EPS.** `DocumentFormat::Eps` декодирует ASCII-заголовки `%!PS-Adobe-` EPSF и бинарные DOS EPS в ограниченном подмножестве PostScript (`copy` и лимитированный поток управления с именем неподдерживаемого оператора). `OutputFormat::Eps` формирует чистый `%!PS-Adobe-3.0 EPSF-3.0` с точными `%%BoundingBox` и `%%HiResBoundingBox`.
- **Лёгкий крейт `ruoffice`, HTML `Story` и шаблоны Mustache.** Подключайте `ruoffice`, если нужны только DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX или устаревший Office без зависимостей JS, OCR и штрихкодов. Создавайте многостраничные PDF из HTML5/CSS/Taffy через `Story` либо заполняйте HTML- и Word-шаблоны `.docx` в формате Mustache командой `rupdf template`.

### 🔍 Извлечение текста, OCR и штрихкоды

- **Структурированный текст с управляемым порядком.** Извлекайте семантический текст, стили и точные четырёхугольники символов в режимах `ReadingOrder::Automatic`, `Layout`, `Tags` или в исходном порядке потока контента (`--order <auto|stream|layout|visual|tags>`). Версия `0.1.0-beta.2` добавляет сохранение глифов «пробел + точка», трекинг разрядки букв, объединение фрагментов на общей базовой линии и постраничный выбор порядка обычного текста.
- **Таблицы, чанки для RAG и интеллектуальный анализ документов.** Запускайте 5-стратегическое извлечение таблиц (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) и RAG-чанкинг с контекстом заголовков (`rupdf chunks`, а также `tsv`, `hocr`, `alto`, `exact-html`). Дополнительно доступны постоянный триграммный и OCR-нечёткий поиск (`rupdf grep`), а также извлечение структуры, таблиц из диаграмм, пар «ключ–значение» и MathML (`rupdf intel`).
- **Офлайн-OCR на чистом Rust и 21 формат штрихкодов.** Превращайте отсканированные страницы или растровые области в PDF с текстовым слоем `ocr.pdf` при помощи локальных весов `.rten` (`ocrs`/`rten`) или Safetensors без скрытых загрузок из сети. Кодируйте и декодируйте все 21 1D/2D-символогию ISO/IEC и SMPTE с автоматической коррекцией наклона (deskew) и подавлением точечного шума (despeckle).

### 🖥️ Настольный просмотрщик, WebViewer и MCP

- **Нативный настольный GPU-просмотрщик (`rupdf-viewer`).** Этот кроссплатформенный многовкладочный просмотрщик на `wgpu`, `winit` и `AccessKit` включает ограниченный LRU-кэш тайлов, тёмную тему с сохранением фотографий, двухцветное тонирование и режим Night Light. Он добавляет прямой и обратный поиск SyncTeX, прогрессивную загрузку по HTTPS Range, интерактивные параметры печати (`PrintOptions`), аннотации, AcroForms и настраиваемые JSON-раскладки клавиш.
- **Браузерный WebViewer без фреймворков (`apps/webviewer/`).** Готовый к встраиванию светлый/тёмный просмотрщик на базе `@rupdf/wasm` и Web Worker `RenderPool` с поддержкой drag-and-drop, миниатюр, масштабирования, подсветки поиска, копирования текста, экспорта в PNG и панелей метаданных и оглавления.
- **Изолированный MCP-сервер (`rupdf-mcp`) и мультикомандная CLI (`rupdf`).** Предоставляйте 11 инструментов работы с документами по протоколу JSON-RPC 2.0 stdio в строго канонизированных песочницах `AllowedRoot`. Автоматизируйте конвейеры через единый бинарник `rupdf` с 43 подкомандами, включая `rupdf raster` и изолированное выполнение JS-скриптов `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Безопасность и надёжность

Любой недоверенный документ рассматривается как враждебный ввод на каждом уровне рабочего пространства.

- **Безопасность на этапе компиляции и отказ от C/C++-движков.** Все 20 крейтов рабочего пространства требуют `#![forbid(unsafe_code)]` и `#![forbid(unsafe_op_in_unsafe_fn)]`, а `cargo deny` запрещает `cc`, `cmake` и `bindgen` для ядра, CLI, MCP-сервера и WebAssembly.
- **Жёсткие лимиты ресурсов, таймауты и строгие предупреждения.** `Limits` и `CancelToken` ограничивают потоки, размеры и сжатие изображений до аллокации, раскрытия Form XObject, события, число символов, рекурсию и JS. В CLI добавлены глобальный сторожевой таймер `--timeout <secs>` и флаг `--strict-warnings`, не позволяющие пустым или повреждённым страницам, пустым файлам `.xlsx`, просроченным сертификатам подписи и неподдерживаемым кодекам (например, AVIF) проходить незамеченными.
- **Настоящее вымарывание и безопасное шифрование по умолчанию.** `rupdf redact` переписывает потоки контента, очищает пиксели растров и нормализует прямые и типографские кавычки и тире. Команда предупреждает о `uninspected_attachments` (включая файлы `/AF` на уровне документа и страниц) и удаляет ссылки на вложения вместе с потоками `/EF` при флаге `--scrub-attachments`. Обязательное повторное сканирование после сохранения удаляет выходной файл и завершает процесс с кодом `3`, если хотя бы один удаляемый термин уцелел. Указание `-U` или `-O` в `rupdf clean` без `-E` автоматически включает безопасный `aes-256` (`aes-256-gcm` задокументирован как экспериментальное расширение ISO/TS 32003 с ограниченной поддержкой сторонних просмотрщиков).
- **Непрерывный фаззинг, нагрузочное тестирование и сообщения об уязвимостях.** Тринадцать целей libFuzzer в `fuzz/fuzz_targets/`, CI-проверка fuzz-smoke на 2 500 итераций, soak-тест на 1 000 документов и `0` падений на 5 000 случайно повреждённых PDF защищают безопасность парсеров. Подробнее см. в документе [Модель безопасности и надёжности](../reference/security-and-safety.md) или сообщайте об уязвимостях приватно через [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>20 крейтов рабочего пространства в деталях</b></summary>

<br>

Двадцать `#![forbid(unsafe_code)]` крейтов на чистом Rust (Edition 2024, MSRV 1.93) образуют единое, легко аудируемое рабочее пространство:

| Крейт | Назначение |
|---|---|
| `crates/rupdf` | Единый `Send + Sync` мультиформатный фасад (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, экспорт, сравнение, валидация, reflow) с 7 аддитивными фичами Cargo |
| `crates/ruoffice` | Компактный офисный фасад на чистом Rust (`OfficeDocument`, `OfficePage`, шаблоны, опциональный `pdf-export`) без зависимостей JS, OCR и штрихкодов |
| `crates/core` | Геометрия (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), архивы (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Потоковые фильтры (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, предикторы), 15+ декодеров изображений, чистый Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Управление профилями ICC v2/v4, цветовые пространства Device/Calibrated/Lab/Indexed/Separation/DeviceN, цветопроба, overprint |
| `crates/font` | Парсинг OpenType/TrueType/CFF/Type 1, шейпинг HarfRust, CJK-карты Adobe CMap, сабсеттинг шрифтов, цветные глифы (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Изолированная среда JavaScript (`boa_engine`) с учётом шагов, памяти и глубины рекурсии |
| `crates/display` | Независимый от формата протокол `Device`, запись/воспроизведение `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Независимый парсер PDF 1.0–2.0, ремонт XRef, неизменяемый `Edit`/`History`, интерпретатор, AcroForms, redaction, подписи PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Пагинация HTML5/CSS/Taffy `Story` и `Book`, электронные книги (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office, фиксированные форматы (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), шаблоны, XFA |
| `crates/render` | Программный растеризатор с точным покрытием площади, `Pixmap`, полосный потоковый вывод, плотное кэширование глифов/контуров, разбиение на тайлы |
| `crates/stext` | Извлечение структурированного текста (`TextPage`), восстановление порядка чтения, 5-стратегические таблицы, точный/regex/нечёткий поиск, триграммный `SearchIndex`, MathML |
| `crates/output` | 34 не-PDF генератора вывода (растр, многостраничный TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Кодер и декодер всех 21 1D/2D-символогий на чистом Rust с выравниванием Радона и медианной очисткой от шума |
| `crates/ocr` | Выборочный OCR на чистом Rust (`ocrs`/`rten` + Safetensors), deskew/бинаризация, выводы `ocr.*` и анализ макета/графиков/KV |
| `crates/cli` | Мультикомандная CLI `rupdf` с 43 подкомандами (включая `rupdf raster` и JS-хост `rupdf run`) и отдельный бинарник `rupdf-raster` |
| `crates/viewer` | Кроссплатформенный настольный GPU-просмотрщик (`wgpu` + `winit` + `AccessKit`) со вкладками, тёмной темой, SyncTeX, HTTPS-потоком и диалогом печати |
| `crates/mcp` | Сервер Model Context Protocol (MCP) JSON-RPC 2.0 stdio с 11 инструментами в песочнице `AllowedRoot` |
| `crates/parity` | Дифференциальное тестирование паритета, прогон 1 017 PDF wild-corpus, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak и CI-бенчмарки |
| `crates/xtask` | Проверка рабочего пространства, загрузка внешних корпусов и задачи автоматизации |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI и SDK

### CLI (`rupdf` и `rupdf raster`)

```bash
# Просмотр метаданных и рендеринг страниц 1-3 в 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Конвертация с пресетами (archive | print | web | rag | editable) либо в/из EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Серверобезопасное извлечение текста в порядке потока с кооперативным таймаутом и строгими предупреждениями
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Безвозвратное вымарывание ПДн + очистка вложений (код выхода 3 при 0 совпадений или непроверенных файлах)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Полосная 600-DPI растеризация для печати через мультикомандный `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` и `ruoffice`)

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

Официальный Python-пакет RuPDF называется **`pyrupdf`** (не `rupdf`, поскольку это имя на PyPI принадлежит другому проекту). Установите готовый wheel из GitHub Releases (или выполните `pip install pyrupdf`, когда откроется публикация на PyPI):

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
<summary><b>Краткий справочник по всем 6 языковым привязкам и WebViewer</b></summary>

<br>

| Экосистема | Путь и пакет | Быстрая сборка / установка | Руководство |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, освобождающий GIL `abi3-py39`) | `pip install pyrupdf-*.whl` или `cd bindings/python && maturin develop --release` | [Справочник Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Справочник WASM и TS](../reference/wasm-typescript.md) |
| **Браузерный WebViewer** | `apps/webviewer/` (стартовый просмотрщик без фреймворков) | `cd apps/webviewer && npm install && npm start` | [Справочник WASM и TS](../reference/wasm-typescript.md) |
| **Apple iOS и macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + пример SwiftUI) | Подключите распакованный `rupdf-*-apple-xcframework` как зависимость Swift Package | [Java, Android и iOS](../reference/java-android.md) |
| **Android и JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | Поместите `rupdf-*-android.aar` в `app/libs/` или выполните `cd bindings/java && ./gradlew test` | [Java, Android и iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Справочник C, C++ и C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Справочник C, C++ и C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Частые вопросы (FAQ)

<details>
<summary><b>Линкует ли RuPDF какие-либо библиотеки на C или C++?</b></summary>
<br>
В ядре движка, CLI, MCP-сервере и сборках WebAssembly ни одна C- или C++-библиотека не компилируется и не линкуется. На каждом коммите CI запускает <code>cargo deny</code> с политикой <code>deny.toml</code>, запрещающей <code>cmake</code>, <code>bindgen</code> и <code>cc</code> для настольных платформ и <code>wasm32-unknown-unknown</code>, допуская одно узкое исключение для оконной подсистемы Linux Wayland в <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Можно ли сократить зависимости через Cargo-фичи или <code>ruoffice</code>?</b></summary>
<br>
Да. Верхнеуровневый крейт <code>rupdf</code> предоставляет семь аддитивных флагов (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), все из которых включены по умолчанию и проверяются в CI с <code>--no-default-features</code>. Подключайте напрямую компактный крейт <code>ruoffice</code> (с опциональной фичей <code>pdf-export</code>), если вам нужны только офисные документы и шаблоны без JS, OCR и штрихкодов. Он охватывает DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX и устаревшие DOC/XLS/PPT.
</details>

<details>
<summary><b>Как RuPDF выглядит в сравнении с MuPDF, PDFium и Poppler?</b></summary>
<br>
На 572 веб-PDF из GovDocs1 и SafeDocs (1 031 страница) RuPDF показал долю изолированных визуальных отклонений <code>0.21%</code> и <code>98.9%</code> совпадения с MuPDF. Этот результат равен PDFium и hayro, опережая MuPDF 1.28.7 (<code>0.41%</code>) и Poppler (<code>1.54%</code>). На 12 книгах по 100 страниц (чистая работа) RuPDF шёл вровень с MuPDF и PDFium (<code>27.7 s</code> против <code>27.8 s</code> и <code>28.1 s</code>). На 40 смешанных файлах MuPDF и PDFium немного впереди по чистой работе (<code>11.0 s</code> и <code>10.7 s</code> против <code>11.7 s</code> у RuPDF), тогда как по времени на файл RuPDF опережает PDFium (<code>12.0 s</code> против <code>13.4 s</code>). В 8 потоков RuPDF работал в ~2.5&times; быстрее MuPDF CLI (<code>3.7 s</code> против <code>9.0 s</code>, только CLI) и не дал ни одного падения (<code>0</code>) на 5 000 повреждённых PDF. Полные данные и оговорки см. в <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Достаточно ли PDF/A-валидатора RuPDF для юридически значимой архивной сертификации?</b></summary>
<br>
Самого по себе на данный момент недостаточно. RuPDF проверяет структурный синтаксис и правила PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) и PDF/UA, включая типы значений свойств XMP и виды RDF-контейнеров. CI непрерывно отслеживает точность на всём публичном корпусе <code>veraPDF</code>. При отсутствии ошибок валидатор сообщает <i>"no issues detected by RuPDF's built-in checks"</i>. Для юридически обязывающей архивной сертификации запускайте внешний <a href="https://verapdf.org/"><code>veraPDF</code></a> вместе с RuPDF.
</details>

<details>
<summary><b>Как RuPDF защищает серверы от вредоносных PDF и неполного вымарывания?</b></summary>
<br>
Все 20 крейтов рабочего пространства запрещают <code>unsafe</code>-код и применяют <code>Limits</code> вместе с кооперативными бюджетами <code>CancelToken</code>. Они ограничивают число пикселей и степень сжатия изображений до выделения памяти, раскрытие Form XObject при интерпретации, события отрисовки и число символов на страницу наряду с CLI-флагами <code>--timeout &lt;secs&gt;</code> и <code>--strict-warnings</code>. На 16 вредоносных DoS-файлах пиковое потребление памяти RuPDF при отрисовке составило <code>532 MB</code> против <code>5.1 GB</code> у PDFium. Для задач приватности <code>rupdf redact</code> очистил <code>36/39</code> мест скрытия данных в режиме по умолчанию, удаляет вложения <code>/AF</code> и <code>/EF</code> с <code>--scrub-attachments</code> и выполняет обязательную проверку файла после сохранения. Если уцелел удаляемый термин, не найдено совпадений или остались непроверенные вложения, команда завершается с кодом <code>3</code>.
</details>

<details>
<summary><b>Для каких платформ и языковых привязок доступны готовые бинарники?</b></summary>
<br>
Каждый релиз на GitHub включает готовые архивы и установщики CLI, MCP и Viewer для Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) и Linux (<code>glibc 2.35+</code> для <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> плюс статический <code>musl</code>). Релизы также поставляют динамические и статические C/C++ SDK, Python-колеса <code>pyrupdf</code> <code>cp39-abi3</code>, Android AAR для 4 ABI и пакет Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package. Завершают матрицу мульти-RID NuGet-пакет для .NET 8, Java JAR с автоматическим извлечением встроенных нативных JNI-библиотек и архив <code>@rupdf/wasm</code> для web/bundler/Node.
</details>

<details>
<summary><b>Под какой лицензией распространяется RuPDF?</b></summary>
<br>
RuPDF распространяется под лицензией <b>GNU Affero General Public License v3.0 или более поздней (<code>AGPL-3.0-or-later</code>)</b>, согласованной со встроенными шрифтами URW Base 35 (с их стандартным исключением на встраивание в PostScript/PDF). Все сторонние Rust-зависимости проверяются по явному белому списку SPDX в <code>deny.toml</code> и перечислены в <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Сборка из исходников

Требуется Rust `1.93+` (канал `stable` в [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024). Компилятор C или C++ не требуется ни для библиотек Rust, ни для CLI, MCP-сервера или сборок WebAssembly. На настольном Linux при сборке `rupdf-viewer` установите системные заголовочные файлы оконной подсистемы (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Установка мультикомандной CLI, настольного GPU-просмотрщика или изолированного MCP-сервера
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Полная проверка рабочего пространства: форматирование, clippy (-D warnings), тесты, лицензии/политики и документация
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Структура проекта</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Конфигурация Cargo и алиасы
├── .github/
│   └── workflows/              # Пайплайны CI, документации GitHub Pages, wild-corpus (1 017 PDF), фаззинга и релиза
├── apps/
│   └── webviewer/              # Интерактивный браузерный WebViewer без фреймворков (@rupdf/wasm + RenderPool)
├── assets/                     # SVG-логотип Folded-Forge R и фирменный стиль
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + header-only C++20 RAII-обёртка (`rupdf.hpp`)
│   ├── csharp/                 # Привязка .NET 8 C# с поддержкой NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Пакет SwiftPM (`Package.swift`), обёртка Swift и пример SwiftUI
│   ├── java/                   # JNI-привязка JVM 17+, 4-ABI Android AAR и пример Jetpack Compose
│   ├── python/                 # Pure-Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) и Web Worker `RenderPool`
├── crates/                     # 20 `#![forbid(unsafe_code)]` крейтов на чистом Rust
│   ├── barcode/                # 21 кодек 1D/2D-штрихкодов на чистом Rust + deskew/despeckle
│   ├── cli/                    # Мультикомандная CLI `rupdf` (43 подкоманды) + `rupdf-raster`
│   ├── codec/                  # Потоковые фильтры, 15+ кодеков изображений, криптография на чистом Rust
│   ├── color/                  # Управление цветом ICC v2/v4, цветоделение CMYK/spot, overprint
│   ├── core/                   # Геометрия, лимиты, отмена, архивы, определение 29+ форматов
│   ├── display/                # Независимый от формата `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, шейпинг HarfRust, Adobe CMaps, сабсеттинг
│   ├── js/                     # Изолированный движок JavaScript с бюджетами (`boa_engine`)
│   ├── mcp/                    # Изолированный сервер Model Context Protocol JSON-RPC 2.0 (11 инструментов)
│   ├── ocr/                    # Чистый Rust `ocrs`/`rten` и Safetensors OCR + анализ макета/графиков/KV
│   ├── output/                 # 34 не-PDF генератора вывода (растр, TIFF, печать, EPS, SVG, Office, RAG)
│   ├── parity/                 # Дифференциальный паритет, wild-corpus, veraPDF и проверки линеаризации
│   ├── pdf/                    # Независимый движок PDF 1.0-2.0, редактор, redaction, подписи, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, электронные книги, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Программный растеризатор с точным покрытием, `Pixmap`, полосы и тайлы
│   ├── ruoffice/               # Компактный фасад Office на чистом Rust (`OfficeDocument`, шаблоны, экспорт PDF)
│   ├── rupdf/                  # Единый `Send + Sync` зонтичный фасад с 7 модульными Cargo-фичами
│   ├── stext/                  # Структурированный текст, порядок чтения, 5-стратегические таблицы, триграммный/нечёткий поиск
│   ├── viewer/                 # Кроссплатформенный настольный просмотрщик на `wgpu` + `winit` + `AccessKit`
│   └── xtask/                  # Верификация рабочего пространства и автоматизация внешних корпусов
├── docs/
│   ├── images/                 # Адаптивные тёмные/светлые SVG-баннеры Folded-Forge для главной страницы
│   └── ...                     # 25-страничный портал GitHub Pages / Material for MkDocs и локализованные README
├── fuzz/                       # 13 изолированных целей libFuzzer
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Зафиксированный SHA-256 манифест внешнего корпуса паритета и фикстуры
├── tools/                      # Вспомогательные скрипты для дифференциальных оракулов
├── .readthedocs.yaml           # Опциональная конфигурация зеркала Read the Docs v2
├── Cargo.toml                  # Манифест рабочего пространства из 20 крейтов и линты forbid(unsafe_code)
├── CONTRIBUTING.md             # Правила независимой реализации и чек-лист для PR
├── LICENSE                     # GNU Affero General Public License v3.0 или более поздняя
├── SECURITY.md                 # Политика сообщений об уязвимостях и поддерживаемые версии
├── THIRD_PARTY_NOTICES.md      # Полные сведения о зависимостях, шрифтах, CMap и списках глифов
├── deny.toml                   # Политика отсутствия C/C++-сборок и белый список лицензий SPDX
├── mkdocs.yml                  # Конфигурация Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Зафиксированный стабильный тулчейн Rust + компоненты rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Благодарности и лицензия

RuPDF является независимой реализацией. Участники изучают открытые спецификации и существующие движки, не копируя чужой код. Полные правила участия приведены в [`CONTRIBUTING.md`](../../CONTRIBUTING.md), политика сообщений об уязвимостях находится в [`SECURITY.md`](../../SECURITY.md), а сведения о сторонних крейтах, шрифтах, CMap и списках глифов находятся в [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Полный портал пользовательской и API-документации размещён по адресу **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (исходные файлы в [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** и **[fontique](https://github.com/linebender/parley)** обеспечивают OpenType-шейпинг, декодирование контуров и обнаружение системных шрифтов на чистом Rust.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** и **[comrak](https://github.com/kivikakk/comrak)** отвечают за вёрстку HTML5, CSS Flexbox/Grid и CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** реализуют офлайн нейросетевой OCR на чистом Rust, а **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** обеспечивают нативный GPU-просмотр и доступность для программ чтения с экрана ОС.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` с Font Exception) и **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Распространяется под лицензией **GNU Affero General Public License v3.0 или более поздней (`AGPL-3.0-or-later`)**. Полный текст см. в [`LICENSE`](../../LICENSE).
