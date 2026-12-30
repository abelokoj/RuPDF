<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>اللغة:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### سريع. آمن. بلغة Rust الخالصة.

**يقرأ RuPDF ملفات PDF ويصيّرها ويحرّرها ويوقّعها وينقّحها.** كما يحوّل مستندات Office والكتب الإلكترونية والرسوم المتّجهة والصور إلى أكثر من 35 صيغة إخراج. يعمل كلّ شيء دون اتصال بالإنترنت داخل محرّك Pure Rust واحد دون أيّ تبعيات C أو C++، عبر أداة سطر أوامر وعارض سطح مكتب وعارض ويب للمتصفّح وخادم MCP وستّ روابط للغات البرمجة.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="الإصدار v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows وmacOS وLinux وiOS وAndroid وWASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="حالة التكامل المستمر CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="منع الشيفرة غير الآمنة unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="أكثر من 29 صيغة إدخال وأكثر من 35 صيغة إخراج"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (إصدار 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="التوثيق"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="ترخيص AGPL-3.0-or-later"></a>

<a href="#download">التنزيل</a> · <a href="#quickstart">البدء السريع</a> · <a href="#features">الميزات</a> · <a href="#independent-benchmarks">الاختبارات المرجعية</a> · <a href="#cli-and-sdks">حزم SDK</a> · <a href="#security-and-safety">الأمان</a> · <a href="#build-it-yourself">البناء</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="تنزيل v0.1.0-beta.3"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="قراءة التوثيق"></a>

</div>

---

> **الحالة التجريبية (`v0.1.0-beta.3`):** جاهز للتقييم والتصيير والتحويل واستخراج النصوص وخطوط المعالجة القابلة للتحقّق. للاعتماد الأرشيفي المُلزِم قانوناً لمعيار PDF/A، شغّل أداة [`veraPDF`](https://verapdf.org/) الخارجية إلى جانب RuPDF. راجع [القيود المعروفة](../reference/known-limits.md)، و[استكشاف الأخطاء وحلّها](../guides/troubleshooting.md)، و[`CHANGELOG.md`](../../CHANGELOG.md). يتوفّر التوثيق على **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (مع نسخة مطابقة على [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 أيّ ملف يجب أن أنزّل؟

احصل على ثنائيات **`v0.1.0-beta.3`** المُحقَّقة وملف `SHA256SUMS.txt` من **[إصدارات GitHub](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** (مستودعات الحزم مثل crates.io وPyPI وnpm وNuGet وMaven Central غير مفعّلة بعد خلال المرحلة التجريبية):

| هدفك | نزّل هذا الملف (`v0.1.0-beta.3`) | ثم نفّذ هذه الخطوة |
|---|---|---|
| **عارض سطح مكتب Windows** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | شغّل المثبّت (متوفّر أيضاً لمعماريتَي `x86` و`arm64`) |
| **سطر أوامر Windows** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | شغّل المثبّت ثم افتح الطرفية ونفّذ `rupdf --version` |
| **عارض سطح مكتب macOS** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | افتح ملف `.dmg` واسحب `RuPDF Viewer` إلى مجلّد Applications |
| **سطر أوامر macOS** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | فكّ الضغط وضع `rupdf` في متغيّر `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | نفّذ `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | نفّذ `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` |
| **Linux الأقدم / Alpine / الحاويات** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | فكّ الضغط وشغّل مباشرةً (دون أيّ مكتبات ديناميكية) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b3-cp39-abi3-*.whl` لنظامك | نفّذ `pip install --find-links . pyrupdf --pre` (**لا** تثبّت `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | نفّذ `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | أضفه إلى classpath (يستخرج مكتبات JNI المضمّنة ويخزّنها مؤقّتاً تلقائياً) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | ضعه في `app/libs/` (يضمّ المعماريات الأربع كلها) |
| **Apple iOS وmacOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | فكّ الضغط وأضفه كتبعية Swift Package محلية |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | فكّ الأرشيف وشغّل `npm install` على الحزمة المرفقة |

راجع [دليل التثبيت](../getting-started/installation.md) الكامل للاطلاع على حزم C/C++ وميزات Cargo وقوالب مديري الحزم.

<a id="quickstart"></a>

## ⚡ البدء السريع في 3 أوامر

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text or Markdown
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ ما يتضمّنه RuPDF

| المجال | أبرز القدرات |
|---|---|
| 🖼️ **التصيير والعرض** | مصيّر برمجي بلغة Pure Rust، وإدارة ألوان ICC v2/v4، والطباعة المتراكبة CMYK، وبثّ شرائط 600+ DPI (`rupdf raster`)، وعارض سطح مكتب أصلي بالرسوميات (`rupdf-viewer`)، وعارض متصفّح دون أطر عمل (`apps/webviewer/`). |
| 🔄 **أكثر من 29 صيغة إدخال إلى 35+ إخراج** | فتح PDF 1.0–2.0 وEPS وDOCX/XLSX/PPTX وODT/ODS/ODP وDOC/XLS/PPT القديمة وHWPX وEPUB وMOBI/AZW3 وFB2 وCHM وRTF وEML وHTML وMarkdown وXPS وSVG وDjVu وOFD والقصص المصوّرة و15+ ترميز صور. التصدير إلى PDF أو EPS أو SVG أو صور أو تدفّقات طباعة أو Markdown أو Office أو EPUB عبر `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **التحرير والنماذج والتوقيع** | تحرير اللقطات غير القابلة للتغيير، ونماذج AcroForms، وملء الدفعات CSV/JSON عبر `multifill`، وXFDF/FDF، والأختام القابلة للإزالة وترقيم Bates، ومعايير PDF/A (`1b`–`4f`) وPDF/UA وPDF/X، وفواتير Factur-X/ZUGFeRD، وتوقيعات SHA-256 PAdES / Ed25519. |
| 🔍 **النصوص والجداول وOCR وRAG** | استخراج النص بترتيب القراءة لكلّ صفحة (`--order <auto\|stream\|layout\|visual\|tags>`)، وكشف الجداول بـ 5 استراتيجيات، وتقسيم RAG الوعي بالعناوين (`rupdf chunks`)، والبحث الثلاثي والضبابي، وOCR دون إنترنت بـ Pure Rust (`ocrs`/`rten`)، و21 رمزاً شريطياً. |
| 🔐 **التنقيح الحقيقي والتصليب** | مسح تدفّقات المحتوى والبكسلات ووجهات الروابط وحقول النماذج المتدفّقة وأسماء طبقات OCG وتسميات الصفحات وبيانات JPEG الوصفية مع إعادة فتح وفحص إلزامي بعد الحفظ. وتوجيه `#![forbid(unsafe_code)]` و`--timeout` و`--strict-warnings`. |
| 🧩 **الحزم المعيارية وMCP وSDKs** | حزمة `rupdf` الموحّدة (7 ميزات Cargo إضافية)، وحزمة `ruoffice` الخفيفة لملفات Office، وأداة CLI بـ 43 أمراً فرعياً، وخادم MCP معزول بـ 11 أداة (`rupdf-mcp`)، مع روابط C11 وC++20 و.NET 8 وPython (`pyrupdf`) وJava/Android وiOS/Swift و`@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 الاختبارات المرجعية المستقلّة (`v0.1.0-beta.2`، 30 ديسمبر 2026)

قاس تدقيق مستقلّ ثنائيات **`v0.1.0-beta.2`** المنشورة في 30 ديسمبر 2026 (معالج AMD Ryzen 7 6800H، نظام Ubuntu 26.04/WSL، دقة 150 DPI غير مضغوطة، خيط واحد ما لم يُذكر غير ذلك). راجع [الاختبارات المرجعية والتحقّق](../benchmarks/index.md) لفترات الثقة وجداول الدقّة وبوابات CI، و[القيود المعروفة](../reference/known-limits.md) لكامل التحفّظات.

| الاختبار المرجعي | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | الملاحظات وتحديثات `v0.1.0-beta.3` |
|---|---|---|---|---|
| **12 كتاباً طويلاً** (1,200 صفحة، العمل فقط) | **`19.8 s`** | `23.4 s` | `23.2 s` | أسرع إجمالي (`beta.1` كانت `22.4 s`، وhayro `34.4 s`). شبه تعادل لكل كتاب مع MuPDF (نسبة `0.98`) |
| **40 ملفّاً متنوّعاً، العمل فقط** (&le;8 صفحات، قيد التشغيل) | `9.65 s` | `10.17 s` | **`9.08 s`** | أسرع بنسبة `12%` من `beta.1` (`10.94 s`). تعادل إحصائي بين المراكز الثلاثة الأولى |
| **40 ملفّاً متنوّعاً، إقلاع واحد/ملف** (نصوص CLI) | **`9.90 s`** | `10.36 s` | `11.49 s` | نسبة `0.77` لكل ملف مقابل PDFium، و`1.05` مقابل MuPDF |
| **متعدّد الخيوط** (300 صفحة، 8 خيوط، CLI فقط) | **`2.69 s`** | `8.51 s` | أحادي الخيط | خيط واحد `7.29 s` مقابل MuPDF `10.2 s`. يمكن لمستدعي مكتبة C في MuPDF توزيع الصفحات بالتوازي مباشرةً |
| **زمن الإقلاع** (صفحة فارغة / خط PDF قياسي) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | يزيل `beta.3` توقّف فحص القرص البارد عند فقدان خطوط النظام الأخرى (`T-06`) |
| **استدعاء نص الويب** (254 ملفّاً، الكلمات / مع الترتيب) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | أعلى استدعاء كلمات بين 10 أدوات (المجموعة وجّهت إصلاحات `beta.2`). يحسّن `beta.3` ترتيب القراءة (`T-11`) |
| **ملفات PDF التالفة** (5,200 ملف تالف جديد) | **`0` أعطال / `0` تعليق** (فُتح `4,521`) | `0` أعطال (`2` &gt;15 s) | `0` أعطال (`4` &gt;15 s) | Poppler سجّل `3` أعطال وhayro سجّل `1,001`. نسبة `36%` ممّا فتحه RuPDF وحده صُيّرت فارغة مع تحذيرات |
| **الدقّة البصرية** (711 ملفّاً جديداً / 572 معروفاً) | `1.59%` / `0.42%` *(تراجع CMYK)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | جميع الـ 15 شذوذاً الجديدة في `beta.2` جاءت من درجات CMYK الفاتحة (`beta.1` كانت `0`). أُصلح في `beta.3` (`T-02`) |
| **PDF/A وPDF/UA** (مجموعة `veraPDF` الكاملة) | `965/1,333` PDF/A (`72%`)، `79/240` PDF/UA | — | — | `8%` إنذارات كاذبة في PDF/A. يضيف `beta.3` فحصاً ذاتياً للمحوّل وفحص خطوط `/AP` وأهمّ القواعد (`T-04` و`T-05`) |
| **التوقيعات والتنقيح** | **`21/21`** توقيعاً، `34/39` سرّاً قديماً | — | — | يطابق `pyHanko 0.38.2`. يغلق `beta.3` 3 تسرّبات صامتة جديدة في التنقيح (`T-03`) ويرفع حدّ المخطّطات المسطّحة إلى مليون (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 أمثلة برمجية سريعة

### Rust (`rupdf` و`ruoffice`، إصدار 2024، MSRV 1.93)

لم تُنشر الحزم على crates.io بعد خلال المرحلة التجريبية، لذا اعتمد على وسم إصدار Git المثبّت:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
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

الاسم الرسمي للحزمة هو **`pyrupdf`** (وليس `rupdf` الذي يعود لمشروع آخر على PyPI). ثبّت ملف wheel الذي نزّلته عبر `pip install --find-links . pyrupdf --pre`:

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

### جميع روابط اللغات وأدلة الترحيل

| البيئة البرمجية | البدء السريع | التوثيق |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [مرجع Python](../reference/python.md) · [الانتقال من PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS وWebViewer** | `cd apps/webviewer && npm install && npm start` | [مرجع WASM وTS](../reference/wasm-typescript.md) |
| **C11 وC++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [مرجع C وC++ وC#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [مرجع C وC++ وC#](../reference/c-cpp-csharp.md) |
| **Java وAndroid وiOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java وAndroid وiOS](../reference/java-android.md) |
| **الترحيل من أدوات أخرى** | جداول مقارنة جانبية لسطر الأوامر وواجهات API | [من MuPDF](../migration/from-mupdf.md) · [من PDFium وPoppler وqpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 الأمان والسلامة

- **محرّك Rust آمن بنسبة 100%.** تفرض جميع حزم مساحة العمل العشرون توجيه `#![forbid(unsafe_code)]`، ويمنع `cargo deny` استخدام `cc` و`cmake` و`bindgen` في المحرّك الأساسي وCLI وMCP وأهداف WebAssembly.
- **موارد محدودة وتحذيرات صارمة.** تحمي حدود `Limits`، وحدود Form XObject المسطّحة (`1,000,000`) والمتداخلة (`4,096`)، وخيارات `--timeout <secs>` و`--max-form-expansions` و`--strict-warnings` الخوادم من المدخلات العدائية.
- **تنقيح مُحقَّق وإبلاغ خاص.** يزيل `rupdf redact` تدفّقات المحتوى والبكسلات ووجهات الروابط وقيم النماذج المتدفّقة وأسماء OCG وتسميات الصفحات وتعليقات JPEG مع خيار `--scrub-attachments`، ثم يعيد فتح الملف المحفوظ وفحصه قبل الخروج بالرمز `0`. أبلغ عن الثغرات بشكل خاص عبر [`SECURITY.md`](../../SECURITY.md) واطّلع على [نموذج الأمان والسلامة](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ البناء من المصدر

يتطلّب Rust `1.93+` (قناة `stable` في [`rust-toolchain.toml`](../../rust-toolchain.toml)، إصدار 2024) دون أيّ مترجمات C أو C++ للمكتبات الأساسية أو CLI أو MCP أو WebAssembly. وعند بناء `rupdf-viewer` على سطح مكتب Linux، ثبّت ترويسات نوافذ النظام (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # multicall rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU desktop viewer
cargo install --path crates/mcp     # sandboxed MCP server
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 التوثيق والشكر والترخيص

- **التوثيق:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (ونسخة Read the Docs المطابقة على **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**، المصدر في [`docs/index.md`](../index.md)).
- **حوكمة المشروع:** [`CHANGELOG.md`](../../CHANGELOG.md)، و[`CONTRIBUTING.md`](../../CONTRIBUTING.md)، و[`SECURITY.md`](../../SECURITY.md)، و[`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **أهمّ الاعتماديات مفتوحة المصدر:** [HarfRust](https://github.com/harfbuzz/harfrust)، و[read-fonts وskrifa](https://github.com/googlefonts/fontations)، و[fontique](https://github.com/linebender/parley)، و[html5ever](https://github.com/servo/html5ever)، و[Taffy](https://github.com/DioxusLabs/taffy)، و[comrak](https://github.com/kivikakk/comrak)، و[ocrs وrten](https://github.com/robertknight/ocrs)، و[wgpu](https://github.com/gfx-rs/wgpu)، و[winit](https://github.com/rust-windowing/winit)، و[AccessKit](https://github.com/AccessKit/accesskit)، وخطوط URW Base 35 (`AGPL-3.0-or-later` مع استثناء الخطوط)، وموارد Adobe CMap وقائمة المحارف (3-Clause BSD).

مرخّص بموجب **رخصة جنو العمومية الأفّيرية الإصدار 3.0 أو أحدث (`AGPL-3.0-or-later`)**. راجع [`LICENSE`](../../LICENSE) للاطلاع على النصّ الكامل.
