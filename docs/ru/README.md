<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Язык:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Быстро. Безопасно. Чистый Rust.

**RuPDF читает, рендерит, редактирует, подписывает и обезличивает PDF-файлы.** Он также конвертирует офисные пакеты, электронные книги, векторную графику и изображения более чем в 35 форматов вывода. Все работает офлайн в одном движке на чистом Rust без зависимостей от C и C++, объединяя CLI, настольный просмотрщик, браузерный WebViewer, сервер MCP и шесть языковых привязок.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.5-168349?style=flat-square&logo=github&logoColor=white" alt="Релиз v0.1.0-beta.5"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android и WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Статус CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ входных и 35+ выходных форматов"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Документация"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Лицензия AGPL-3.0-or-later"></a>

<a href="#download">Скачать</a> · <a href="#quickstart">Быстрый старт</a> · <a href="#features">Возможности</a> · <a href="#independent-benchmarks">Бенчмарки</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Безопасность</a> · <a href="#build-it-yourself">Сборка</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.5-168349?style=for-the-badge&logo=github&logoColor=white" alt="Скачать v0.1.0-beta.5"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Читать документацию"></a>

</div>

---

> **Статус бета-версии (`v0.1.0-beta.5`):** Готова для оценки, рендеринга PDF, извлечения текста, проверяемого обезличивания и конвертации документов. Запись PDF/A и PDF/UA остается в активной бете, поэтому проверяйте важные архивные и доступные файлы внешним [`veraPDF`](https://verapdf.org/) (а для PDF/UA еще и экранным диктором или PAC). Изучите [Известные ограничения](../reference/known-limits.md), [Устранение неполадок](../guides/troubleshooting.md) и [`CHANGELOG.md`](../../CHANGELOG.md). Документация размещена на **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (зеркало на [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Предпросмотр нативного настольного GPU-просмотрщика RuPDF с научным PDF-документом и встроенной векторной диаграммой рассеяния" width="900"></a>
</p>
<p align="center"><em><strong>Нативный GPU-просмотрщик RuPDF (<code>rupdf-viewer</code>).</strong> Многовкладочный рендеринг, мгновенный поиск, управление цветом ICC, аннотации, AcroForms и обезличивание (<a href="../guides/viewer.md">Руководство просмотрщика</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Какой файл скачать?

Проверенные сборки **`v0.1.0-beta.5`** и `SHA256SUMS.txt` доступны в **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5)** (реестры crates.io, PyPI, npm, NuGet и Maven Central пока не активны в бета-период):

| Ваша задача | Выберите файл (`v0.1.0-beta.5`) | Что сделать дальше |
|---|---|---|
| **Настольный просмотрщик Windows** | `RuPDF-Viewer-v0.1.0-beta.5-windows-x64.msi` | Запустите установщик (также доступны `x86` и `arm64`) |
| **Командная строка Windows** | `rupdf-v0.1.0-beta.5-windows-x64.msi` | Запустите установщик, откройте терминал и выполните `rupdf --version` |
| **Настольный просмотрщик macOS** | `RuPDF-Viewer-v0.1.0-beta.5-macos-universal.dmg` | Откройте `.dmg` и перетащите `RuPDF Viewer` в Applications |
| **Командная строка macOS** | `rupdf-v0.1.0-beta.5-macos-universal.tar.gz` | Распакуйте и добавьте `rupdf` в `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.5_amd64.deb` | Выполните `sudo apt install ./rupdf_0.1.0.beta.5_amd64.deb` (также `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.5-1.x86_64.rpm` | Выполните `sudo dnf install ./rupdf-0.1.0.beta.5-1.x86_64.rpm` (также `aarch64`) |
| **Старые Linux / Alpine / контейнеры** | `rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` | Распакуйте и запускайте напрямую (без динамических библиотек) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b5-cp39-abi3-*.whl` для вашей ОС | Выполните `pip install --find-links . pyrupdf --pre` (**не** устанавливайте `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.5.nupkg` | Выполните `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.5.jar` | Добавьте в classpath (автоматически распаковывает и кэширует JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.5-android.aar` | Поместите в `app/libs/` (включает все 4 ABI) |
| **Apple iOS и macOS** | `rupdf-v0.1.0-beta.5-apple-xcframework.zip` | Распакуйте и подключите как локальную зависимость Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.5.tar.gz` | Распакуйте и выполните `npm install` для вложенного архива |

Для обновления Debian-пакета `.deb` с `v0.1.0-beta.2` один раз выполните `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb`. Метаданные пакета используют версию `0.1.0~beta.5`, чтобы финальный релиз `0.1.0` обновился без проблем. Полное [Руководство по установке](../getting-started/installation.md) описывает SDK для C/C++, фичи Cargo и шаблоны пакетных менеджеров.

<a id="quickstart"></a>

## ⚡ Быстрый старт за 3 команды

```bash
# Отрендерить страницы в PNG с разрешением 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Извлечь обычный текст в порядке чтения (передайте --keep-hyphens, чтобы сохранить переносы в конце строк)
rupdf draw -F txt -o report.txt report.pdf

# Необратимо удалить персональные данные и все вложения (проверяет вывод перед кодом 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Что входит в RuPDF

| Область | Основные возможности |
|---|---|
| 🖼️ **Рендеринг и просмотр** | Программный растеризатор на чистом Rust, управление цветом ICC v2/v4, надпечатка CMYK, полосовая потоковая растеризация 600+ DPI (`rupdf raster`), нативный GPU-просмотрщик (`rupdf-viewer`) и браузерный WebViewer без фреймворков (`apps/webviewer/`). |
| 🔄 **29+ входных и 35+ выходных форматов** | Открывает PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, старые DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` не поддерживается), OFD, комиксы и более 15 кодеков изображений. Экспортирует в PDF, EPS, SVG, изображения, потоки печати, Markdown, Office и EPUB с `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Редактирование, формы и подписи** | Редактирование неизменяемых снимков, сохраняющие теги `merge`/`split`/`resize`, AcroForms, `multifill`, XFDF/FDF, штампы и нумерация Бейтса, валидация и бета-запись PDF/A (`1b`–`4f`) и PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD и подписи SHA-256 PAdES / Ed25519. |
| 🔍 **Текст, таблицы, OCR и RAG** | Постраничное извлечение текста в порядке чтения (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), 5 стратегий распознавания таблиц, чанки RAG с учетом заголовков (`rupdf chunks`), триграммный и нечеткий поиск, офлайн-OCR на Rust (`ocrs`/`rten`) и 21 символика штрихкодов. |
| 🔐 **Настоящее обезличивание и защита** | Очистка потоков содержимого, пикселей, целей ссылок, потоковых полей форм, слоев OCG, меток страниц, метаданных JPEG и всех вложений с обязательной проверкой после сохранения по строкам, нестандартным PDF-именам и потокам. Глобальный `#![forbid(unsafe_code)]`, `--timeout` и `--strict-warnings`. |
| 🧩 **Модульные крейты, MCP и SDK** | Единый крейт `rupdf` (7 аддитивных фич Cargo), компактный офисный крейт `ruoffice`, CLI на 44 подкоманды (`rupdf`, вкл. `pdfua` и `raster`), изолированный MCP-сервер с 11 инструментами (`rupdf-mcp`), а также C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift и `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Независимые бенчмарки (`v0.1.0-beta.4`, 31 декабря 2026 года)

Независимый аудит протестировал опубликованные сборки **`v0.1.0-beta.4`** 31 декабря 2026 года (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, один поток для рендеринга, если не указано иное). Полные таблицы, конвертации и исправления `v0.1.0-beta.5` описаны в разделе [Бенчмарки и проверка](../benchmarks/index.md), а оговорки приведены в [Известных ограничениях](../reference/known-limits.md).

| Тест | RuPDF `beta.4` | MuPDF `1.28.7` | PDFium `162.0` | Примечания и обновления `v0.1.0-beta.5` |
|---|---|---|---|---|
| **Смешанные файлы** (40 новых / 40 известных, 1 запуск/файл) | **`8.6 s`** / **`10.7 s`** | `11.6 s` / `12.0 s` | `13.4 s` / `14.0 s` | #1 по общему времени во всех 8 колонках скорости. Чистая работа `8.4 s` / `10.5 s` (hayro `13.3 s` / `13.8 s`) |
| **Длинные документы** (10 новых / 12 известных, 1 запуск/файл) | **`22.0 s`** / **`25.0 s`** | `25.5 s` / `31.7 s` | `46.2 s` / `33.0 s` | Чистая работа `21.9 s` / `24.9 s` (hayro `33.1 s` / `40.4 s`). Сканы ~2&times; быстрее `beta.3` |
| **Многопоточность** (300 страниц, 8 потоков, CLI) | **`2.7 s`** | `12.8 s` | Один поток | В 1 потоке `8.3 s` против `13.5 s` у MuPDF. Пик RAM на 40 новых файлах снизился с `156 MB` до **`92 MB`** (`28 MB` типично) |
| **Скорость текста** (40 новых / 40 известных файлов) | **`0.89 s`** / **`0.90 s`** | `1.61 s` / `1.95 s` | `3.39 s` / `3.74 s` | Многопоточно по умолчанию. В 1 потоке `-T 1` `1.50 s` против `1.51 s` у MuPDF (в `beta.3` было `2.16 s`) |
| **Визуальная точность** (233 новых / 1,283 прежних) | **`0 / 404`** / `1 / 1,902` | `1 / 407` / `25 / 1,955` | `0 / 416` / `3 / 1,939` | `0` выбросов на новых файлах GovDocs1. Единственное прежнее отличие точно отрисовало жирный `Arial Black` |
| **Точность текста** (254 веб / 15 статей, слова и порядок) | `97.67%` / `93.57%` & `95.47%` / `96.51%` | `97.11%` / `97.93%` & `94.13%` / `98.17%` | `97.85%` / **`98.22%`** & `94.28%` / `98.06%` | Порядок в статьях вырос с `93.75%` до `96.51%`. `beta.5` добавляет `--keep-hyphens` (`V-19`) и веб-порядок по тегам (`U-10`) |
| **Поврежденные PDF** (3,800 новых битых файлов) | **`0` сбоев / `0` зависаний** (`3,339` открыто) | `0` сбоев (`2` &gt;15 s) | `0` сбоев (`1` &gt;15 s) | Открыто `88%` (hayro `708` сбоев, Poppler `1` сбой). `42%` файлов, открытых только RuPDF, отрисовались пустыми с предупреждениями |
| **Обезличивание и подписи** (63 тайника / 18 подписей) | **`0` утечек** (`54` чисто, `9` отказов), **`18/18`** подписей | — | — | Ноль утечек в 45 старых и 18 новых тайниках. CI `beta.5` подтверждает `0.0000%` разницы `clean -S` CFF в `mutool` и `pdftoppm` (`V-17`) |
| **Цвета печати** (500 патчей CMYK, CIE76) | ср. `4.0` (`beta.3` `2.8`) | ср. **`0.2`** | ср. `0.7` | Темный `K` ухудшился в `beta.4` (`V-18`). CI `beta.5` измеряет ср. **`1.418`** (`1.210` при `K=100%`) против `mutool` и `pdfium` |
| **PDF/A и PDF/UA** (полный набор `veraPDF`) | **`1,162/1,333`** PDF/A (`87%`), `140/240` PDF/UA | — | — | CI `beta.5` дает **`89.27%`** (`1,348 TP / 37 FP`, `0` FP по PDF/UA), **`37/37`** записи UA-1 и **`37/37`** UA-2, а также **`0.00`** MAE `DjVuLibre` |

---

<a id="cli-and-sdks"></a>

## 💻 Краткие примеры кода

### Rust (`rupdf` и `ruoffice`, Edition 2024, MSRV 1.93)

Во время бета-теста крейты еще не опубликованы на crates.io, поэтому подключайте их по зафиксированному Git-тегу релиза:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
# Минимальная сборка только для PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5", default-features = false, features = ["pdf"] }
# Компактный офисный крейт (без зависимостей JS, OCR и штрихкодов):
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

Официальный пакет называется **`pyrupdf`** (не `rupdf`, это имя занято сторонним проектом на PyPI). Установите скачанный wheel командой `pip install --find-links . pyrupdf --pre`:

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

### Все языковые привязки и руководства по миграции

| Экосистема | Быстрый старт | Документация |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Справочник Python](../reference/python.md) · [Переход с PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS и WebViewer** | `cd apps/webviewer && npm install && npm start` | [Справочник WASM и TS](../reference/wasm-typescript.md) |
| **C11 и C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Справочник C, C++ и C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Справочник C, C++ и C#](../reference/c-cpp-csharp.md) |
| **Java, Android и iOS** | `rupdf-java-0.1.0-beta.5.jar`, `rupdf-v0.1.0-beta.5-android.aar`, `RuPDF.xcframework` | [Java, Android и iOS](../reference/java-android.md) |
| **Миграция с других инструментов** | Сравнительные таблицы CLI и API | [Переход с MuPDF](../migration/from-mupdf.md) · [Переход с PDFium, Poppler и qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Безопасность и надежность

- **100 % безопасный движок на Rust.** Все 20 крейтов рабочего пространства включают `#![forbid(unsafe_code)]`, а `cargo deny` запрещает `cc`, `cmake` и `bindgen` для ядра, CLI, MCP и WebAssembly.
- **Ограниченные ресурсы и строгие предупреждения.** Жесткие `Limits`, лимиты плоских и вложенных (`1 000 000`) объектов Form XObject с защитой от усиленной рекурсии на `4 096`, флаги `--timeout <secs>`, `--max-form-expansions` и `--strict-warnings` защищают серверы от вредоносных файлов.
- **Проверяемое обезличивание и приватные отчеты.** `rupdf redact` очищает потоки содержимого, пиксели, цели ссылок, потоковые значения форм, имена OCG, метки страниц, метаданные JPEG и все вложения при `--scrub-attachments`. Перед возвратом `0` утилита повторно открывает файл и проверяет строки, нестандартные PDF-имена и потоки. Сообщайте об уязвимостях конфиденциально через [`SECURITY.md`](../../SECURITY.md) и изучите [Модель безопасности](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Сборка из исходников

Требуется Rust `1.93+` (канал `stable` в [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) без компиляторов C или C++ для основных библиотек, CLI, MCP и WebAssembly. Для сборки `rupdf-viewer` на Linux установите системные заголовочные файлы оконной подсистемы (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # многофункциональная CLI rupdf + rupdf-raster
cargo install --path crates/viewer  # настольный GPU-просмотрщик
cargo install --path crates/mcp     # изолированный MCP-сервер
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Документация, благодарности и лицензия

- **Документация:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (зеркало Read the Docs на **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, исходники в [`docs/index.md`](../index.md)).
- **Управление проектом:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) и [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Ключевые зависимости с открытым кодом:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts и skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs и rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) и [AccessKit](https://github.com/AccessKit/accesskit). Также используются шрифты URW Base 35 (`AGPL-3.0-or-later` с Font Exception), Adobe CMap Resources и Glyph List (3-Clause BSD).

Распространяется под лицензией **GNU Affero General Public License v3.0 или более поздней версии (`AGPL-3.0-or-later`)**. Полный текст доступен в [`LICENSE`](../../LICENSE).
