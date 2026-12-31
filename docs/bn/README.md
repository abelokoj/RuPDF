<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>ভাষা:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### দ্রুত। নিরাপদ। সম্পূর্ণ Pure Rust।

**RuPDF পিডিএফ ফাইল পড়ে, রেন্ডার করে, সম্পাদনা করে, স্বাক্ষর করে এবং স্থায়ীভাবে রিড্যাক্ট করে।** এটি Office স্যুট, ই-বুক, ভেক্টর গ্রাফিক্স এবং ছবিকে ৩৫টির বেশি আউটপুট ফরম্যাটে রূপান্তরও করে। শূন্য C বা C++ ডিপেন্ডেন্সিসহ একটি একক Pure Rust ইঞ্জিনে সবকিছু অফলাইনে চলে CLI, ডেস্কটপ ভিউয়ার, ব্রাউজার WebViewer, MCP সার্ভার এবং ছয়টি ল্যাঙ্গুয়েজ বাইন্ডিং জুড়ে।

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="রিলিজ v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android এবং WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI অবস্থা"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code নিষিদ্ধ"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="২৯+ ইনপুট এবং ৩৫+ আউটপুট ফরম্যাট"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="ডকুমেন্টেশন"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="লাইসেন্স AGPL-3.0-or-later"></a>

<a href="#download">ডাউনলোড</a> · <a href="#quickstart">কুইকস্টার্ট</a> · <a href="#features">বৈশিষ্ট্য</a> · <a href="#independent-benchmarks">বেঞ্চমার্ক</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">নিরাপত্তা</a> · <a href="#build-it-yourself">বিল্ড</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.4 ডাউনলোড করুন"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="ডকুমেন্টেশন পড়ুন"></a>

</div>

---

> **বিটা অবস্থা (`v0.1.0-beta.4`):** মূল্যায়ন, রেন্ডারিং, রূপান্তর, টেক্সট নিষ্কাশন এবং যাচাইযোগ্য পাইপলাইনের জন্য প্রস্তুত। আইনগতভাবে বাধ্যতামূলক PDF/A আর্কাইভাল সার্টিফিকেশনের জন্য RuPDF-এর পাশাপাশি বাহ্যিক [`veraPDF`](https://verapdf.org/) চালান। [পরিচিত সীমাবদ্ধতা](../reference/known-limits.md), [সমস্যা সমাধান](../guides/troubleshooting.md) এবং [`CHANGELOG.md`](../../CHANGELOG.md) পড়ুন। ডকুমেন্টেশন পাবেন **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** ঠিকানায় (মিরর ঠিকানা [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/))।

<a id="download"></a><a id="install"></a>

## 📥 কোন ফাইলটি ডাউনলোড করবেন?

**[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** থেকে যাচাইকৃত **`v0.1.0-beta.4`** বাইনারি এবং `SHA256SUMS.txt` সংগ্রহ করুন (বিটা চলাকালীন crates.io, PyPI, npm, NuGet ও Maven Central রেজিস্ট্রিগুলো এখনো চালু হয়নি):

| আপনার লক্ষ্য | এই ফাইলটি নিন (`v0.1.0-beta.4`) | এরপর যা করবেন |
|---|---|---|
| **Windows ডেস্কটপ ভিউয়ার** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | ইনস্টলার চালান (`x86` এবং `arm64` সংস্করণও আছে) |
| **Windows কমান্ড লাইন** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | ইনস্টলার চালান, তারপর টার্মিনাল খুলে `rupdf --version` চালান |
| **macOS ডেস্কটপ ভিউয়ার** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | `.dmg` খুলে `RuPDF Viewer` টেনে Applications-এ রাখুন |
| **macOS কমান্ড লাইন** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | আনপ্যাক করে `rupdf` আপনার `PATH`-এ রাখুন |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` চালান (`arm64` সংস্করণও আছে) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` চালান (`aarch64` সংস্করণও আছে) |
| **পুরোনো Linux / Alpine / কন্টেইনার** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | আনপ্যাক করে সরাসরি চালান (কোনো ডায়নামিক লাইব্রেরি নির্ভরতা নেই) |
| **Python 3.9+ (`pyrupdf`)** | আপনার OS-এর জন্য `pyrupdf-0.1.0b4-cp39-abi3-*.whl` | `pip install --find-links . pyrupdf --pre` চালান (`rupdf` ইনস্টল **করবেন না**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` চালান |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | classpath-এ যোগ করুন (সংযুক্ত JNI লাইব্রেরি স্বয়ংক্রিয়ভাবে এক্সট্র্যাক্ট ও ক্যাশ করে) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | `app/libs/`-এ রাখুন (৪টি ABI-ই অন্তর্ভুক্ত) |
| **Apple iOS ও macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | আনজিপ করে স্থানীয় Swift Package ডিপেন্ডেন্সি হিসেবে যোগ করুন |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | আনপ্যাক করে ভেতরের টারবলের ওপর `npm install` চালান |

`v0.1.0-beta.2` থেকে Debian `.deb` আপগ্রেড করতে একবার `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb` চালাতে হবে। প্যাকেজ মেটাডেটায় `0.1.0~beta.4` ব্যবহৃত হয়েছে যাতে চূড়ান্ত `0.1.0` নির্বিঘ্নে আপগ্রেড হয়। C/C++ SDK, Cargo ফিচার এবং প্যাকেজ-ম্যানেজার টেমপ্লেটের জন্য সম্পূর্ণ [ইনস্টলেশন গাইড](../getting-started/installation.md) দেখুন।

<a id="quickstart"></a>

## ⚡ ৩-কমান্ড কুইকস্টার্ট

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text or Markdown
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and all embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF-এ যা যা রয়েছে

<p align="center"><a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="এম্বেড করা ভেক্টর স্ক্যাটার প্লটসহ একটি বৈজ্ঞানিক PDF প্রদর্শনকারী RuPDF GPU ডেস্কটপ ভিউয়ারের প্রিভিউ" width="880"></a></p>

| ক্ষেত্র | মূল বৈশিষ্ট্য |
|---|---|
| 🖼️ **রেন্ডারিং ও দর্শন** | Pure Rust সফটওয়্যার রাস্টারাইজার, ICC v2/v4 রঙ ব্যবস্থাপনা, CMYK ওভারপ্রিন্ট, ৬০০+ DPI ব্যান্ডেড স্ট্রিমিং (`rupdf raster`), নেটিভ GPU ডেস্কটপ ভিউয়ার (`rupdf-viewer`), এবং ফ্রেমওয়ার্ক-মুক্ত ব্রাউজার WebViewer (`apps/webviewer/`)। |
| 🔄 **২৯+ ইনপুট থেকে ৩৫+ আউটপুট** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, পুরোনো DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, কমিক এবং ১৫টির বেশি ইমেজ কোডেক খুলুন। `--preset <archive\|print\|web\|rag\|editable>` দিয়ে PDF, EPS, SVG, ছবি, প্রিন্ট স্ট্রিম, Markdown, Office বা EPUB-এ রপ্তানি করুন। |
| ✍️ **সম্পাদনা, ফর্ম ও স্বাক্ষর** | অপরিবর্তনীয় স্ন্যাপশট সম্পাদনা, AcroForms, CSV/JSON `multifill`, XFDF/FDF, অপসারণযোগ্য স্ট্যাম্প ও Bates নম্বর, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD ইনভয়েস, এবং SHA-256 PAdES / Ed25519 স্বাক্ষর। |
| 🔍 **টেক্সট, টেবিল, OCR ও RAG** | পৃষ্ঠাভিত্তিক পঠন-ক্রম টেক্সট নিষ্কাশন (`--order <auto\|stream\|layout\|visual\|tags>`), ৫-কৌশলী টেবিল শনাক্তকরণ, শিরোনাম-সচেতন RAG চাঙ্ক (`rupdf chunks`), ট্রাইগ্রাম ও ফাজি অনুসন্ধান, অফলাইন Pure Rust OCR (`ocrs`/`rten`), এবং ২১টি বারকোড সিম্বোলজি। |
| 🔐 **প্রকৃত রিড্যাকশন ও সুরক্ষা** | কন্টেন্ট-স্ট্রিম, পিক্সেল, লিংক-ডেস্টিনেশন, স্ট্রিম-ফর্ম, OCG, পৃষ্ঠা-লেবেল, JPEG মেটাডেটা এবং সম্পূর্ণ সংযুক্তি মুছে ফেলার পাশাপাশি স্ট্রিং, অ-মানক PDF নাম ও স্ট্রিম জুড়ে সংরক্ষণ-পরবর্তী বাধ্যতামূলক যাচাইকরণ। ওয়ার্কস্পেস-জুড়ে `#![forbid(unsafe_code)]`, `--timeout` এবং `--strict-warnings`। |
| 🧩 **মডুলার ক্রেট, MCP ও SDK** | একীভূত `rupdf` ক্রেট (৭টি ঐচ্ছিক Cargo ফিচার), হালকা `ruoffice` Office ক্রেট, ৪৩-সাবকমান্ড CLI, ১১-টুল স্যান্ডবক্সড MCP সার্ভার (`rupdf-mcp`), সাথে C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift এবং `@rupdf/wasm`। |

---

<a id="independent-benchmarks"></a>

## 📊 স্বাধীন বেঞ্চমার্ক (`v0.1.0-beta.3`, ৩০ ডিসেম্বর ২০২৬)

একটি স্বাধীন নিরীক্ষায় ৩০ ডিসেম্বর ২০২৬ তারিখে প্রকাশিত **`v0.1.0-beta.3`** বাইনারি পরিমাপ করা হয় (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI আনকম্প্রেসড, ভিন্নভাবে উল্লেখ না থাকলে একক থ্রেড)। আস্থা ব্যবধান, সম্পূর্ণ সারণি ও `v0.1.0-beta.4` পারফরম্যান্স পরিবর্তনের জন্য [বেঞ্চমার্ক ও যাচাইকরণ](../benchmarks/index.md) এবং সীমাবদ্ধতার জন্য [পরিচিত সীমাবদ্ধতা](../reference/known-limits.md) পড়ুন।

| বেঞ্চমার্ক | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | মন্তব্য ও `v0.1.0-beta.4` হালনাগাদ |
|---|---|---|---|---|
| **দৃশ্যমান নির্ভুলতা** (১,৫০৯ ফাইল, ২,২৫২ পরীক্ষা) | **`0 / 2,252` (`0.00%`)** | `24 / 2,303` | `3 / 2,294` | ২২৬টি অদেখা GovDocs1 ফাইলে `0 / 355` (Xpdf-এর সাথে যৌথভাবে #1, `beta.2`-এর তুলনায় শূন্য অবনতি) |
| **দীর্ঘ বই** (১২ পরিচিত / ১০ নতুন, ১ স্টার্ট/ফাইল) | **`19.1 s`** / **`14.5 s`** | `21.8 s` / `22.4 s` | `22.8 s` / `19.6 s` | সর্বনিম্ন মোট সময় (hayro `32.8 s` / `26.1 s`)। শুধু কাজের মোট সময় `18.9 s` / `14.2 s` |
| **মিশ্র ফাইল** (৪০ পরিচিত / ৪০ নতুন, ১ স্টার্ট/ফাইল) | **`9.8 s`** / **`9.4 s`** | `10.1 s` / `10.2 s` | `11.4 s` / `10.2 s` | শুধু কাজে PDFium `8.9 s` / `7.7 s`, RuPDF `9.3 s` / `8.5 s` ও MuPDF `9.9 s` / `10.0 s`। `beta.4` প্যাকড ১-বিট স্ক্যান (`U-08`) ও দ্রুত `1:1`/ভেক্টর পাথ যুক্ত করে |
| **মাল্টি-থ্রেডেড** (৩০০ পৃষ্ঠা, ৮ থ্রেড, CLI) | **`2.63 s`** | `8.89 s` | একক-থ্রেড | ১-থ্রেডে `7.15 s` বনাম MuPDF `10.2 s`। `beta.4` ডায়নামিক ওয়ার্ক-স্টিলিং এবং ব্যান্ডেড একক-পৃষ্ঠা থ্রেডিং যোগ করে |
| **টেক্সট গতি** (৪০ পরিচিত / ৪০ নতুন ফাইল) | `2.39 s` / `2.86 s` | `2.19 s` / **`1.80 s`** | `4.06 s` / `3.73 s` | `beta.3` টেক্সট কমান্ডে OS ফন্ট অনুসন্ধান করত (`U-07`)। `beta.4` `skip_system_fonts`, `skip_images_and_clips` ও Base 35 উপনাম সক্রিয় করে |
| **ওয়েব টেক্সট রিকল** (২৫৪ ফাইল, শব্দ / ক্রম) | **`97.98%`** / `93.58%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | `--order stream` স্কোর `95.86%` (`beta.4` কলাম/লাইন ক্রম এবং হাইফেন সংযুক্তি পরিমার্জন করে, `U-10`) |
| **ক্ষতিগ্রস্ত PDF** (৪,৪০০ নতুন ক্ষতিগ্রস্ত ফাইল) | **`0` ক্র্যাশ / `0` হ্যাং** (`3,835` খোলা) | `0` ক্র্যাশ (`1` &gt;15 s) | `0` ক্র্যাশ (`2` &gt;15 s) | hayro `805` ক্র্যাশ, Poppler `10` &gt;15 s। শুধু RuPDF-এ খোলা ফাইলের `39%` সতর্কতাসহ খালি রেন্ডার হয় |
| **প্রিন্টিং রঙ** (৫০০ CMYK প্যাচ, CIE76) | গড় `2.8` | গড় **`0.2`** | গড় `0.7` | `beta.2`-এর `5.8` থেকে উন্নত (Poppler `5.0`)। `beta.4` `< 1.0` লক্ষ্যে 4D কোটেড-পেপার CMYK LUT-এ উন্নীত করে |
| **PDF/A ও PDF/UA** (সম্পূর্ণ `veraPDF` কর্পাস) | `1,026/1,333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` PDF/A মিথ্যা সতর্কতা এবং **`10/10`** রূপান্তরিত+স্বাক্ষরিত ফাইল `veraPDF` উত্তীর্ণ। `beta.4` ৭টি কনভার্টার যাচাই ও প্রধান বাদ পড়া নিয়ম যোগ করে (`U-03`, `U-09`) |
| **স্বাক্ষর, রিড্যাকশন ও প্লট** | **`18/18`** স্বাক্ষর, `35/39` পুরোনো গোপন তথ্য | — | — | `beta.4` `--scrub-attachments`-এ সব সংযুক্তি মুছে দেয় (`U-04`), অ-মানক PDF নাম যাচাই করে (`U-06`) এবং নেস্টেড LaTeX/Typst প্লট ঠিক করে (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 দ্রুত কোড উদাহরণ

### Rust (`rupdf` ও `ruoffice`, Edition 2024, MSRV 1.93)

বিটা চলাকালীন ক্রেটগুলো এখনো crates.io-তে প্রকাশিত হয়নি, তাই পিনকৃত Git রিলিজ ট্যাগের ওপর নির্ভর করুন:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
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
| **Java, Android ও iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android ও iOS](../reference/java-android.md) |
| **অন্যান্য টুল থেকে স্থানান্তর** | পাশাপাশি CLI এবং API তুলনা সারণি | [MuPDF থেকে](../migration/from-mupdf.md) · [PDFium, Poppler ও qpdf থেকে](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 নিরাপত্তা ও সুরক্ষা

- **১০০% নিরাপদ Rust ইঞ্জিন।** ওয়ার্কস্পেসের ২০টি ক্রেটই `#![forbid(unsafe_code)]` প্রয়োগ করে, এবং `cargo deny` মূল ইঞ্জিন, CLI, MCP ও WebAssembly টার্গেট জুড়ে `cc`, `cmake` ও `bindgen` নিষিদ্ধ করে।
- **সীমিত রিসোর্স ও কঠোর সতর্কতা।** দৃঢ় `Limits`, ফ্ল্যাট ও নেস্টেড (`1,000,000`) Form XObject সীমা এবং `4,096` অ্যামপ্লিফায়েড রিকার্শন গার্ড, `--timeout <secs>`, `--max-form-expansions` ও `--strict-warnings` ক্ষতিকর ইনপুট থেকে সার্ভারকে রক্ষা করে।
- **যাচাইকৃত রিড্যাকশন ও গোপনীয় রিপোর্টিং।** `rupdf redact` কন্টেন্ট স্ট্রিম, পিক্সেল, লিংক টার্গেট, স্ট্রিম ফর্ম মান, OCG নাম, পৃষ্ঠা লেবেল, JPEG মেটাডেটা এবং `--scrub-attachments`-এ সব সংযুক্তি মুছে ফেলে। এরপর `0` এক্সিটের আগে এটি ফাইল পুনরায় খুলে স্ট্রিং, অ-মানক PDF নাম ও স্ট্রিম যাচাই করে। [`SECURITY.md`](../../SECURITY.md)-এর মাধ্যমে গোপনীয়ভাবে নিরাপত্তা ত্রুটি জানান এবং সম্পূর্ণ [নিরাপত্তা ও সুরক্ষা মডেল](../reference/security-and-safety.md) পড়ুন।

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
