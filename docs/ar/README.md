<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>اللغة:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### سريع. آمن. بلغة Rust الخالصة.

محرّك مستندات مستقلّ وآمن للذاكرة بنسبة 100% (`#![forbid(unsafe_code)]`) مبنيّ من الصفر بلغة Pure Rust دون أيّ تبعيات محرّك C/C++. يغطّي ملفات PDF وOffice والكتب الإلكترونية وEPS وSVG والتعرّف الضوئي على الحروف (OCR) والرموز الشريطية والتنقيح الحقيقي والتوقيع الرقمي وتجهيز بيانات RAG عبر حزمتَي `rupdf` و`ruoffice` المعياريّتين. وتوفّر مساحة العمل أداة سطر أوامر بـ 43 أمراً فرعياً، وعارض سطح مكتب ببطاقة الرسوميات (GPU)، وعارض ويب للمتصفّح (WebViewer)، وخادم MCP معزولاً، وستّ روابط أصلية للغات البرمجة.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="الإصدار v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows وmacOS وLinux وiOS وAndroid وWASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="حالة التكامل المستمر CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="منع الشيفرة غير الآمنة unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="أكثر من 29 صيغة إدخال وأكثر من 35 صيغة إخراج"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (إصدار 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="توثيق Read the Docs"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="ترخيص AGPL-3.0-or-later"></a>

<a href="#why-it-exists">لماذا أُنشئ</a> · <a href="#overview">نظرة عامة</a> · <a href="#independent-benchmarks">الاختبارات المرجعية</a> · <a href="#download">التنزيل</a> · <a href="#the-tour">الجولة</a> · <a href="#security-and-safety">الأمان</a> · <a href="#cli-and-sdks">سطر الأوامر وSDKs</a> · <a href="#faq">الأسئلة الشائعة</a> · <a href="#build-it-yourself">البناء من المصدر</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="تنزيل v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="قراءة التوثيق"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 لماذا أُنشئ RuPDF

تُعدّ ملفات PDF غير الموثوقة ومستندات Office والخطوط والصور المضمّنة من أخطر أسطح الهجوم في البرمجيات الحديثة. ومع ذلك لا تزال معظم خطوط معالجة المستندات تجمع مكتبات C وC++ قديمة للتصيير مع بيئات تشغيل منفصلة لتحويل ملفات Office وOCR. كما تعتمد على طبقات بصرية هشّة للتنقيح وأقفال سياق لكل خيط تعرقل الخوادم متعدّدة الأنوية وWebAssembly.

يتّبع **RuPDF** مساراً جديداً من الصفر. فكل محلّل نحوي، ومرمّز صور، ومسار ألوان ICC، ومشكّل خطوط OpenType، ومصيّر برمجي، ومحرّك تخطيط لملفات Office والكتب الإلكترونية، ومرمّز باركود، وبيئة OCR، وموقّع رقمي، تعيش جميعها داخل مساحة عمل واحدة بلغة Pure Rust خاضعة لتوجيه `#![forbid(unsafe_code)]`. لا يحتوي المحرّك على أيّ تبعيات C/C++ ويوفّر لقطات مستندات ثابتة تدعم `Send + Sync`. محرّك واحد يشغّل أداة سطر أوامر متعدّدة الاستدعاء بـ 43 أمراً فرعياً، وعارض سطح مكتب أصلي ببطاقة الرسوميات، وعارض ويب في المتصفّح، وخادم MCP معزولاً، وحزم Rust معيارية (`rupdf` و`ruoffice`)، وستّ روابط أصلية للغات البرمجة.

> **الحالة التجريبية (`v0.1.0-beta.1`):** خضع مصيّر RuPDF، وآلية استعادة الملفات التالفة، ومحرّك التنقيح، ومدقّق التوقيعات الرقمية لاختبارات قياس مستقلّة أمام MuPDF وPDFium وPoppler وXpdf وhayro وGhostscript وpdf.js وPDFBox وPyMuPDF وqpdf وpyHanko. ولا تزال واجهات البرمجة العامة وفحوصات مطابقة PDF/A قيد النضج. للاعتماد الأرشيفي المُلزِم قانوناً لمعيار PDF/A، شغّل أداة [`veraPDF`](https://verapdf.org/) الخارجية جنباً إلى جنب مع RuPDF.

---

<a id="overview"></a>

## 🚀 نظرة عامة

يوحّد RuPDF المستندات ذات التخطيط الثابت، والكتب الإلكترونية قابلة إعادة التدفّق، وحزم Office الحديثة والقديمة، والرسوم المتّجهة، والصور النقطية خلف مسار واحد آمن للخيوط بلغة Pure Rust. يعمل كل شيء دون اتصال بالشبكة، دون أيّ أدوات بناء C/C++ ودون أيّ اتصالات شبكية صامتة.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ سرعة بمستوى C/C++ مع أمان الذاكرة</h3><p>معدّل شذوذ بصري مستقلّ <b>0.21%</b> عبر 572 ملف PDF غير مرئي سابقاً، متعادلاً مع PDFium وhayro، مع <b>0 أعطال</b> على 3,000 ملف تالف. ويحتلّ المركز <b>#1</b> على 1,200 صفحة كتاب (<code>21.2 s</code> بعد استبعاد زمن الإقلاع) ويعمل أسرع بـ <b>2.55&times;</b> من سطر أوامر MuPDF على 8 خيوط.</p></td>
<td width="33%" valign="top"><h3>🔐 الأمان والتنقيح الحقيقي</h3><p>تطبيق <code>#![forbid(unsafe_code)]</code> على كامل مساحة العمل وسياسة صفر محرّكات C/C++، وحدود صارمة عبر <code>Limits</code> و<code>--timeout</code>، وتنظيف <b>36/39</b> موضعاً مخفياً عند التنقيح (مع <code>--scrub-attachments</code>)، ورصد <b>16/16</b> هجمة تزوير توقيع رقمي.</p></td>
<td width="33%" valign="top"><h3>🖥️ محرّك واحد في كل مكان</h3><p>من <b>+29</b> صيغة إدخال إلى <b>+35</b> صيغة إخراج (PDF وOffice وEPS والكتب الإلكترونية وOCR و21 نوع باركود)، وحزمة <code>rupdf</code> المعيارية وحزمة <code>ruoffice</code> الخفيفة، وأداة CLI بـ 43 أمراً فرعياً، وعارض سطح مكتب GPU، وعارض ويب، وخادم MCP، و6 حزم SDK أصلية.</p></td>
</tr>
</table>

### ✨ ما يقدّمه RuPDF

| المجال | أبرز المزايا |
| :--- | :--- |
| 🖼️ **التصيير والعرض** | مصيّر برمجي بتغطية مساحة دقيقة، وإدارة ألوان ICC v2/v4، والطباعة الفوقية لألوان CMYK والألوان الخاصة، وتدفّق شريطي بدقة +600 DPI (`rupdf raster`)، وعارض سطح مكتب GPU أصلي مبني بـ `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`)، وعارض متصفّح جاهز (`apps/webviewer/`). |
| 🔄 **التحويل الشامل** | **+29 صيغة إدخال** (PDF 1.0–2.0 وEPS وDOCX/XLSX/PPTX وODT/ODS/ODP وDOC/XLS/PPT القديمة وHWPX وEPUB وMOBI/AZW3 وFB2 وCHM وRTF وEML وHTML/XHTML وMarkdown وXPS وSVG وDjVu وOFD والقصص المصوّرة وأكثر من 15 مرمّز صور) إلى **+35 صيغة إخراج** مع إعدادات جاهزة براية واحدة (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **التحرير والتوقيع والتنقيح** | تعديل بلقطات ثابتة `Edit`/`History`، ونماذج AcroForms وXFDF/FDF/`multifill`، وأختام قابلة للإزالة وترقيم Bates، وتوقيع PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) وEd25519، وفواتير إلكترونية Factur-X/ZUGFeRD، وتنقيح حقيقي لتدفّقات المحتوى مع `--scrub-attachments`. |
| 🔍 **النصوص والجداول وRAG** | استخراج النص بترتيب القراءة أو ترتيب تدفّق المحتوى (`--order stream`)، وكشف الجداول بـ 5 استراتيجيات مقيّمة، وتقطيع RAG مرتبط بالعناوين (`rupdf chunks` بالإضافة إلى `tsv` و`hocr` و`alto` و`exact-html`)، وبحث ثلاثي الأحرف وضبابي متوافق مع OCR، واستخراج ذكي عبر `rupdf intel` (MathML والرسوم البيانية وأزواج المفتاح والقيمة). |
| 🏷️ **OCR و21 رمزاً شريطياً** | OCR عصبي محلي بلغة Pure Rust (`ocrs`/`rten` وSafetensors) انتقائي لإنتاج طبقات `ocr.pdf` قابلة للبحث، إضافةً إلى ترميز وفكّ ترميز خالص بلغة Rust لجميع رموز الباركود أحادية وثنائية الأبعاد البالغ عددها 21 معياراً من ISO/IEC وSMPTE مع مسارات احتياطية تلقائية لمعالجة الميل والضوضاء. |
| 🧩 **الحزم المعيارية وحزم SDK** | 7 ميزات Cargo إضافية في `rupdf` + حزمة `ruoffice` الخفيفة لملفات Office، وأداة CLI متعدّدة الاستدعاء بـ 43 أمراً فرعياً، وخادم MCP معزول بـ 11 أداة (`rupdf-mcp`)، إضافةً إلى روابط C11 وC++20 و.NET 8 وPython (`abi3-py39`) وJava وحزمة Android AAR بـ 4 معماريات وحزمة Apple iOS/macOS XCFramework و`@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 الاختبارات المرجعية المستقلة

أُجريت جميع القياسات على **ملفات PDF حقيقية لم تُستخدم مطلقاً** أثناء تطوير RuPDF (28 ديسمبر 2026، معالج AMD Ryzen 7 6800H، نظام Ubuntu 26.04/WSL، مخرجات غير مضغوطة بدقة 150 DPI). وقد **أُزيل زمن إقلاع كل عملية** لمقارنة الأداء المستقرّ للمكتبات بعدالة. راجع [الاختبارات المرجعية والتحقّق](../benchmarks/index.md) للاطلاع على المنهجية الكاملة، وفترات الثقة، والتحفّظات، ومجموعات اختبارات التراجع في CI.

| الاختبار المرجعي | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | محرّكات أخرى |
|---|---|---|---|---|
| **الدقّة البصرية** (572 ملف PDF غير مرئي من GovDocs1 + SafeDocs، 1,031 صفحة، معدّل الشذوذ المستقل، الأقل أفضل) | **`0.21%`** (صفحتان، توافق **98.9%** مع MuPDF) | `0.42%` (4 صفحات) | `0.21%` (صفحتان) | Xpdf `0.00%`، hayro `0.21%`، Poppler `1.55%` (15 صفحة) |
| **الكتب الطويلة** (12 &times; 100 صفحة = 1,200 صفحة، دون زمن الإقلاع) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`، Poppler `44.3 s`، Xpdf `51.1 s` |
| **ملفات متنوّعة** (40 ملفاً &le;8 صفحات، دون زمن الإقلاع) | `12.4 s` (`1.11x` من MuPDF، `1.09x` من PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`، Xpdf `19.8 s`، Poppler `21.3 s`. أسرع بـ 3&ndash;7&times; من Ghostscript/pdf.js/PDFBox |
| **تعدّد الخيوط** (8 خيوط، 300 صفحة، شاملاً الإقلاع) | **`3.1 s`** (**أسرع بـ 2.55&times;** من MuPDF CLI) | `7.9 s` | أحادي الخيط | RuPDF بخيط واحد `9.3 s` مقابل MuPDF بخيط واحد `11.8 s` |
| **ملفات PDF تالفة** (3,000 ملف معطوب عشوائياً) | **`0` أعطال / `0` تعليق** (فُتح `2,585`، رُفض `415`) | `0` أعطال (فُتح `1,748`) | `0` أعطال (فُتح `1,746`) | Poppler عطل `1`، hayro `612` عطلاً |
| **ذروة ذاكرة التصيير ضد هجمات DoS** (16 ملفاً عدائياً) | **`532 MB`** | — | `5.1 GB` | الذاكرة المعتادة لـ 40 ملفاً: RuPDF `32 MB` مقابل PDFBox `247 MB` وpdf.js `514 MB` |
| **شمولية التنقيح** (39 موضع إخفاء) | نُظّف **`36 / 39`** | — | — | PyMuPDF `19 / 39` افتراضياً، و`25 / 39` مع التنظيف الإضافي |
| **تزوير التوقيعات الرقمية** (16 هجمة تزوير وتعديل) | رُصدت **`16 / 16`** | — | — | يطابق `pyHanko 0.38.2` (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 التنزيل والتثبيت

تنشر عمليات البناء الآلية عبر GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) عدد 74 حزمة مُحقَّقة (73 حزمة + `SHA256SUMS.txt`) للإصدار **`v0.1.0-beta.1`** على **[إصدارات GitHub](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**:

| المنصّة / الهدف | صيغ الحزم (`v0.1.0-beta.1`) | ملاحظات |
|---|---|---|
| **Windows** (`x64`، `x86`، `arm64`) | حزم CLI بصيغ `.msi` و`.zip`، وحزم مخصّصة `RuPDF-Viewer-*.msi`/`.zip`، وSDK مشترك `rupdf-c-sdk-*.zip` وثابت `rupdf-c-static-*.zip` | ملف تنفيذي متعدّد الاستدعاء `rupdf.exe` + مبدّل `rupdf-raster.cmd` + `rupdf-mcp.exe`. يشمل قوالب Winget (`packaging/winget/`) وScoop (`packaging/scoop/`) |
| **macOS** (`arm64`، `x86_64`، `Universal2`) | حزمة CLI `.tar.gz`، و`RuPDF-Viewer-*.dmg`، وSDK C/C++ مشترك وثابت `.tar.gz` | بناء أصلي لمعالجات Apple Silicon وIntel وUniversal2. تتوفّر قوالب Homebrew formula وcask ضمن `packaging/homebrew/` |
| **Linux** (`x86_64`، `aarch64`، `musl` ثابت، `i686`، `armv7`) | حزم CLI وعارض `rupdf-viewer` مخصّص بصيغ `.tar.gz` و`.deb` و`.rpm`، وSDK C/C++ مشترك وثابت `.tar.gz` | ثنائيات musl الثابتة لا تحتاج إلى مكتبات تشغيل خارجية. تتوفّر قوالب AppImage وFlatpak ضمن `packaging/linux/` |
| **حزمة Apple iOS وmacOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | حزمة SwiftPM (`Package.swift` و`RuPDF.xcframework` لأنظمة iOS والمحاكي وmacOS مع `opt-level = "s"`)، وغلاف Swift، ومثال SwiftUI |
| **حزمة Android SDK** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | تضمّ المعماريات الأربع (`arm64-v8a`، `armeabi-v7a`، `x86_64`، `x86` مع `opt-level = "s"`) + `AndroidDrawDevice` دون نسخ + مثال Jetpack Compose |
| **حزم لغات البرمجة** | حزم Python `cp39-abi3` wheels + sdist، وحزمة `.NET 8` متعدّدة المعرّفات `RuPDF.0.1.0.nupkg`، وJava `rupdf-java-0.1.0.jar` + `-sources.jar` نظيفة + حزمة JNI، و`rupdf-wasm-*.tar.gz` | مبنية مسبقاً لـ Linux/macOS/Windows. تحقّق من كل تنزيل مقابل `SHA256SUMS.txt` |

### Rust (Cargo، إصدار 2024، أدنى إصدار MSRV 1.93)

```toml
[dependencies]
# المحرّك الكامل (الميزات الافتراضية: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# بناء PDF خفيف فقط (ميزات إضافية، استبعد ما لا تحتاجه):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# حزمة Office الخفيفة الشقيقة (دون تبعيات JS أو OCR أو barcode):
# ruoffice = "0.1"
```

راجع [دليل التثبيت](../getting-started/installation.md) الكامل لرايات البناء العابر للمنصّات، وبناء Android عبر `cargo-ndk`، وقوالب مديري الحزم في `packaging/`.

---

<a id="the-tour"></a>

## 🧭 الجولة التعريفية

### 📄 التصيير والتحرير والمعايير

- **تصيير بمستوى C/C++ بلغة Rust الآمنة.** تحافظ خوارزمية DDA بنقطة ثابتة، والتخزين المؤقّت الخالي من الأقفال عبر `OnceLock` لمخططات كل خط، وذاكرة L1 بسعة 2,048 موضعاً للمحارف، والتدفّق المباشر لكامل الصفحة (`PdfDocument::interpret_into`) على سرعة عالية. يدعم المسار RGB وGray وCMYK بعمق 8/16 بت، والمعاينة اللونية ICC، والطباعة الفوقية، والأقنعة الناعمة، ومحارف OpenType الملوّنة SVG/COLR.
- **تحرير PDF ثابت مع سجلّ لقطات.** أنشئ المستندات وادمجها ورتّبها مزدوجاً وقسّمها وقصّها وكبّرها كملصقات وخطّطها خطّياً (`clean -l`) واجتزئ الخطوط وسطّح الصفحات (`bake`) عبر لقطات ثابتة. حرّر حقول AcroForm واملأها دفعياً من CSV/JSON (`multifill`) وتبادل FDF/XFDF وطبّق الأختام الموسومة القابلة للإزالة والعلامات المائية والترويسات/التذييلات وترقيم Bates.
- **المعايير والفواتير الإلكترونية والتوقيع الرقمي.** تحقّق من المستندات وحوّلها نحو PDF/A (`1b`–`4f`) وPDF/UA (`1`/`2`) وPDF/X (`1a`/`3`/`4`)، وضمّن فواتير XML من نوع Factur-X أو ZUGFeRD أو XRechnung وحافظات `/Collection`. طبّق أو افحص توقيعات SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) وEd25519 وRFC 3161 TSA وOCSP/CRL LTV وDocMDP وتوقيعات `/MAC` وفق ISO/TS 32004.

### 🔄 التحويل الشامل وOffice وEPS

- **من +29 صيغة إدخال إلى +35 صيغة إخراج.** افتح المستندات ذات التخطيط الثابت أو القابلة لإعادة التدفّق أو الأرشيفات أو الصور أو مستندات Office خلف واجهة `Document` موحّدة. صدّر إلى PDF أو EPS أو SVG أو PNG أو JPEG أو JP2 أو TIFF متعدّد الصفحات أو PSD أو PWG/URF/PCL/PCLm/PostScript أو Markdown أو HTML/XHTML أو CSV أو DOCX/ODT أو XLSX/ODS أو PPTX أو EPUB، أو اختر إعدادات موجّهة للهدف عبر `rupdf convert --preset <archive|print|web|rag|editable>`.
- **قراءة وكتابة EPS أصليتين.** يفكّ `DocumentFormat::Eps` ترميز ملفات EPSF النصية `%!PS-Adobe-` وترويسات DOS EPS الثنائية عبر قارئ محدود بلغة Pure Rust لمجموعة رسوم PostScript الفرعية، بينما يصدر `OutputFormat::Eps` ملفات `%!PS-Adobe-3.0 EPSF-3.0` نظيفة مع قيم دقيقة لـ `%%BoundingBox` و`%%HiResBoundingBox`.
- **حزمة `ruoffice` الخفيفة وHTML `Story` وقوالب Mustache.** اعتمد على `ruoffice` عندما تحتاج فقط إلى DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX أو ملفات Office القديمة دون تبعيات JS أو OCR أو الباركود. أنشئ ملفات PDF مقسّمة إلى صفحات من HTML5/CSS/Taffy عبر `Story`، أو املأ قوالب Mustache لـ HTML وWord `.docx` عبر `rupdf template`.

### 🔍 استخراج النصوص وOCR والباركود

- **نصوص مهيكلة بترتيب قابل للاختيار.** استخرج النص الدلالي والأنماط ومربّعات الإحاطة الدقيقة للمحارف باستخدام `ReadingOrder::Automatic` أو `Layout` أو `Tags` أو ترتيب تدفّق المحتوى الخام (`--order <auto|stream|layout|visual|tags>`). وتبقى النقاط الواصلة وأرقام الصفحات محفوظة افتراضياً ما لم يُطلب إزالة الترويسات والتذييلات المتكرّرة.
- **الجداول وتقطيع RAG وذكاء المستندات.** شغّل استخراج الجداول بـ 5 استراتيجيات مقيّمة (`Auto`، `Lattice`، `Stream`، `Grid`، `Hybrid`) وتقطيع RAG مرتبطاً بسياق العناوين (`rupdf chunks` بالإضافة إلى `tsv` و`hocr` و`alto` و`exact-html`). وأضف البحث الثلاثي الأحرف الدائم أو الضبابي المراعي لـ OCR (`rupdf grep`) وتحليل التخطيط والرسوم البيانية وأزواج المفتاح والقيمة وMathML عبر `rupdf intel`.
- **OCR محلي بلغة Pure Rust و21 نوعاً من الرموز الشريطية.** حوّل الصفحات الممسوحة ضوئياً أو مناطق الصور فقط إلى ملفات `ocr.pdf` قابلة للبحث باستخدام نماذج عصبية محلية `.rten` (`ocrs`/`rten`) أو Safetensors دون أيّ تنزيلات تلقائية. ورمّز أو فكّ ترميز جميع الرموز الشريطية الـ 21 أحادية وثنائية الأبعاد وفق ISO/IEC وSMPTE مع تصحيح تلقائي للميل وإزالة للضوضاء للمسوح المائلة أو المشوّشة.

### 🖥️ عارض سطح المكتب وعارض الويب وMCP

- **عارض سطح مكتب أصلي ببطاقة الرسوميات (`rupdf-viewer`).** يوفّر هذا العارض متعدّد الألسنة عبر المنصّات المبني بـ `wgpu` و`winit` و`AccessKit` ذاكرة تجانب LRU محدودة ووضعاً داكناً يحافظ على الصور وتلويناً ثنائي النغمة وإضاءة ليلية. كما يضيف البحث الأمامي والعكسي عبر SyncTeX، والتحميل التدريجي عبر نطاقات HTTPS، وخيارات الطباعة التفاعلية (`PrintOptions`)، والتعليقات التوضيحية، ونماذج AcroForms، واختصارات لوحة مفاتيح JSON قابلة للتخصيص.
- **عارض ويب خالٍ من أطر العمل (`apps/webviewer/`).** عارض متصفّح جاهز بسمتين داكنة وفاتحة يعتمد على `@rupdf/wasm` وتجمّع Web Worker `RenderPool` مع السحب والإفلات، والمصغّرات، والتكبير، وتمييز نتائج البحث، ونسخ النصوص، وتصدير PNG، وأدراج البيانات الوصفية والفهرس.
- **خادم MCP معزول (`rupdf-mcp`) وأداة CLI متعدّدة الاستدعاء (`rupdf`).** يوفّر 11 أداة مستندات عبر JSON-RPC 2.0 على الإدخال/الإخراج القياسي داخل نطاقات `AllowedRoot` معيارية صارمة. كما يتيح أتمتة المسارات عبر الثنائي متعدّد الاستدعاء `rupdf` ذي الـ 43 أمراً فرعياً، بما في ذلك `rupdf raster` واستضافة سكربتات JS المعزولة عبر `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 الأمان والسلامة

تُعامل المستندات غير الموثوقة بوصفها مدخلات عدائية في كل طبقة من طبقات مساحة العمل.

- **أمان وقت الترجمة وسياسة صفر محرّكات C/C++.** تفرض جميع الحزم الـ 20 توجيهي `#![forbid(unsafe_code)]` و`#![forbid(unsafe_op_in_unsafe_fn)]`، فيما تحظر أداة `cargo deny` كلاً من `cc` و`cmake` و`bindgen` في المحرّك الأساسي وأداة CLI وخادم MCP وأهداف WebAssembly.
- **حدود موارد صارمة ومهل زمنية وتحذيرات مشدّدة.** تضبط `Limits` و`CancelToken` التدفّقات المفكوكة، وأبعاد الصور ونِسَب فكّ الضغط قبل تخصيص الذاكرة، وتوسّع كائنات Form XObject المتداخلة، وعدد المحارف، وعمق التداخل، وتنفيذ JS. وتضيف أداة CLI راية عالمية `--timeout <secs>` للإلغاء التعاوني و`--strict-warnings` لضمان عدم مرور الصفحات الفارغة أو التالفة أو مفكّكات الترميز غير المدعومة (مثل AVIF) بصمت.
- **تنقيح حقيقي وإعدادات تشفير افتراضية آمنة.** تعيد أداة `rupdf redact` كتابة تدفّقات المحتوى، وتمسح وحدات البكسل النقطية، وتوحّد علامات الاقتباس والشرطات المستقيمة أو المعقوفة. كما تحذّر بشأن `uninspected_attachments`، وتدعم `--scrub-attachments`، وتعيد رمز الخروج `3` عند عدم وجود مطابقات أو بقاء مرفقات غير مفحوصة. وتمرير `-U` أو `-O` إلى `rupdf clean` دون `-E` يختار تلقائياً `aes-256` الآمن (مع توثيق `aes-256-gcm` كامتداد تجريبي لـ ISO/TS 32003 ذي دعم محدود في العارضات الخارجية).
- **اختبار التعتيم (Fuzzing) المستمر واختبارات التحمّل العدائية.** يتضمّن 13 هدف libFuzzer ضمن `fuzz/fuzz_targets/`، وبوابة دخان fuzz بـ 2,500 تكرار في CI، وبوابة تحمّل لـ 1,000 مستند، و`0` أعطال عبر 3,000 ملف PDF تالف عشوائياً. اقرأ [نموذج الأمان والسلامة](../reference/security-and-safety.md) بالكامل.

<details>
<summary><b>الحزم الـ 20 في مساحة العمل، إن أردت التفاصيل الرقمية</b></summary>

<br>

تشكّل عشرون حزمة Pure Rust تخضع لتوجيه `#![forbid(unsafe_code)]` (إصدار 2024، MSRV 1.93) مساحة عمل واحدة نظيفة وقابلة للتدقيق:

| الحزمة | المسؤولية |
|---|---|
| `crates/rupdf` | واجهة موحّدة متعدّدة الصيغ تدعم `Send + Sync` (`Document`، `Page`، `RenderConfig`، `ConversionPreset`، الكتابة، المقارنة، التحقّق، إعادة التدفّق) مع 7 ميزات Cargo إضافية |
| `crates/ruoffice` | واجهة Office خفيفة بلغة Pure Rust (`OfficeDocument`، `OfficePage`، القوالب، ميزة `pdf-export` الاختيارية) دون تبعيات JS أو OCR أو باركود |
| `crates/core` | الهندسة (`Point`، `Rect`، `IntRect`، `Quad`، `Matrix`)، و`Path`، و`Limits`، و`CancelToken`، و`Diagnostics`، وكشف الصيغ `DocumentFormat` (+29)، والأرشيفات (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | مرشّحات التدفّق (Flate/Zopfli، Brotli، LZW، ASCII85/Hex، RunLength، CCITT G3/G4، JBIG2، التنبّؤات)، وأكثر من 15 مفكّك صور، وتشفير Pure Rust لـ AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | إدارة ملفات ICC v2/v4، وفضاءات الألوان Device/Calibrated/Lab/Indexed/Separation/DeviceN، والمعاينة اللونية، والطباعة الفوقية |
| `crates/font` | تحليل OpenType/TrueType/CFF/Type 1، وتشكيل HarfRust، وخرائط Adobe CJK CMap، وتجزئة الخطوط، والمحارف الملوّنة (`COLR`/`SVG`/`CBDT`)، و`FontLibrary` |
| `crates/js` | بيئة تشغيل JavaScript معزولة ومقنّنة (`boa_engine`) بميزانيات للخطوات والذاكرة والتداخل |
| `crates/display` | بروتوكول `Device` مستقلّ عن الصيغة، وتسجيل وإعادة تشغيل `DisplayList`، و`PagedDocument`، و`Layout`، و`OutlineItem`، و`Link`، و`MetadataKey` |
| `crates/pdf` | محلّل PDF 1.0–2.0 مستقلّ، وإصلاح XRef، و`Edit`/`History` ثابت، ومفسّر، وAcroForms، وتنقيح، وتوقيع PAdES، ومعايير PDF/A وPDF/UA وPDF/X، و`PdfWriter` |
| `crates/reflow` | تقسيم صفحات HTML5/CSS/Taffy عبر `Story` و`Book`، والكتب الإلكترونية (EPUB/MOBI/FB2/CHM/RTF/MD/TXT)، وحزم Office، والصيغ الثابتة (XPS/SVG/EPS/DjVu/OFD/CBZ/Image)، والقوالب، وXFA |
| `crates/render` | مصيّر برمجي بتغطية مساحة دقيقة، و`Pixmap`، وتدفّق شريطي، وتخزين مؤقت كثيف للمحارف والمخططات، وتقسيم التجانب |
| `crates/stext` | استخراج النص المهيكل (`TextPage`)، وإعادة بناء ترتيب القراءة، وجداول بـ 5 استراتيجيات، وبحث دقيق/منتظم/ضبابي، وفهرس ثلاثي الأحرف `SearchIndex`، وMathML |
| `crates/output` | 34 كاتب صيغ غير PDF (صور نقطية، TIFF متعدّد الصفحات، PWG/URF/PCL/PCLm/PS/EPS، SVG، HTML/XHTML، Markdown، CSV، JSON/XML، DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | مرمّز ومفكّك Pure Rust لجميع رموز الباركود الـ 21 أحادية وثنائية الأبعاد مع تصحيح ميل Radon وإزالة ضوضاء وسطية |
| `crates/ocr` | OCR انتقائي بلغة Pure Rust (`ocrs`/`rten` + Safetensors)، وتصحيح الميل والتحويل الثنائي، ومخرجات `ocr.*`، وذكاء المستندات للتخطيط والرسوم البيانية وKV |
| `crates/cli` | أداة سطر الأوامر متعدّدة الاستدعاء `rupdf` بـ 43 أمراً فرعياً (تشمل `rupdf raster` ومضيف JS `rupdf run`) بالإضافة إلى الثنائي المستقلّ `rupdf-raster` |
| `crates/viewer` | عارض سطح مكتب GPU عبر المنصّات (`wgpu` + `winit` + `AccessKit`) بألسنة، ووضع داكن، وSyncTeX، وتدفّق HTTPS، وحوار طباعة |
| `crates/mcp` | خادم Model Context Protocol (MCP) عبر JSON-RPC 2.0 stdio يقدّم 11 أداة محصورة داخل `AllowedRoot` |
| `crates/parity` | منصة تكافؤ تفاضلي، ومشغّل مجموعة 1,017 ملف PDF واقعي، و`verapdf-accuracy`، و`qpdf --check-linearization`، وfuzz-smoke، وsoak، واختبارات أداء CI |
| `crates/xtask` | التحقّق من مساحة العمل، وجلب مجموعات الاختبار الخارجية، ومهام الأتمتة |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 سطر الأوامر وحزم التطوير (CLI وSDKs)

### سطر الأوامر (`rupdf` و`rupdf raster`)

```bash
# فحص البيانات الوصفية وتصيير الصفحات 1-3 بدقة 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# التحويل باستخدام إعدادات جاهزة براية واحدة (archive | print | web | rag | editable) أو من/إلى EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# استخراج نصوص آمن للخوادم بترتيب التدفّق مع مهلة تعاونية وتحذيرات مشدّدة
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# تنقيح دائم لبيانات PII + تنظيف المرفقات المضمّنة (يعيد رمز الخروج 3 عند 0 مطابقات أو مرفقات غير مفحوصة)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# تصيير طابعة شريطي بدقة 600 DPI عبر الاستدعاء المتعدّد `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### لغة Rust (`rupdf` و`ruoffice`)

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

### لغة Python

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
<summary><b>مرجع سريع لجميع الروابط الـ 6 للغات البرمجة وعارض WebViewer</b></summary>

<br>

| البيئة | المسار والحزمة | البناء / التثبيت السريع | الدليل |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`، `abi3-py39` محرِّر للـ GIL) | `pip install rupdf-*.whl` أو `cd bindings/python && maturin develop --release` | [مرجع Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`، تجمّع Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [مرجع WASM وTS](../reference/wasm-typescript.md) |
| **عارض المتصفّح WebViewer** | `apps/webviewer/` (عارض ابتدائي دون أطر عمل) | `cd apps/webviewer && npm install && npm start` | [مرجع WASM وTS](../reference/wasm-typescript.md) |
| **Apple iOS وmacOS** | `bindings/ios` (`RuPDF.xcframework`، SwiftPM + مثال SwiftUI) | أضف `rupdf-*-apple-xcframework` المفكوك كتبعية Swift Package | [مرجع Java وAndroid وiOS](../reference/java-android.md) |
| **Android وJVM 17+** | `bindings/java` (`org.rupdf`، `org.rupdf.android` AAR بـ 4 معماريات) | ضع `rupdf-*-android.aar` في `app/libs/` أو شغّل `cd bindings/java && ./gradlew test` | [مرجع Java وAndroid وiOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`، جاهز لـ Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [مرجع C وC++ وC#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`، غلاف ترويسة فقط `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [مرجع C وC++ وC#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ الأسئلة الشائعة

<details>
<summary><b>هل يرتبط RuPDF بأي مكتبات C أو C++؟</b></summary>
<br>
لا تُترجم ولا تُربط أي مكتبات C أو C++ في أي مكان ضمن المحرّك الأساسي أو أداة CLI أو خادم MCP أو بناء WebAssembly. عند كل دفع تشغّل منظومة CI أداة <code>cargo deny</code> بسياسة <code>deny.toml</code> التي تحظر <code>cmake</code> و<code>bindgen</code> و<code>cc</code> عبر أهداف سطح المكتب و<code>wasm32-unknown-unknown</code>، مع استثناء محصور وحيد لنظام نوافذ Wayland على سطح مكتب Linux في <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>هل يمكنني تقليص التبعيات باستخدام ميزات Cargo أو <code>ruoffice</code>؟</b></summary>
<br>
نعم. توفّر الحزمة العليا <code>rupdf</code> سبع رايات ميزات إضافية (<code>pdf</code> و<code>ebooks</code> و<code>office</code> و<code>ocr</code> و<code>barcode</code> و<code>js</code> و<code>sevenz</code>)، جميعها مفعّلة افتراضياً ومُحقّقة مع <code>--no-default-features</code> في CI. اعتمد مباشرة على الحزمة الخفيفة <code>ruoffice</code> (مع ميزة <code>pdf-export</code> الاختيارية) إذا كنت تحتاج فقط إلى مستندات Office والقوالب دون JS أو OCR أو باركود. وهي تغطّي DOCX وXLSX وPPTX وODT وODS وODP وHWPX وملفات DOC/XLS/PPT القديمة.
</details>

<details>
<summary><b>كيف يُقارن RuPDF مع MuPDF وPDFium وPoppler؟</b></summary>
<br>
على 572 ملف PDF ويب غير مرئي سابقاً من GovDocs1 وSafeDocs (1,031 صفحة)، حقّق RuPDF معدّل شذوذ بصري مستقل قدره <code>0.21%</code> وتوافقاً بنسبة <code>98.9%</code> مع MuPDF. ويعادل ذلك PDFium وhayro، متفوّقاً على MuPDF 1.28.7 (<code>0.42%</code>) وPoppler (<code>1.55%</code>). وبعد إزالة زمن إقلاع العملية، حلّ RuPDF في المركز الأول على 12 &times; 100 صفحة كتاب (<code>21.2 s</code> مقابل <code>21.5 s</code> لـ MuPDF و<code>23.8 s</code> لـ PDFium). وعلى 40 ملفاً متنوّعاً، أنجز المهمة في <code>12.4 s</code> وبقي ضمن ~10% من MuPDF وPDFium. كما عمل أسرع بـ 2.55&times; من سطر أوامر MuPDF على 8 خيوط (<code>3.1 s</code> مقابل <code>7.9 s</code>) وسجّل <code>0</code> أعطال عبر 3,000 ملف PDF تالف. راجع <a href="../benchmarks/index.md">الاختبارات المرجعية والتحقّق</a> للبيانات الكاملة والتحفّظات.
</details>

<details>
<summary><b>هل يكفي مدقّق PDF/A في RuPDF وحده للاعتماد الأرشيفي المُلزِم قانوناً؟</b></summary>
<br>
ليس وحده حالياً. يتحقّق مدقّق RuPDF من البنية النحوية وأبرز قواعد ISO 19005/14289، بما في ذلك مخططات وخصائص XMP، و<code>pdfaid</code>، و<code>Interpolate</code>، و<code>/F</code> و<code>/AP</code> للتعليقات، و<code>/CIDSet</code>، ودوال النقل، والشفافية، وإعادة ترميز LZW إلى Flate. وعند خلوّ الملف من الملاحظات يُبلغ بـ <i>"no issues detected by RuPDF's built-in checks"</i>. أما للامتثال الأرشيفي المُلزِم قانوناً، فشغّل أداة <a href="https://verapdf.org/"><code>veraPDF</code></a> الخارجية إلى جانب RuPDF.
</details>

<details>
<summary><b>كيف يحمي RuPDF الخوادم من ملفات PDF العدائية والتنقيح غير المكتمل؟</b></summary>
<br>
تمنع جميع الحزم الـ 20 في مساحة العمل استخدام الشيفرة غير الآمنة (<code>unsafe</code>) وتفرض قيود <code>Limits</code> وميزانيات الإلغاء التعاوني <code>CancelToken</code>. وتحدّ هذه القيود أبعاد الصور ونِسَب فكّ الضغط قبل تخصيص الذاكرة، وكائنات Form XObject المتداخلة، وعدد المحارف لكل صفحة، إلى جانب رايات CLI <code>--timeout &lt;secs&gt;</code> و<code>--strict-warnings</code>. على 16 ملف DoS عدائياً، بلغت ذروة ذاكرة التصيير في RuPDF <code>532 MB</code> مقابل <code>5.1 GB</code> في PDFium. وفي مسارات الخصوصية، نظّف <code>rupdf redact</code> عدد <code>36/39</code> موضع إخفاء، ويدعم <code>--scrub-attachments</code>، ويوحّد علامات الاقتباس والشرطات المطبعية. كما يعيد رمز الخروج <code>3</code> عند عدم العثور على مطابقات أو بقاء مرفقات غير مفحوصة.
</details>

<details>
<summary><b>ما المنصّات وروابط اللغات التي تتوفّر لها ثنائيات مبنية مسبقاً؟</b></summary>
<br>
ينشر كل إصدار على GitHub أرشيفات ومثبّتات جاهزة لأداة CLI وخادم MCP والعارض لأنظمة Windows (<code>x64</code>، <code>x86</code>، <code>arm64</code>) وmacOS (<code>arm64</code>، <code>x86_64</code>، <code>Universal2</code>) وLinux (<code>x86_64</code>، <code>aarch64</code>، <code>musl</code> ثابت، <code>i686</code>، <code>armv7</code>). وتضمّ الإصدارات أيضاً حزم SDK مشتركة وثابتة لـ C/C++، وحزم Python <code>cp39-abi3</code> wheels، وحزمة Android AAR بـ 4 معماريات، وحزمة Swift <code>RuPDF.xcframework</code> لأنظمة Apple iOS وmacOS. وتكتمل المنظومة بحزمة .NET 8 NuGet متعدّدة المعرّفات، وJava JAR مع ثنائيات JNI متعدّدة المنصّات، وحزمة <code>@rupdf/wasm</code> للويب وأدوات التجميع وNode.
</details>

<details>
<summary><b>ما هي رخصة RuPDF؟</b></summary>
<br>
يُرخَّص RuPDF بموجب <b>رخصة GNU Affero العمومية الإصدار 3.0 أو ما يليها (<code>AGPL-3.0-or-later</code>)</b>، بما يتوافق مع خطوط URW Base 35 المضمّنة (التي تحمل استثناء التضمين القياسي لملفات PostScript/PDF). تخضع جميع تبعيات Rust الخارجية للتحقّق مقابل قائمة سماح SPDX صريحة في <code>deny.toml</code> وهي موثّقة في <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ البناء من المصدر

يتطلّب Rust `1.93+` (القناة المستقرّة `stable` في [`rust-toolchain.toml`](../../rust-toolchain.toml)، إصدار 2024). لا يلزم أي مترجم C أو C++ لمكتبات Rust أو CLI أو خادم MCP أو بناء WebAssembly. على سطح مكتب Linux عند ترجمة `rupdf-viewer`، ثبّت ترويسات نوافذ النظام (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# تثبيت أداة CLI متعدّدة الاستدعاء، أو عارض سطح المكتب GPU، أو خادم MCP المعزول
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# التحقّق الكامل من مساحة العمل: التنسيق، clippy (-D warnings)، الاختبارات، فحوصات التراخيص والسياسات، والتوثيق
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>هيكل المشروع</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # إعدادات واختصارات Cargo
├── .github/
│   └── workflows/              # مسارات CI ومجموعة 1,017 ملف PDF وfuzz وخطّ الإصدار بـ 27 مهمة
├── apps/
│   └── webviewer/              # عارض متصفّح تفاعلي دون أطر عمل (@rupdf/wasm + RenderPool)
├── assets/                     # شعار Folded-Forge R المتّجهي وبطاقة الهوية البصرية
├── bindings/
│   ├── cpp/                    # واجهة C11 الثنائية (`rupdf_c`) + غلاف C++20 RAII بترويسة فقط (`rupdf.hpp`)
│   ├── csharp/                 # ربط .NET 8 C# جاهز لـ NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # حزمة SwiftPM (`Package.swift`) وغلاف Swift ومثال SwiftUI
│   ├── java/                   # ربط JNI لـ JVM 17+ وحزمة Android AAR بـ 4 معماريات ومثال Jetpack Compose
│   ├── python/                 # حزمة PyO3 wheel بلغة Pure Rust متوافقة مع `abi3-py39` (`rupdf`)
│   └── wasm/                   # حزمة WebAssembly + TypeScript SDK (`@rupdf/wasm`) و`RenderPool` لـ Web Worker
├── crates/                     # 20 حزمة Pure Rust في مساحة العمل خاضعة لـ `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 مرمّز باركود أحادي وثنائي الأبعاد بلغة Pure Rust + تصحيح الميل والضوضاء
│   ├── cli/                    # أداة CLI متعدّدة الاستدعاء `rupdf` بـ 43 أمراً فرعياً + `rupdf-raster`
│   ├── codec/                  # مرشّحات التدفّق، +15 مرمّز صور، وتشفير Pure Rust
│   ├── color/                  # إدارة ألوان ICC v2/v4، وفصل ألوان CMYK والألوان الخاصة، والطباعة الفوقية
│   ├── core/                   # الهندسة، والحدود، والإلغاء، والأرشيفات، وكشف +29 صيغة
│   ├── display/                # `Device` و`DisplayList` و`PagedDocument` المستقلة عن الصيغة
│   ├── font/                   # OpenType/CFF/Type 1، وتشكيل HarfRust، وخرائط Adobe CMaps، وتجزئة الخطوط
│   ├── js/                     # محرّك JavaScript معزول ومقنّن (`boa_engine`)
│   ├── mcp/                    # خادم Model Context Protocol عبر JSON-RPC 2.0 معزول (11 أداة)
│   ├── ocr/                    # OCR بلغة Pure Rust عبر `ocrs`/`rten` وSafetensors + ذكاء التخطيط/الرسوم/KV
│   ├── output/                 # 34 كاتب صيغ غير PDF (صور نقطية، TIFF، طباعة، EPS، SVG، Office، RAG)
│   ├── parity/                 # التكافؤ التفاضلي، ومجموعة PDF الواقعية، وبوابات veraPDF والتخطيط الخطّي
│   ├── pdf/                    # محرّك PDF 1.0-2.0 مستقلّ، وتحرير، وتنقيح، وتوقيع، ومعايير PDF/A/UA/X
│   ├── reflow/                 # `Story` لـ HTML5/CSS/Taffy، والكتب الإلكترونية، وOffice، وXPS/SVG/EPS/DjVu/OFD، وXFA
│   ├── render/                 # مصيّر برمجي بتغطية مساحة دقيقة، و`Pixmap`، وشرائط وتجانب
│   ├── ruoffice/               # واجهة Office خفيفة بلغة Pure Rust (`OfficeDocument`، القوالب، تصدير PDF)
│   ├── rupdf/                  # واجهة مظلّة موحّدة `Send + Sync` مع 7 ميزات Cargo معيارية
│   ├── stext/                  # النص المهيكل، وترتيب القراءة، وجداول بـ 5 استراتيجيات، وبحث ثلاثي/ضبابي
│   ├── viewer/                 # عارض سطح مكتب عبر المنصّات (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # التحقّق من مساحة العمل وأتمتة مجموعات الاختبار الخارجية
├── docs/
│   ├── images/                 # لافتات SVG متكيّفة للوضع الداكن والفاتح بشعار Folded-Forge
│   └── ...                     # بوابة توثيق بـ 25 صفحة على Read the Docs / Material for MkDocs وملفات README المترجمة
├── fuzz/                       # 13 هدف اختبار تعتيم libFuzzer معزولاً
├── packaging/                  # مثبّتات WiX MSI لـ Windows، وInfo.plist لـ macOS، وRPM/AppImage/Flatpak لـ Linux، وHomebrew وWinget وScoop
├── parity/                     # بيان ومرفقات مجموعة التكافؤ الخارجية المثبّتة ببصمة SHA-256
├── tools/                      # أدوات مساعدة للمقارنة التفاضلية
├── .readthedocs.yaml           # إعدادات Read the Docs v2
├── Cargo.toml                  # بيان مساحة العمل ذات الـ 20 حزمة وقواعد forbid(unsafe_code)
├── CONTRIBUTING.md             # قواعد التنفيذ المستقلّ وقائمة التحقّق لطلبات الدمج
├── LICENSE                     # رخصة GNU Affero العمومية الإصدار 3.0 أو ما يليها
├── THIRD_PARTY_NOTICES.md      # نسب كامل للتبعيات والخطوط وخرائط CMap وقوائم المحارف
├── deny.toml                   # سياسة صفر بناء C/C++ وقائمة سماح تراخيص SPDX
├── mkdocs.yml                  # إعدادات Material for MkDocs (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # سلسلة أدوات Rust المستقرّة المثبّتة مع مكوّنات rustfmt وclippy
```

</details>

---

<a id="credits"></a>

## 📜 الشكر والترخيص

RuPDF تنفيذ مستقلّ. يدرس المساهمون المواصفات المفتوحة والمحرّكات الراسخة دون نسخ أي شيفرة. تتوفّر قواعد المساهمة الكاملة في [`CONTRIBUTING.md`](../../CONTRIBUTING.md)، ونسب جميع حزم الأطراف الثالثة والخطوط وخرائط CMap وقوائم المحارف في [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). كما تُستضاف بوابة التوثيق الكاملة للمستخدمين وواجهات API على **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (المصدر في [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)** و**[read-fonts وskrifa](https://github.com/googlefonts/fontations)** و**[fontique](https://github.com/linebender/parley)** لتشكيل خطوط OpenType وفكّ ترميز المخططات واكتشاف خطوط النظام بلغة Pure Rust.
- **[html5ever](https://github.com/servo/html5ever)** و**[Taffy](https://github.com/DioxusLabs/taffy)** و**[comrak](https://github.com/kivikakk/comrak)** لتخطيط HTML5 وCSS Flexbox/Grid وCommonMark.
- **[ocrs وrten](https://github.com/robertknight/ocrs)** للتعرّف الضوئي العصبي المحلي بلغة Pure Rust، و**[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** للعرض الأصلي ببطاقة الرسوميات وإتاحة الوصول لقارئات الشاشة.
- **خطوط URW Base 35** (برخصة `AGPL-3.0-or-later` مع استثناء الخطوط) و**موارد Adobe CMap وقائمة المحارف** (برخصة 3-Clause BSD).

مرخّص بموجب **رخصة GNU Affero العمومية الإصدار 3.0 أو ما يليها (`AGPL-3.0-or-later`)**. راجع [`LICENSE`](../../LICENSE) للاطلاع على النص الكامل.
