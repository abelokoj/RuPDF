<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Мова:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Швидко. Безпечно. Чистий Rust.

**RuPDF читає, рендерить, редагує, підписує та знеособлює PDF-файли.** Він також конвертує офісні пакети, електронні книги, векторну графіку й зображення у понад 35 вихідних форматів. Усе працює офлайн в одному рушії на чистому Rust без залежностей від C чи C++ у CLI, настільному переглядачі, браузерному WebViewer, сервері MCP і шести мовних прив'язках.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="Реліз v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android та WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Статус CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ вхідних і 35+ вихідних форматів"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Документація"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Ліцензія AGPL-3.0-or-later"></a>

<a href="#download">Завантажити</a> · <a href="#quickstart">Швидкий старт</a> · <a href="#features">Можливості</a> · <a href="#independent-benchmarks">Бенчмарки</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Безпека</a> · <a href="#build-it-yourself">Збірка</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="Завантажити v0.1.0-beta.4"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Читати документацію"></a>

</div>

---

> **Статус бета-версії (`v0.1.0-beta.4`):** Готова для оцінки, рендерингу, конвертації, вилучення тексту та перевірюваних конвеєрів. Для юридично обов'язкової архівної сертифікації PDF/A запускайте зовнішній [`veraPDF`](https://verapdf.org/) поряд із RuPDF. Прочитайте [Відомі обмеження](../reference/known-limits.md), [Усунення несправностей](../guides/troubleshooting.md) і [`CHANGELOG.md`](../../CHANGELOG.md). Документація доступна на **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (дзеркало на [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Який файл завантажити?

Перевірені бінарні файли **`v0.1.0-beta.4`** і `SHA256SUMS.txt` доступні в **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** (реєстри crates.io, PyPI, npm, NuGet та Maven Central поки не активні під час бета-тесту):

| Ваша мета | Оберіть цей файл (`v0.1.0-beta.4`) | Наступний крок |
|---|---|---|
| **Настільний переглядач Windows** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | Запустіть інсталятор (також доступні `x86` і `arm64`) |
| **Командний рядок Windows** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | Запустіть інсталятор, відкрийте термінал і виконайте `rupdf --version` |
| **Настільний переглядач macOS** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | Відкрийте `.dmg` і перетягніть `RuPDF Viewer` до Applications |
| **Командний рядок macOS** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | Розпакуйте й додайте `rupdf` у `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | Виконайте `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` (також `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | Виконайте `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` (також `aarch64`) |
| **Старі Linux / Alpine / контейнери** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | Розпакуйте та запускайте напряму (без динамічних бібліотек) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b4-cp39-abi3-*.whl` для вашої ОС | Виконайте `pip install --find-links . pyrupdf --pre` (**не** встановлюйте `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | Виконайте `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | Додайте до classpath (автоматично розпаковує й кешує бібліотеки JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | Помістіть у `app/libs/` (містить усі 4 ABI) |
| **Apple iOS та macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | Розпакуйте й підключіть як локальну залежність Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | Розпакуйте та виконайте `npm install` для вкладеного архіву |

Оновлення Debian-пакета `.deb` із `v0.1.0-beta.2` потребує одноразового запуску `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb`. Метадані пакета містять версію `0.1.0~beta.4`, щоб фінальний реліз `0.1.0` оновився без проблем. Повний [Посібник зі встановлення](../getting-started/installation.md) містить C/C++ SDK, фічі Cargo та шаблони пакетних менеджерів.

<a id="quickstart"></a>

## ⚡ Швидкий старт за 3 команди

```bash
# Відрендерити сторінки у PNG із роздільністю 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Вилучити звичайний текст або Markdown у порядку читання
rupdf draw -F txt -o report.txt report.pdf

# Незворотно видалити персональні дані та всі вкладення (перевіряє вихід перед кодом 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Що входить до RuPDF

<p align="center"><a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Попередній перегляд настільного GPU-переглядача RuPDF із науковим PDF-документом і вбудованою векторною діаграмою розсіювання" width="880"></a></p>

| Напрямок | Основні можливості |
|---|---|
| 🖼️ **Рендеринг і перегляд** | Програмний растеризатор на чистому Rust, керування кольором ICC v2/v4, наддрук CMYK, смуговий потоковий рендеринг 600+ DPI (`rupdf raster`), нативний GPU-переглядач (`rupdf-viewer`) і браузерний WebViewer без фреймворків (`apps/webviewer/`). |
| 🔄 **29+ вхідних у 35+ вихідних** | Відкриває PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, старі DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, комікси та понад 15 кодеків зображень. Експортує у PDF, EPS, SVG, зображення, потоки друку, Markdown, Office чи EPUB із `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Редагування, форми та підписи** | Редагування незмінних знімків, AcroForms, `multifill` із CSV/JSON, XFDF/FDF, знімні штампи та нумерація Бейтса, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, рахунки Factur-X/ZUGFeRD і підписи SHA-256 PAdES / Ed25519. |
| 🔍 **Текст, таблиці, OCR і RAG** | Посторінкове вилучення тексту в порядку читання (`--order <auto\|stream\|layout\|visual\|tags>`), 5 стратегій виявлення таблиць, чанки RAG з урахуванням заголовків (`rupdf chunks`), триграмний і нечіткий пошук, офлайн-OCR на Rust (`ocrs`/`rten`) та 21 символіка штрихкодів. |
| 🔐 **Справжнє знеособлення та захист** | Очищення потоків вмісту, пікселів, цілей посилань, потокових полів форм, шарів OCG, міток сторінок, метаданих JPEG і всіх вкладень з обов'язковою перевіркою після збереження за рядками, нестандартними PDF-іменами та потоками. Глобальний `#![forbid(unsafe_code)]`, `--timeout` і `--strict-warnings`. |
| 🧩 **Модульні крейти, MCP та SDK** | Єдиний крейт `rupdf` (7 адитивних фіч Cargo), компактний офісний крейт `ruoffice`, CLI на 43 підкоманди, ізольований сервер MCP з 11 інструментами (`rupdf-mcp`), а також C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift і `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Незалежні бенчмарки (`v0.1.0-beta.3`, 30 грудня 2026 року)

Незалежний аудит протестував опубліковані бінарні файли **`v0.1.0-beta.3`** 30 грудня 2026 року (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI без стиснення, один потік, якщо не вказано інше). Довірчі інтервали, повні таблиці та зміни продуктивності `v0.1.0-beta.4` наведено в розділі [Бенчмарки та перевірка](../benchmarks/index.md), а застереження у [Відомих обмеженнях](../reference/known-limits.md).

| Тест | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | Примітки та оновлення `v0.1.0-beta.4` |
|---|---|---|---|---|
| **Візуальна точність** (1 509 файлів, 2 252 перевірки) | **`0 / 2 252` (`0,00%`)** | `24 / 2 303` | `3 / 2 294` | `0 / 355` на 226 нових файлах GovDocs1 (1-ше місце нарівні з Xpdf, без втрат проти `beta.2`) |
| **Довгі книги** (12 відомих / 10 нових, 1 запуск/файл) | **`19,1 с`** / **`14,5 с`** | `21,8 с` / `22,4 с` | `22,8 с` / `19,6 с` | Найменший підсумок (hayro `32,8 с` / `26,1 с`). Чиста робота `18,9 с` / `14,2 с` |
| **Змішані файли** (40 відомих / 40 нових, 1 запуск/файл) | **`9,8 с`** / **`9,4 с`** | `10,1 с` / `10,2 с` | `11,4 с` / `10,2 с` | У чистій роботі PDFium `8,9 с` / `7,7 с`, RuPDF `9,3 с` / `8,5 с`, MuPDF `9,9 с` / `10,0 с`. `beta.4` підключає паковані 1-бітні скани (`U-08`) та швидкі шляхи `1:1` і векторів |
| **Багатопотоковість** (300 сторінок, 8 потоків, CLI) | **`2,63 с`** | `8,89 с` | Один потік | В 1 потоці `7,15 с` проти `10,2 с` у MuPDF. `beta.4` додає динамічний work-stealing і смугову багатопотоковість для однієї сторінки |
| **Швидкість тексту** (40 відомих / 40 нових файлів) | `2,39 с` / `2,86 с` | `2,19 с` / **`1,80 с`** | `4,06 с` / `3,73 с` | `beta.3` запитував системні шрифти в текстових командах (`U-07`). `beta.4` вмикає `skip_system_fonts`, `skip_images_and_clips` і псевдоніми Base 35 |
| **Повнота веб-тексту** (254 файли, слова / порядок) | **`97,98%`** / `93,58%` | `97,11%` / `97,93%` | `97,85%` / **`98,22%`** | `--order stream` набрав `95,86%` (`beta.4` уточнює порядок колонок і рядків та з'єднання переносів, `U-10`) |
| **Пошкоджені PDF** (4 400 нових зіпсованих файлів) | **`0` збоїв / `0` зависань** (`3 835` відкрито) | `0` збоїв (`1` >15 с) | `0` збоїв (`2` >15 с) | hayro `805` збоїв, Poppler `10` >15 с. `39%` файлів, відкритих лише RuPDF, відмалювалися порожніми з попередженням |
| **Кольори друку** (500 патчів CMYK, CIE76) | сер. `2,8` | сер. **`0,2`** | сер. `0,7` | Покращення з `5,8` у `beta.2` (Poppler `5,0`). `beta.4` переходить на 4D LUT CMYK для крейдованого паперу з ціллю `< 1,0` |
| **PDF/A та PDF/UA** (повний набір `veraPDF`) | `1 026/1 333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` хибних спрацювань PDF/A, **`10/10`** конвертованих і підписаних пройшли `veraPDF`. `beta.4` додає 7 перевірок конвертера й головні пропущені правила (`U-03`, `U-09`) |
| **Підписи, знеособлення та графіки** | **`18/18`** підписів, `35/39` старіших секретів | — | — | `beta.4` видаляє всі вкладення під `--scrub-attachments` (`U-04`), перевіряє нестандартні PDF-імена (`U-06`) і лагодить вкладені графіки LaTeX/Typst (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Короткі приклади коду

### Rust (`rupdf` і `ruoffice`, Edition 2024, MSRV 1.93)

Під час бета-періоду крейти ще не опубліковані на crates.io, тому підключайте зафіксований Git-тег релізу:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Мінімальна збірка лише для PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Компактний офісний крейт (без залежностей JS, OCR та штрихкодів):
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

Офіційний пакет називається **`pyrupdf`** (не `rupdf`, ця назва належить іншому проєкту на PyPI). Встановлюйте завантажений wheel командою `pip install --find-links . pyrupdf --pre`:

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

### Усі мовні прив'язки та посібники з міграції

| Екосистема | Швидкий старт | Документація |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Довідник Python](../reference/python.md) · [Перехід із PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS та WebViewer** | `cd apps/webviewer && npm install && npm start` | [Довідник WASM і TS](../reference/wasm-typescript.md) |
| **C11 та C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Довідник C, C++ і C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Довідник C, C++ і C#](../reference/c-cpp-csharp.md) |
| **Java, Android та iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android та iOS](../reference/java-android.md) |
| **Міграція з інших інструментів** | Порівняльні таблиці CLI та API | [Перехід із MuPDF](../migration/from-mupdf.md) · [Перехід із PDFium, Poppler і qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Безпека та надійність

- **100 % безпечний рушій на Rust.** Усі 20 крейтів робочого простору застосовують `#![forbid(unsafe_code)]`, а `cargo deny` забороняє `cc`, `cmake` і `bindgen` для ядра, CLI, MCP та WebAssembly.
- **Обмежені ресурси та суворі попередження.** Жорсткі `Limits`, ліміти плоских і вкладених (`1 000 000`) об'єктів Form XObject із захистом від підсиленої рекурсії на `4 096`, прапорці `--timeout <secs>`, `--max-form-expansions` та `--strict-warnings` захищають сервери від шкідливих вхідних файлів.
- **Перевірене знеособлення та приватні звіти.** `rupdf redact` очищає потоки вмісту, пікселі, цілі посилань, потокові значення форм, назви OCG, мітки сторінок, метадані JPEG і всі вкладення з `--scrub-attachments`. Перед виходом із кодом `0` утиліта повторно відкриває файл і перевіряє рядки, нестандартні PDF-імена та потоки. Повідомляйте про вразливості приватно через [`SECURITY.md`](../../SECURITY.md) та ознайомтеся з [Моделлю безпеки](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Збірка з вихідного коду

Потрібен Rust `1.93+` (канал `stable` у [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) без компіляторів C чи C++ для основних бібліотек, CLI, MCP та WebAssembly. Для збірки `rupdf-viewer` на Linux встановіть системні заголовки віконної підсистеми (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # багатофункціональна CLI rupdf + rupdf-raster
cargo install --path crates/viewer  # настільний GPU-переглядач
cargo install --path crates/mcp     # ізольований сервер MCP
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Документація, подяки та ліцензія

- **Документація:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (дзеркало Read the Docs на **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, джерело в [`docs/index.md`](../index.md)).
- **Керування проєктом:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) та [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Ключові відкриті залежності:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts і skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs і rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) та [AccessKit](https://github.com/AccessKit/accesskit). Також використовуються шрифти URW Base 35 (`AGPL-3.0-or-later` із Font Exception), Adobe CMap Resources і Glyph List (3-Clause BSD).

Ліцензовано за **GNU Affero General Public License v3.0 або пізнішої версії (`AGPL-3.0-or-later`)**. Повний текст дивіться у [`LICENSE`](../../LICENSE).
