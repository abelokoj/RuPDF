<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>اللغة:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### سريع. آمن. بلغة Rust الخالصة.

**يقرأ RuPDF ملفات PDF ويصيّرها ويحرّرها ويوقّعها وينقّحها.** كما يحوّل مستندات Office والكتب الإلكترونية والرسوم المتّجهة والصور إلى أكثر من 35 صيغة إخراج. يعمل كلّ شيء دون اتصال بالإنترنت داخل محرّك Pure Rust واحد دون أيّ تبعيات C أو C++، عبر أداة سطر أوامر وعارض سطح مكتب وعارض ويب للمتصفّح وخادم MCP وستّ روابط للغات البرمجة.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="الإصدار v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows وmacOS وLinux وiOS وAndroid وWASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="حالة التكامل المستمر CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="منع الشيفرة غير الآمنة unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="أكثر من 29 صيغة إدخال وأكثر من 35 صيغة إخراج"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (إصدار 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="التوثيق"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="ترخيص AGPL-3.0-or-later"></a>

<a href="#download">التنزيل</a> · <a href="#quickstart">البدء السريع</a> · <a href="#features">الميزات</a> · <a href="#independent-benchmarks">الاختبارات المرجعية</a> · <a href="#cli-and-sdks">حزم SDK</a> · <a href="#security-and-safety">الأمان</a> · <a href="#build-it-yourself">البناء</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="تنزيل v0.1.0-beta.6"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="قراءة التوثيق"></a>

</div>

---

> **الحالة التجريبية (`v0.1.0-beta.6`):** جاهز للتقييم وتصيير PDF واستخراج النصوص والتنقيح المُحقَّق وتحويل المستندات. لا تزال كتابة PDF/A وPDF/UA في مرحلة تجريبية نشطة، لذا تحقّق من الملفات الأرشيفية أو الميسَّرة الحرجة بأداة [`veraPDF`](https://verapdf.org/) الخارجية (وقارئ شاشة أو أداة PAC لمعيار PDF/UA). راجع [القيود المعروفة](../reference/known-limits.md)، و[استكشاف الأخطاء وحلّها](../guides/troubleshooting.md)، و[`CHANGELOG.md`](../../CHANGELOG.md). يتوفّر التوثيق على **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (مع نسخة مطابقة على [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)). أدلة التوثيق المرتبطة مكتوبة باللغة الإنجليزية.

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="معاينة عارض سطح المكتب الرسومي الأصلي لـ RuPDF وهو يعرض ملف PDF علمياً مع مخطّط تشتّت متّجه مضمّن" width="900"></a>
</p>
<p align="center"><em><strong>عارض سطح المكتب الرسومي الأصلي لـ RuPDF (<code>rupdf-viewer</code>).</strong> عرض متعدّد الألسنة وبحث فوري وإدارة ألوان ICC وتعليقات توضيحية ونماذج AcroForms وتنقيح (<a href="../guides/viewer.md">دليل العارض</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 أيّ ملف يجب أن أنزّل؟

احصل على ثنائيات **`v0.1.0-beta.6`** المُحقَّقة وملف `SHA256SUMS.txt` من **[إصدارات GitHub](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)** (مستودعات الحزم مثل crates.io وPyPI وnpm وNuGet وMaven Central غير مفعّلة بعد خلال المرحلة التجريبية):

| هدفك | نزّل هذا الملف (`v0.1.0-beta.6`) | ثم نفّذ هذه الخطوة |
|---|---|---|
| **عارض سطح مكتب Windows** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | شغّل المثبّت (متوفّر أيضاً لمعماريتَي `x86` و`arm64`) |
| **سطر أوامر Windows** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | شغّل المثبّت ثم افتح الطرفية ونفّذ `rupdf --version` |
| **عارض سطح مكتب macOS** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | افتح ملف `.dmg` واسحب `RuPDF Viewer` إلى مجلّد Applications |
| **سطر أوامر macOS** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | فكّ الضغط وضع `rupdf` في متغيّر `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | نفّذ `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` (متوفّر أيضاً لـ `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | نفّذ `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` (متوفّر أيضاً لـ `aarch64`) |
| **Linux الأقدم / Alpine / الحاويات** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | فكّ الضغط وشغّل مباشرةً (دون أيّ مكتبات ديناميكية) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b6-cp39-abi3-*.whl` لنظامك | نفّذ `pip install --find-links . pyrupdf --pre` (**لا** تثبّت `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | نفّذ `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | أضفه إلى classpath (يستخرج مكتبات JNI المضمّنة ويخزّنها مؤقّتاً تلقائياً) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | ضعه في `app/libs/` (يضمّ المعماريات الأربع كلها) |
| **Apple iOS وmacOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | فكّ الضغط وأضفه كتبعية Swift Package محلية |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | فكّ الأرشيف وشغّل `npm install` على الحزمة المرفقة |

تتطلّب ترقية حزمة Debian `.deb` من `v0.1.0-beta.2` تنفيذ `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb` مرّة واحدة. وتستخدم البيانات الوصفية للحزمة الإصدار `0.1.0~beta.6` حتّى تتمّ الترقية إلى `0.1.0` النهائي بسلاسة. راجع [دليل التثبيت](../getting-started/installation.md) الكامل للاطلاع على حزم C/C++ وميزات Cargo وقوالب مديري الحزم.

<a id="quickstart"></a>

## ⚡ البدء السريع في 3 أوامر

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text (pass --keep-hyphens to preserve line-end hyphens)
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and all embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ ما يتضمّنه RuPDF

| المجال | أبرز القدرات |
|---|---|
| 🖼️ **التصيير والعرض** | مصيّر برمجي بلغة Pure Rust، وإدارة ألوان ICC v2/v4، والطباعة المتراكبة CMYK، وبثّ شرائط 600+ DPI (`rupdf raster`)، وعارض سطح مكتب أصلي بالرسوميات (`rupdf-viewer`)، وعارض متصفّح دون أطر عمل (`apps/webviewer/`). |
| 🔄 **أكثر من 29 صيغة إدخال إلى 35+ إخراج** | فتح PDF 1.0–2.0 وEPS وDOCX/XLSX/PPTX وODT/ODS/ODP وDOC/XLS/PPT القديمة وHWPX وEPUB وMOBI/AZW3 وFB2 وCHM وRTF وEML وHTML وMarkdown وXPS وSVG وDjVu (`IW44`/`TXTz`/`DIRM`، و`JB2` غير مدعوم) وOFD والقصص المصوّرة و15+ ترميز صور. التصدير إلى PDF أو EPS أو SVG أو صور أو تدفّقات طباعة أو Markdown أو Office أو EPUB عبر `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **التحرير والنماذج والتوقيع** | تحرير اللقطات غير القابلة للتغيير، و`merge`/`split`/`resize` الحافظة للوسوم، ونماذج AcroForms، و`multifill`، وXFDF/FDF، والأختام وترقيم Bates، والتحقّق والكتابة التجريبية لمعيارَي PDF/A (`1b`–`4f`) وPDF/UA (`1`/`2`) عبر `rupdf pdfua`، وPDF/X، وفواتير Factur-X/ZUGFeRD، وتوقيعات SHA-256 PAdES / Ed25519. |
| 🔍 **النصوص والجداول وOCR وRAG** | استخراج النص بترتيب القراءة لكلّ صفحة (`--order <auto\|stream\|layout\|visual\|tags>`، و`--keep-hyphens`)، وكشف الجداول بـ 5 استراتيجيات، وتقسيم RAG الوعي بالعناوين (`rupdf chunks`)، والبحث الثلاثي والضبابي، وOCR دون إنترنت بـ Pure Rust (`ocrs`/`rten`)، و21 رمزاً شريطياً. |
| 🔐 **التنقيح الحقيقي والتصليب** | مسح تدفّقات المحتوى والبكسلات ووجهات الروابط وحقول النماذج المتدفّقة وطبقات OCG وتسميات الصفحات وبيانات JPEG الوصفية وجميع المرفقات، مع تحقّق إلزامي بعد الحفظ عبر السلاسل وأسماء PDF غير القياسية والتدفّقات. وتوجيه `#![forbid(unsafe_code)]` و`--timeout` و`--strict-warnings`. |
| 🧩 **الحزم المعيارية وMCP وSDKs** | حزمة `rupdf` الموحّدة (7 ميزات Cargo إضافية)، وحزمة `ruoffice` الخفيفة، وأداة CLI بـ 44 أمراً فرعياً (`rupdf` شامل `pdfua` و`raster`)، وخادم MCP معزول بـ 11 أداة (`rupdf-mcp`). تشمل الروابط C11 وC++20 و.NET 8 وPython (`pyrupdf`) وJava/Android وiOS/Swift و`@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 الاختبارات المرجعية المستقلّة (`v0.1.0-beta.5`، 1 يناير 2027)

أجرى تدقيق مستقل اختبارات أداء على الإصدار المنشور **`v0.1.0-beta.5`** في 1 يناير 2027 (معالج AMD Ryzen 7 6800H، نظام Ubuntu 26.04/WSL، دقة 150 DPI، خيط واحد للرسم ما لم يُذكر خلاف ذلك). طالع [الاختبارات والتحقق](../benchmarks/index.md) للجداول الكاملة وإصلاحات `v0.1.0-beta.6`، و[الحدود المعروفة](../reference/known-limits.md) للملاحظات.

| الاختبار | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | ملاحظات وتحديثات `v0.1.0-beta.6` |
|---|---|---|---|---|
| **ملفات متنوعة** (40 جديدة / 40 معروفة، تشغيل لكل ملف) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | المركز الأول في الأعمدة الثمانية للسرعة. العمل الصافي `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **مستندات طويلة** (10 جديدة / 12 معروفة، تشغيل لكل ملف) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | العمل الصافي `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **تعدد الخيوط** (300 صفحة، 8 خيوط، CLI) | **`2.6 s`** | `9.8 s` | خيط واحد | خيط واحد `8.3 s` مقابل `14.5 s` في MuPDF. انخفضت الذاكرة على 40 ملفاً جديداً إلى **`27 MB`** معتاد / **`49 MB`** ذروة |
| **سرعة النص** (40 ملفاً جديداً / 40 معروفاً) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | متعدد الخيوط افتراضياً. بخيط واحد `-T 1` `1.31 s` مقابل `1.42 s` في MuPDF |
| **الدقة البصرية** (241 غير مرئية / 2,136 سابقة) | **`0 / 430`** / `0` تراجع | `4 / 442` | `0 / 435` | `0` شذوذ في ملفات GovDocs1 الجديدة (Poppler `17 / 453`) و`0` تراجع في 2,136 صفحة سابقة |
| **دقة النص** (254 ويب / 15 بحثاً، كلمات وترتيب) | `97.66%` / `94.13%` و `95.46%` / `96.55%` | `97.11%` / `97.93%` و `94.13%` / `98.17%` | `97.85%` / **`98.22%`** و `94.28%` / `98.06%` | الخيار `--keep-hyphens` يرفع كلمات الويب إلى **`97.98%`** (الترتيب `94.16%`). ارتفع ترتيب الويب من `93.57%` إلى `94.13%` |
| **ملفات PDF تالفة** (5,800 ملف تالف جديد) | **`0` تعطل / `0` تجمد** (`5,025` فُتح) | `0` تعطل (`4` &gt;15 s) | `0` تعطل (`4` &gt;15 s) | فُتح `87%` (hayro `1,115` تعطلاً، Poppler `7` &gt;15 s). كانت `45%` من الملفات المفتوحة عبر RuPDF فقط فارغة مع تحذير |
| **التنقيح والتوقيعات** (63 موضعاً / 18 توقيعاً) | **`0` تسرب** (`54` نظيفاً، `9` مرفوضة)، `17/18` توقيعاً | — | — | صفر تسرب عبر 63 موضعاً. تطابق `clean -S` CFF بكسل ببكسل على MuPDF وPoppler. قُبل توقيع واحد مع ملاحظة تغطية (مثل `pyHanko`) |
| **ألوان الطباعة** (500 رقعة CMYK، CIE76) | **`1.6`** متوسط (`beta.4` `4.0`) | **`0.2`** متوسط | `0.7` متوسط | انخفض المتوسط من `4.0` إلى **`1.6`** (Poppler `5.0`). يحافظ CI في `beta.6` على `1.418` (`1.210` عند `K=100%`) |
| **PDF/A وPDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 و**`76/84`** UA-2 (`0` إيجابي كاذب)، `1,168/1,333` PDF/A | — | — | الصفحات الصغيرة `36/37` و`55/62`، والمستندات الحقيقية `13/158` (`57/158` مع `-O`). يصلح `beta.6` بنود `W-01`–`W-14` (بانتظار إعادة التدقيق) |
---

<a id="cli-and-sdks"></a>

## 💻 أمثلة برمجية سريعة

### Rust (`rupdf` و`ruoffice`، إصدار 2024، MSRV 1.93)

لم تُنشر الحزم على crates.io بعد خلال المرحلة التجريبية، لذا اعتمد على وسم إصدار Git المثبّت:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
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
| **Java وAndroid وiOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java وAndroid وiOS](../reference/java-android.md) |
| **الترحيل من أدوات أخرى** | جداول مقارنة جانبية لسطر الأوامر وواجهات API | [من MuPDF](../migration/from-mupdf.md) · [من PDFium وPoppler وqpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 الأمان والسلامة

- **محرّك Rust آمن بنسبة 100%.** تفرض جميع حزم مساحة العمل العشرون توجيه `#![forbid(unsafe_code)]`، ويمنع `cargo deny` استخدام `cc` و`cmake` و`bindgen` في المحرّك الأساسي وCLI وMCP وأهداف WebAssembly.
- **موارد محدودة وتحذيرات صارمة.** تحمي حدود `Limits`، وحدود Form XObject المسطّحة والمتداخلة (`1,000,000`) مع حارس تكرار مضخّم عند `4,096`، وخيارات `--timeout <secs>` و`--max-form-expansions` و`--strict-warnings` الخوادم من المدخلات العدائية.
- **تنقيح مُحقَّق وإبلاغ خاص.** يزيل `rupdf redact` تدفّقات المحتوى والبكسلات ووجهات الروابط وقيم النماذج المتدفّقة وأسماء OCG وتسميات الصفحات وبيانات JPEG الوصفية وجميع المرفقات تحت `--scrub-attachments`. ثم يعيد فتح الملف ويتحقّق من السلاسل وأسماء PDF غير القياسية والتدفّقات قبل الخروج بالرمز `0`. أبلغ عن الثغرات بشكل خاص عبر [`SECURITY.md`](../../SECURITY.md) واطّلع على [نموذج الأمان والسلامة](../reference/security-and-safety.md).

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
