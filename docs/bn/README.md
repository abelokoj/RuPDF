<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>ভাষা:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### দ্রুত। নিরাপদ। সম্পূর্ণ Pure Rust।

**RuPDF পিডিএফ ফাইল পড়ে, রেন্ডার করে, সম্পাদনা করে, স্বাক্ষর করে এবং স্থায়ীভাবে রিড্যাক্ট করে।** এটি Office স্যুট, ই-বুক, ভেক্টর গ্রাফিক্স এবং ছবিকে ৩৫টির বেশি আউটপুট ফরম্যাটে রূপান্তরও করে। শূন্য C বা C++ ডিপেন্ডেন্সিসহ একটি একক Pure Rust ইঞ্জিনে সবকিছু অফলাইনে চলে CLI, ডেস্কটপ ভিউয়ার, ব্রাউজার WebViewer, MCP সার্ভার এবং ছয়টি ল্যাঙ্গুয়েজ বাইন্ডিং জুড়ে।

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="রিলিজ v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android এবং WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI অবস্থা"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code নিষিদ্ধ"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="২৯+ ইনপুট এবং ৩৫+ আউটপুট ফরম্যাট"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="ডকুমেন্টেশন"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="লাইসেন্স AGPL-3.0-or-later"></a>

<a href="#download">ডাউনলোড</a> · <a href="#quickstart">কুইকস্টার্ট</a> · <a href="#features">বৈশিষ্ট্য</a> · <a href="#independent-benchmarks">বেঞ্চমার্ক</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">নিরাপত্তা</a> · <a href="#build-it-yourself">বিল্ড</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.3 ডাউনলোড করুন"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="ডকুমেন্টেশন পড়ুন"></a>

</div>

---

> **বিটা অবস্থা (`v0.1.0-beta.3`):** মূল্যায়ন, রেন্ডারিং, রূপান্তর, টেক্সট নিষ্কাশন এবং যাচাইযোগ্য পাইপলাইনের জন্য প্রস্তুত। আইনগতভাবে বাধ্যতামূলক PDF/A আর্কাইভাল সার্টিফিকেশনের জন্য RuPDF-এর পাশাপাশি বাহ্যিক [`veraPDF`](https://verapdf.org/) চালান। [পরিচিত সীমাবদ্ধতা](../reference/known-limits.md), [সমস্যা সমাধান](../guides/troubleshooting.md) এবং [`CHANGELOG.md`](../../CHANGELOG.md) পড়ুন। ডকুমেন্টেশন পাবেন **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** ঠিকানায় (মিরর ঠিকানা [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/))।

<a id="download"></a><a id="install"></a>

## 📥 কোন ফাইলটি ডাউনলোড করবেন?

**[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** থেকে যাচাইকৃত **`v0.1.0-beta.3`** বাইনারি এবং `SHA256SUMS.txt` সংগ্রহ করুন (বিটা চলাকালীন crates.io, PyPI, npm, NuGet ও Maven Central রেজিস্ট্রিগুলো এখনো চালু হয়নি):

| আপনার লক্ষ্য | এই ফাইলটি নিন (`v0.1.0-beta.3`) | এরপর যা করবেন |
|---|---|---|
| **Windows ডেস্কটপ ভিউয়ার** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | ইনস্টলার চালান (`x86` এবং `arm64` সংস্করণও আছে) |
| **Windows কমান্ড লাইন** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | ইনস্টলার চালান, তারপর টার্মিনাল খুলে `rupdf --version` চালান |
| **macOS ডেস্কটপ ভিউয়ার** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | `.dmg` খুলে `RuPDF Viewer` টেনে Applications-এ রাখুন |
| **macOS কমান্ড লাইন** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | আনপ্যাক করে `rupdf` আপনার `PATH`-এ রাখুন |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` চালান |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` চালান |
| **পুরোনো Linux / Alpine / কন্টেইনার** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | আনপ্যাক করে সরাসরি চালান (কোনো ডায়নামিক লাইব্রেরি নির্ভরতা নেই) |
| **Python 3.9+ (`pyrupdf`)** | আপনার OS-এর জন্য `pyrupdf-0.1.0b3-cp39-abi3-*.whl` | `pip install --find-links . pyrupdf --pre` চালান (`rupdf` ইনস্টল **করবেন না**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` চালান |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | classpath-এ যোগ করুন (সংযুক্ত JNI লাইব্রেরি স্বয়ংক্রিয়ভাবে এক্সট্র্যাক্ট ও ক্যাশ করে) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | `app/libs/`-এ রাখুন (৪টি ABI-ই অন্তর্ভুক্ত) |
| **Apple iOS ও macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | আনজিপ করে স্থানীয় Swift Package ডিপেন্ডেন্সি হিসেবে যোগ করুন |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | আনপ্যাক করে ভেতরের টারবলের ওপর `npm install` চালান |

C/C++ SDK, Cargo ফিচার এবং প্যাকেজ-ম্যানেজার টেমপ্লেটের জন্য সম্পূর্ণ [ইনস্টলেশন গাইড](../getting-started/installation.md) দেখুন।

<a id="quickstart"></a>

## ⚡ ৩-কমান্ড কুইকস্টার্ট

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

## ✨ RuPDF-এ যা যা রয়েছে

| ক্ষেত্র | মূল বৈশিষ্ট্য |
|---|---|
| 🖼️ **রেন্ডারিং ও দর্শন** | Pure Rust সফটওয়্যার রাস্টারাইজার, ICC v2/v4 রঙ ব্যবস্থাপনা, CMYK ওভারপ্রিন্ট, ৬০০+ DPI ব্যান্ডেড স্ট্রিমিং (`rupdf raster`), নেটিভ GPU ডেস্কটপ ভিউয়ার (`rupdf-viewer`), এবং ফ্রেমওয়ার্ক-মুক্ত ব্রাউজার WebViewer (`apps/webviewer/`)। |
| 🔄 **২৯+ ইনপুট থেকে ৩৫+ আউটপুট** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, পুরোনো DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, কমিক এবং ১৫টির বেশি ইমেজ কোডেক খুলুন। `--preset <archive\|print\|web\|rag\|editable>` দিয়ে PDF, EPS, SVG, ছবি, প্রিন্ট স্ট্রিম, Markdown, Office বা EPUB-এ রপ্তানি করুন। |
| ✍️ **সম্পাদনা, ফর্ম ও স্বাক্ষর** | অপরিবর্তনীয় স্ন্যাপশট সম্পাদনা, AcroForms, CSV/JSON `multifill`, XFDF/FDF, অপসারণযোগ্য স্ট্যাম্প ও Bates নম্বর, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD ইনভয়েস, এবং SHA-256 PAdES / Ed25519 স্বাক্ষর। |
| 🔍 **টেক্সট, টেবিল, OCR ও RAG** | পৃষ্ঠাভিত্তিক পঠন-ক্রম টেক্সট নিষ্কাশন (`--order <auto\|stream\|layout\|visual\|tags>`), ৫-কৌশলী টেবিল শনাক্তকরণ, শিরোনাম-সচেতন RAG চাঙ্ক (`rupdf chunks`), ট্রাইগ্রাম ও ফাজি অনুসন্ধান, অফলাইন Pure Rust OCR (`ocrs`/`rten`), এবং ২১টি বারকোড সিম্বোলজি। |
| 🔐 **প্রকৃত রিড্যাকশন ও সুরক্ষা** | কন্টেন্ট-স্ট্রিম, পিক্সেল, লিংক-ডেস্টিনেশন, স্ট্রিম-ফর্ম, OCG, পৃষ্ঠা-লেবেল ও JPEG মেটাডেটা মুছে ফেলার পাশাপাশি সংরক্ষণের পর বাধ্যতামূলক পুনরায় খুলে যাচাইকরণ। ওয়ার্কস্পেস-জুড়ে `#![forbid(unsafe_code)]`, `--timeout` এবং `--strict-warnings`। |
| 🧩 **মডুলার ক্রেট, MCP ও SDK** | একীভূত `rupdf` ক্রেট (৭টি ঐচ্ছিক Cargo ফিচার), হালকা `ruoffice` Office ক্রেট, ৪৩-সাবকমান্ড CLI, ১১-টুল স্যান্ডবক্সড MCP সার্ভার (`rupdf-mcp`), সাথে C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift এবং `@rupdf/wasm`। |

---

<a id="independent-benchmarks"></a>

## 📊 স্বাধীন বেঞ্চমার্ক (`v0.1.0-beta.2`, ৩০ ডিসেম্বর ২০২৬)

একটি স্বাধীন নিরীক্ষায় ৩০ ডিসেম্বর ২০২৬ তারিখে প্রকাশিত **`v0.1.0-beta.2`** বাইনারি পরিমাপ করা হয় (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI আনকম্প্রেসড, ভিন্নভাবে উল্লেখ না থাকলে একক থ্রেড)। আস্থা ব্যবধান, নির্ভুলতা সারণি ও CI গেটের জন্য [বেঞ্চমার্ক ও যাচাইকরণ](../benchmarks/index.md) এবং সম্পূর্ণ সীমাবদ্ধতার জন্য [পরিচিত সীমাবদ্ধতা](../reference/known-limits.md) পড়ুন।

| বেঞ্চমার্ক | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | মন্তব্য ও `v0.1.0-beta.3` হালনাগাদ |
|---|---|---|---|---|
| **১২টি দীর্ঘ বই** (১,২০০ পৃষ্ঠা, শুধু কাজ) | **`19.8 s`** | `23.4 s` | `23.2 s` | দ্রুততম মোট সময় (`beta.1` `22.4 s`, hayro `34.4 s`)। প্রতি বইয়ে MuPDF-এর প্রায় সমান (`0.98` অনুপাত) |
| **৪০টি মিশ্র ফাইল, শুধু কাজ** (&le;৮ পৃষ্ঠা, চলমান) | `9.65 s` | `10.17 s` | **`9.08 s`** | `beta.1` (`10.94 s`) থেকে `12%` দ্রুত। শীর্ষ তিনটির মধ্যে পরিসংখ্যানগত সমতা |
| **৪০টি মিশ্র ফাইল, ১ স্টার্ট/ফাইল** (CLI স্ক্রিপ্ট) | **`9.90 s`** | `10.36 s` | `11.49 s` | PDFium-এর বিপরীতে প্রতি-ফাইল অনুপাত `0.77`, MuPDF-এর বিপরীতে `1.05` |
| **মাল্টি-থ্রেডেড** (৩০০ পৃষ্ঠা, ৮ থ্রেড, শুধু CLI) | **`2.69 s`** | `8.51 s` | একক-থ্রেড | ১-থ্রেড `7.29 s` বনাম MuPDF `10.2 s`। MuPDF C লাইব্রেরি ব্যবহারকারীরা সরাসরি পৃষ্ঠা সমান্তরাল করতে পারেন |
| **স্টার্ট-আপ** (খালি পৃষ্ঠা / মানক PDF ফন্ট) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3` অন্য অনুপস্থিত হোস্ট ফন্টে কোল্ড ডিস্ক-স্ক্যান বিলম্ব দূর করে (`T-06`) |
| **ওয়েব টেক্সট রিকল** (২৫৪ ফাইল, শব্দ / ক্রমসহ) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | ১০টি টুলের মধ্যে সর্বোচ্চ শব্দ রিকল (এই কর্পাস `beta.2` সংশোধনে দিকনির্দেশনা দিয়েছে)। `beta.3` পঠন-ক্রম উন্নত করে (`T-11`) |
| **ক্ষতিগ্রস্ত PDF** (৫,২০০ নতুন ক্ষতিগ্রস্ত ফাইল) | **`0` ক্র্যাশ / `0` হ্যাং** (`4,521` খোলা) | `0` ক্র্যাশ (`2` &gt;15 s) | `0` ক্র্যাশ (`4` &gt;15 s) | Poppler `3` ক্র্যাশ, hayro `1,001` ক্র্যাশ। শুধু RuPDF-এ খোলা ফাইলের `36%` সতর্কতাসহ খালি রেন্ডার হয় |
| **দৃশ্যমান নির্ভুলতা** (৭১১ নতুন / ৫৭২ পরিচিত ফাইল) | `1.59%` / `0.42%` *(CMYK রিগ্রেশন)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | `beta.2`-এর নতুন ১৫টি বিচ্যুতির সবগুলোই হালকা CMYK টিন্ট থেকে এসেছে (`beta.1`-এ `0`)। `beta.3`-এ সংশোধিত (`T-02`) |
| **PDF/A ও PDF/UA** (সম্পূর্ণ `veraPDF` কর্পাস) | `965/1,333` PDF/A (`72%`), `79/240` PDF/UA | — | — | `8%` PDF/A মিথ্যা সতর্কতা। `beta.3` কনভার্টার স্ব-যাচাই, `/AP` ফন্ট পরীক্ষা ও শীর্ষ নিয়ম যোগ করে (`T-04`, `T-05`) |
| **স্বাক্ষর ও রিড্যাকশন** | **`21/21`** স্বাক্ষর, `34/39` পুরোনো গোপন তথ্য | — | — | `pyHanko 0.38.2`-এর সমতুল্য। `beta.3` নতুন পরীক্ষিত ৩টি নীরব রিড্যাকশন লিক বন্ধ করে (`T-03`) ও ফ্ল্যাট প্লট সীমা ১০ লাখে তোলে (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 দ্রুত কোড উদাহরণ

### Rust (`rupdf` ও `ruoffice`, Edition 2024, MSRV 1.93)

বিটা চলাকালীন ক্রেটগুলো এখনো crates.io-তে প্রকাশিত হয়নি, তাই পিনকৃত Git রিলিজ ট্যাগের ওপর নির্ভর করুন:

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

আনুষ্ঠানিক প্যাকেজের নাম **`pyrupdf`** (`rupdf` নয়, কারণ PyPI-তে সেটি একটি ভিন্ন প্রকল্পের নামে নিবন্ধিত)। ডাউনলোড করা wheel ফাইলটি `pip install --find-links . pyrupdf --pre` দিয়ে ইনস্টল করুন:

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

### সকল ল্যাঙ্গুয়েজ বাইন্ডিং ও মাইগ্রেশন গাইড

| ইকোসিস্টেম | দ্রুত শুরু | ডকুমেন্টেশন |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Python রেফারেন্স](../reference/python.md) · [PyMuPDF থেকে স্থানান্তর](../migration/from-pymupdf.md) |
| **WASM / TS ও WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM ও TS রেফারেন্স](../reference/wasm-typescript.md) |
| **C11 ও C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ ও C# রেফারেন্স](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C, C++ ও C# রেফারেন্স](../reference/c-cpp-csharp.md) |
| **Java, Android ও iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java, Android ও iOS](../reference/java-android.md) |
| **অন্যান্য টুল থেকে স্থানান্তর** | পাশাপাশি CLI এবং API তুলনা সারণি | [MuPDF থেকে](../migration/from-mupdf.md) · [PDFium, Poppler ও qpdf থেকে](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 নিরাপত্তা ও সুরক্ষা

- **১০০% নিরাপদ Rust ইঞ্জিন।** ওয়ার্কস্পেসের ২০টি ক্রেটই `#![forbid(unsafe_code)]` প্রয়োগ করে, এবং `cargo deny` মূল ইঞ্জিন, CLI, MCP ও WebAssembly টার্গেট জুড়ে `cc`, `cmake` ও `bindgen` নিষিদ্ধ করে।
- **সীমিত রিসোর্স ও কঠোর সতর্কতা।** দৃঢ় `Limits`, ফ্ল্যাট (`1,000,000`) ও নেস্টেড (`4,096`) Form XObject সীমা, `--timeout <secs>`, `--max-form-expansions` এবং `--strict-warnings` ক্ষতিকর ইনপুট থেকে সার্ভারকে রক্ষা করে।
- **যাচাইকৃত রিড্যাকশন ও গোপনীয় রিপোর্টিং।** `rupdf redact` কন্টেন্ট স্ট্রিম, পিক্সেল, লিংক টার্গেট, স্ট্রিম ফর্ম মান, OCG নাম, পৃষ্ঠা লেবেল, JPEG মন্তব্য ও ঐচ্ছিক `--scrub-attachments` মুছে ফেলে। এরপর `0` এক্সিটের আগে এটি সংরক্ষিত ফাইল পুনরায় খুলে স্ক্যান করে। [`SECURITY.md`](../../SECURITY.md)-এর মাধ্যমে গোপনীয়ভাবে নিরাপত্তা ত্রুটি জানান এবং সম্পূর্ণ [নিরাপত্তা ও সুরক্ষা মডেল](../reference/security-and-safety.md) পড়ুন।

---

<a id="build-it-yourself"></a>

## ⚙️ সোর্স থেকে বিল্ড করুন

মূল লাইব্রেরি, CLI, MCP বা WebAssembly-র জন্য কোনো C বা C++ কম্পাইলার ছাড়াই Rust `1.93+` ([`rust-toolchain.toml`](../../rust-toolchain.toml)-এ `stable` চ্যানেল, Edition 2024) প্রয়োজন। Linux ডেস্কটপে `rupdf-viewer` কম্পাইল করার সময় সিস্টেম উইন্ডোয়িং হেডার ইনস্টল করুন (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)।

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

## 📜 ডকুমেন্টেশন, কৃতিত্ব ও লাইসেন্স

- **ডকুমেন্টেশন:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (Read the Docs মিরর **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)** ঠিকানায়, সোর্স [`docs/index.md`](../index.md)-এ)।
- **প্রকল্প পরিচালনা:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) এবং [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)।
- **প্রধান ওপেন-সোর্স ডিপেন্ডেন্সি:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts ও skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs ও rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (`AGPL-3.0-or-later` Font Exception-সহ), এবং Adobe CMap Resources & Glyph List (3-Clause BSD)।

**GNU Affero General Public License v3.0 বা পরবর্তী সংস্করণ (`AGPL-3.0-or-later`)**-এর অধীনে লাইসেন্সকৃত। পূর্ণ পাঠ্যের জন্য [`LICENSE`](../../LICENSE) দেখুন।
