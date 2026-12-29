<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>ভাষা:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### দ্রুত। নিরাপদ। সম্পূর্ণ Pure Rust।

শূন্য C/C++ ইঞ্জিন ডিপেন্ডেন্সিসহ Pure Rust-এ একদম গোড়া থেকে নির্মিত একটি স্বতন্ত্র ও ১০০% মেমোরি-নিরাপদ (`#![forbid(unsafe_code)]`) ডকুমেন্ট ইঞ্জিন। এটি মডুলার `rupdf` ও `ruoffice` ক্রেটের মাধ্যমে PDF, Office, ই-বুক, EPS, SVG, OCR, বারকোড, স্থায়ী তথ্য-মোচন (redaction), ডিজিটাল স্বাক্ষর এবং RAG পরিচালনা করে। ওয়ার্কস্পেসটিতে রয়েছে ৪৩টি সাব-কমান্ডসহ CLI, একটি GPU ডেস্কটপ ভিউয়ার, একটি ব্রাউজার WebViewer, একটি স্যান্ডবক্সড MCP সার্ভার এবং ছয়টি নেটিভ ল্যাঙ্গুয়েজ বাইন্ডিং।

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="রিলিজ v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android এবং WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI অবস্থা"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code নিষিদ্ধ"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="২৯+ ইনপুট এবং ৩৫+ আউটপুট ফরম্যাট"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs ডকুমেন্টেশন"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="লাইসেন্স AGPL-3.0-or-later"></a>

<a href="#why-it-exists">কেন তৈরি হলো</a> · <a href="#overview">সংক্ষিপ্ত বিবরণ</a> · <a href="#independent-benchmarks">বেঞ্চমার্ক</a> · <a href="#download">ডাউনলোড</a> · <a href="#the-tour">বিস্তারিত পরিচিতি</a> · <a href="#security-and-safety">নিরাপত্তা</a> · <a href="#cli-and-sdks">CLI ও SDKs</a> · <a href="#faq">প্রশ্নোত্তর</a> · <a href="#build-it-yourself">নিজে বিল্ড করুন</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.1 ডাউনলোড করুন"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="ডকুমেন্টেশন পড়ুন"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 কেন তৈরি হলো RuPDF

অবিশ্বস্ত PDF, Office ডকুমেন্ট, ফন্ট এবং এমবেডেড ছবি আধুনিক সফটওয়্যারে পার্সার-ভিত্তিক নিরাপত্তার সবচেয়ে ঝুঁকিপূর্ণ ক্ষেত্রগুলোর একটি। তবুও বেশিরভাগ ডকুমেন্ট পাইপলাইন এখনো রেন্ডারিংয়ের জন্য দশকের পর দশক পুরোনো C ও C++ লাইব্রেরির সাথে Office রূপান্তর ও OCR-এর আলাদা রানটাইম জোড়া দেয়। পাশাপাশি এগুলো গোপন তথ্য মোছার জন্য ভঙ্গুর ভিজ্যুয়াল ওভারলে এবং প্রতি-থ্রেড কনটেক্সট লকের ওপর নির্ভর করে যা মাল্টি-কোর সার্ভার ও WebAssembly-এর গতির অন্তরায় হয়ে দাঁড়ায়।

**RuPDF** একদম নতুন পথ বেছে নিয়েছে। প্রতিটি পার্সার, ইমেজ কোডেক, ICC কালার পাইপলাইন, OpenType শেপার, সফটওয়্যার রাস্টারাইজার, Office/ই-বুক লেআউট ইঞ্জিন, বারকোড কোডেক, OCR রানটাইম এবং ক্রিপ্টোগ্রাফিক সাইনার একটি একক `#![forbid(unsafe_code)]` Pure Rust ওয়ার্কস্পেসের ভেতর অবস্থিত। এই ইঞ্জিনে কোনো C/C++ ডিপেন্ডেন্সি নেই এবং এটি `Send + Sync` অপরিবর্তনীয় ডকুমেন্ট স্ন্যাপশট প্রদান করে। একটি ইঞ্জিনই চালায় ৪৩-সাবকমান্ডের মাল্টিকল CLI, একটি নেটিভ GPU ডেস্কটপ ভিউয়ার, একটি ব্রাউজার WebViewer, একটি স্যান্ডবক্সড MCP সার্ভার, মডুলার Rust ক্রেট (`rupdf` এবং `ruoffice`) এবং ছয়টি নেটিভ ল্যাঙ্গুয়েজ বাইন্ডিং।

> **বিটা অবস্থা (`v0.1.0-beta.1`):** RuPDF-এর রেন্ডারার, ক্ষতিগ্রস্ত ফাইল পুনরুদ্ধার, রিড্যাকশন ইঞ্জিন এবং স্বাক্ষর যাচাইকারীকে MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf এবং pyHanko-এর বিপরীতে স্বাধীনভাবে বেঞ্চমার্ক করা হয়েছে। পাবলিক API ও PDF/A কনফর্মেন্স পরীক্ষাগুলো এখনো পরিপক্ব হচ্ছে। আইনগতভাবে বাধ্যতামূলক PDF/A আর্কাইভাল সার্টিফিকেশনের জন্য RuPDF-এর পাশাপাশি বাহ্যিক [`veraPDF`](https://verapdf.org/) চালান।

---

<a id="overview"></a>

## 🚀 সংক্ষিপ্ত বিবরণ

RuPDF স্থির-লেআউট ডকুমেন্ট, রিফ্লোয়েবল ই-বুক, আধুনিক ও পুরোনো Office স্যুট, ভেক্টর গ্রাফিক্স এবং রাস্টার ছবিকে একটি একক থ্রেড-নিরাপদ Pure Rust পাইপলাইনের অধীনে একত্রিত করে। সবকিছু সম্পূর্ণ অফলাইনে চলে, কোনো C/C++ বিল্ড টুলচেইন বা নীরব নেটওয়ার্ক কল ছাড়াই।

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++-মানের নিরাপদ গতি</h3><p>আগে কখনো ব্যবহৃত না হওয়া ৫৭২টি PDF-এ মাত্র <b>0.21%</b> স্বতন্ত্র ভিজ্যুয়াল আউটলায়ার হার, যা PDFium ও hayro-এর সমকক্ষ, সাথে ৩,০০০ ক্ষতিগ্রস্ত ফাইলে <b>0 ক্র্যাশ</b>। ১,২০০ বইয়ের পৃষ্ঠায় এটি <b>#1</b> (স্টার্টআপ বাদে <code>21.2 s</code>) এবং ৮ থ্রেডে MuPDF CLI-এর চেয়ে <b>2.55&times; দ্রুততর</b>।</p></td>
<td width="33%" valign="top"><h3>🔐 নিরাপত্তা ও প্রকৃত তথ্য-মোচন</h3><p>সম্পূর্ণ ওয়ার্কস্পেসে <code>#![forbid(unsafe_code)]</code> এবং শূন্য C/C++ ইঞ্জিন নীতি, কঠোর <code>Limits</code>/<code>--timeout</code> সীমা, রিড্যাকশনের <b>36/39</b> লুকানো স্থান পরিষ্কার (<code>--scrub-attachments</code> সহ) এবং <b>16/16</b> স্বাক্ষর জালিয়াতি আক্রমণ শনাক্ত।</p></td>
<td width="33%" valign="top"><h3>🖥️ একটি ইঞ্জিন, সর্বত্র</h3><p><b>29+</b> ইনপুট থেকে <b>35+</b> আউটপুট (PDF, Office, EPS, ই-বুক, OCR, ২১টি বারকোড), মডুলার <code>rupdf</code> ও হালকা <code>ruoffice</code> ক্রেট, ৪৩-সাবকমান্ড CLI, GPU ডেস্কটপ ভিউয়ার, ব্রাউজার WebViewer, MCP সার্ভার এবং ৬টি নেটিভ SDK।</p></td>
</tr>
</table>

### ✨ RuPDF-এ যা যা থাকছে

| ক্ষেত্র | প্রধান বৈশিষ্ট্য |
| :--- | :--- |
| 🖼️ **রেন্ডারিং ও ভিউয়িং** | নির্ভুল-কভারেজ সফটওয়্যার রাস্টারাইজার, ICC v2/v4 কালার ম্যানেজমেন্ট, CMYK ও স্পট ওভারপ্রিন্ট, ৬০০+ DPI ব্যান্ডেড স্ট্রিমিং (`rupdf raster`), নেটিভ `wgpu` + `winit` + `AccessKit` GPU ডেস্কটপ ভিউয়ার (`rupdf-viewer`) এবং স্টার্টার ব্রাউজার WebViewer (`apps/webviewer/`)। |
| 🔄 **সর্বজনীন রূপান্তর** | **২৯+ ইনপুট ফরম্যাট** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, পুরোনো DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, কমিকস, ১৫+ ইমেজ কোডেক) থেকে **৩৫+ আউটপুট** এক-ফ্ল্যাগ প্রিসেটসহ (`--preset archive\|print\|web\|rag\|editable`)। |
| ✍️ **সম্পাদনা, স্বাক্ষর ও রিড্যাকশন** | অপরিবর্তনীয় স্ন্যাপশট `Edit`/`History`, AcroForms ও XFDF/FDF/`multifill`, অপসারণযোগ্য স্ট্যাম্প ও Bates নাম্বারিং, PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) ও Ed25519 স্বাক্ষর, Factur-X/ZUGFeRD ই-ইনভয়েস এবং `--scrub-attachments` সহ প্রকৃত কনটেন্ট-স্ট্রিম রিড্যাকশন। |
| 🔍 **টেক্সট, টেবিল ও RAG** | রিডিং-অর্ডার ও কনটেন্ট-স্ট্রিম (`--order stream`) নিষ্কাশন, ৫-কৌশলের স্কোরকৃত টেবিল শনাক্তকরণ, শিরোনাম-সম্বলিত RAG চাংকিং (`rupdf chunks` এবং `tsv`, `hocr`, `alto`, `exact-html`), ট্রাইগ্রাম ও OCR-ফাজি অনুসন্ধান এবং MathML/চার্ট/কী-ভ্যালু `rupdf intel`। |
| 🏷️ **OCR ও ২১টি বারকোড** | Pure Rust-এ অফলাইন নিউরাল (`ocrs`/`rten` ও Safetensors) নির্বাচনী OCR যা অনুসন্ধানযোগ্য `ocr.pdf` স্তর তৈরি করে, সাথে ISO/IEC ও SMPTE-এর ২১টি 1D/2D বারকোড সিম্বোলজির সম্পূর্ণ Pure Rust এনকোড/ডিকোড এবং স্বয়ংক্রিয় টিল্ট ও নয়েজ ফলব্যাক। |
| 🧩 **মডুলার ক্রেট ও SDK** | `rupdf`-এ ৭টি সংযোজনযোগ্য Cargo ফিচার + হালকা `ruoffice` Office ক্রেট, ৪৩-সাবকমান্ডের মাল্টিকল CLI, ১১-টুলের স্যান্ডবক্সড MCP সার্ভার (`rupdf-mcp`), সাথে C11, C++20, .NET 8, Python (`abi3-py39`), Java, ৪-ABI Android AAR, Apple iOS/macOS XCFramework এবং `@rupdf/wasm`। |

---

<a id="independent-benchmarks"></a>

## 📊 স্বাধীন বেঞ্চমার্ক

সব বেঞ্চমার্ক চালানো হয়েছে RuPDF উন্নয়নের সময় কখনোই ব্যবহৃত হয়নি এমন **বাস্তব জগতের অদেখা PDF-এ** (২৮ ডিসেম্বর ২০২৬, AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI আনকম্প্রেসড আউটপুট)। লাইব্রেরির স্থির গতি ন্যায্যভাবে তুলনার জন্য **প্রতি-প্রসেস স্টার্টআপ সময় বাদ দেওয়া হয়েছে**। পূর্ণ পদ্ধতি, আস্থা ব্যবধান, সীমাবদ্ধতা এবং CI রিগ্রেশন স্যুটের জন্য [বেঞ্চমার্ক ও যাচাইকরণ](../benchmarks/index.md) দেখুন।

| বেঞ্চমার্ক | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | অন্যান্য ইঞ্জিন |
|---|---|---|---|---|
| **ভিজ্যুয়াল নির্ভুলতা** (৫৭২টি অদেখা GovDocs1 + SafeDocs PDF, ১,০৩১ পৃষ্ঠা, স্বতন্ত্র আউটলায়ার হার, কম হলে ভালো) | **`0.21%`** (২ পৃষ্ঠা, MuPDF-এর সাথে **98.9%** মিল) | `0.42%` (৪ পৃষ্ঠা) | `0.21%` (২ পৃষ্ঠা) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (১৫ পৃষ্ঠা) |
| **দীর্ঘ বই** (১২ &times; ১০০ পৃষ্ঠা = ১,২০০ পৃষ্ঠা, স্টার্টআপ বাদে) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **মিশ্র ফাইল** (৪০ ফাইল &le;৮ পৃ., স্টার্টআপ বাদে) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`। Ghostscript/pdf.js/PDFBox-এর চেয়ে 3&ndash;7&times; দ্রুততর |
| **মাল্টি-থ্রেডেড** (৮ থ্রেড, ৩০০ পৃষ্ঠা, স্টার্টআপসহ) | **`3.1 s`** (MuPDF CLI-এর চেয়ে **2.55&times; দ্রুততর**) | `7.9 s` | সিঙ্গেল-থ্রেডেড | RuPDF ১-থ্রেড `9.3 s` বনাম MuPDF ১-থ্রেড `11.8 s` |
| **ক্ষতিগ্রস্ত PDF** (৩,০০০ এলোমেলোভাবে নষ্ট ফাইল) | **`0` ক্র্যাশ / `0` হ্যাং** (`2,585` খোলা গেছে, `415` প্রত্যাখ্যাত) | `0` ক্র্যাশ (`1,748` খোলা গেছে) | `0` ক্র্যাশ (`1,746` খোলা গেছে) | Poppler `1` ক্র্যাশ, hayro `612` ক্র্যাশ |
| **ক্ষতিকর DoS সর্বোচ্চ ড্র RAM** (১৬টি আক্রমণাত্মক ফাইল) | **`532 MB`** | — | `5.1 GB` | সাধারণ ৪০-ফাইল RAM: RuPDF `32 MB` বনাম PDFBox `247 MB`, pdf.js `514 MB` |
| **রিড্যাকশনের গভীরতা** (৩৯টি লুকানোর স্থান) | **`36 / 39`** পরিষ্কার | — | — | PyMuPDF ডিফল্ট `19 / 39`, অতিরিক্ত ক্লিনআপ `25 / 39` |
| **স্বাক্ষর জালিয়াতি** (১৬টি জাল/পরিবর্তিত আক্রমণ) | **`16 / 16`** শনাক্ত | — | — | `pyHanko 0.38.2`-এর সমান (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 ডাউনলোড ও ইনস্টলেশন

স্বয়ংক্রিয় GitHub Actions বিল্ড ([`release.yml`](../../.github/workflows/release.yml)) **`v0.1.0-beta.1`**-এর জন্য ৭৪টি যাচাইকৃত আর্টিফ্যাক্ট (৭৩টি প্যাকেজ + `SHA256SUMS.txt`) প্রকাশ করে **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**-এ:

| প্ল্যাটফর্ম / টার্গেট | প্যাকেজ ফরম্যাট (`v0.1.0-beta.1`) | নোট |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` ও `.zip`, স্বতন্ত্র `RuPDF-Viewer-*.msi`/`.zip`, শেয়ার্ড `rupdf-c-sdk-*.zip` ও স্ট্যাটিক `rupdf-c-static-*.zip` | মাল্টিকল `rupdf.exe` + `rupdf-raster.cmd` শিম + `rupdf-mcp.exe`। Winget (`packaging/winget/`) ও Scoop (`packaging/scoop/`) টেমপ্লেট অন্তর্ভুক্ত |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, শেয়ার্ড ও স্ট্যাটিক C/C++ SDK `.tar.gz` | নেটিভ Apple Silicon, Intel ও Universal2 বিল্ড। `packaging/homebrew/`-এ Homebrew formula ও cask টেমপ্লেট রয়েছে |
| **Linux** (`x86_64`, `aarch64`, স্ট্যাটিক `musl`, `i686`, `armv7`) | CLI ও স্বতন্ত্র `rupdf-viewer` `.tar.gz`, `.deb`, `.rpm`, শেয়ার্ড ও স্ট্যাটিক C/C++ SDK `.tar.gz` | স্ট্যাটিক musl বাইনারির কোনো রানটাইম লাইব্রেরি লাগে না। `packaging/linux/`-এ AppImage ও Flatpak টেমপ্লেট রয়েছে |
| **Apple iOS ও macOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | SwiftPM প্যাকেজ (`Package.swift`, iOS, Simulator ও macOS-এর জন্য `RuPDF.xcframework`, `opt-level = "s"`), Swift র‍্যাপার এবং SwiftUI স্যাম্পল |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | ৪টি ABI একত্রে (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + জিরো-কপি `AndroidDrawDevice` + Jetpack Compose স্যাম্পল |
| **ল্যাঙ্গুয়েজ প্যাকেজ** | Python `cp39-abi3` wheels + sdist, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` + পরিষ্কার `-sources.jar` + JNI বান্ডেল, `rupdf-wasm-*.tar.gz` | Linux/macOS/Windows-এর জন্য প্রি-বিল্ট। প্রতিটি ডাউনলোড `SHA256SUMS.txt` দিয়ে যাচাই করুন |

### Rust (Cargo, Edition 2024, MSRV 1.93)

```toml
[dependencies]
# সম্পূর্ণ ইঞ্জিন (ডিফল্ট ফিচার: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# ন্যূনতম শুধু-PDF বিল্ড (সংযোজনযোগ্য ফিচার, অপ্রয়োজনীয়গুলো বাদ দিন):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# হালকা শুধু-Office সহযোগী ক্রেট (কোনো JS, OCR বা বারকোড ডিপেন্ডেন্সি নেই):
# ruoffice = "0.1"
```

ক্রস-কম্পাইলেশন ফ্ল্যাগ, Android `cargo-ndk` বিল্ড এবং `packaging/`-এর প্যাকেজ-ম্যানেজার টেমপ্লেটের জন্য সম্পূর্ণ [ইনস্টলেশন গাইড](../getting-started/installation.md) দেখুন।

---

<a id="the-tour"></a>

## 🧭 বিস্তারিত পরিচিতি

### 📄 রেন্ডারিং, সম্পাদনা ও মানদণ্ড

- **নিরাপদ Rust-এ C/C++-মানের রেন্ডারিং।** ফিক্সড-পয়েন্ট DDA স্ক্যানলাইন স্টেপিং, লক-মুক্ত `OnceLock` প্রতি-ফন্ট আউটলাইন ক্যাশিং, ২,০৪৮-স্লটের L1 গ্লিফ ক্যাশ এবং সরাসরি পূর্ণ-পৃষ্ঠা স্ট্রিমিং (`PdfDocument::interpret_into`) রেন্ডারিংকে দ্রুত রাখে। পাইপলাইনটি ৮-বিট/১৬-বিট RGB, Gray, CMYK, ICC সফট-প্রুফিং, ওভারপ্রিন্ট, সফট মাস্ক এবং OpenType SVG/COLR রঙিন গ্লিফ সমর্থন করে।
- **স্ন্যাপশট ইতিহাসসহ অপরিবর্তনীয় PDF সম্পাদনা।** অপরিবর্তনীয় স্ন্যাপশটের মাধ্যমে তৈরি, মার্জ, ডুপ্লেক্স-কোলেট, স্প্লিট, ট্রিম, পোস্টারাইজ, লিনিয়ারাইজ (`clean -l`), ফন্ট সাবসেট এবং ফ্ল্যাটেন (`bake`) করুন। AcroForm উইজেট সম্পাদনা করুন, CSV/JSON থেকে ব্যাচ-ফিল (`multifill`) করুন, FDF/XFDF বিনিময় করুন এবং অপসারণযোগ্য ট্যাগকৃত স্ট্যাম্প, ওয়াটারমার্ক, হেডার/ফুটার ও Bates নাম্বার প্রয়োগ করুন।
- **মানদণ্ড, ই-ইনভয়েস এবং ক্রিপ্টোগ্রাফিক স্বাক্ষর।** PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) এবং PDF/X (`1a`/`3`/`4`)-এর জন্য যাচাই ও রূপান্তর করুন এবং Factur-X, ZUGFeRD বা XRechnung XML ইনভয়েস ও `/Collection` পোর্টফোলিও এমবেড করুন। SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP ও ISO/TS 32004 `/MAC` স্বাক্ষর প্রয়োগ বা যাচাই করুন।

### 🔄 সর্বজনীন রূপান্তর, Office এবং EPS

- **২৯+ ইনপুট ফরম্যাট থেকে ৩৫+ আউটপুট।** একক `Document` API-এর মাধ্যমে স্থির-লেআউট, রিফ্লোয়েবল, আর্কাইভ, ইমেজ ও Office ফরম্যাট খুলুন। PDF, EPS, SVG, PNG, JPEG, JP2, মাল্টি-পেজ TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX বা EPUB-এ রপ্তানি করুন, অথবা `rupdf convert --preset <archive|print|web|rag|editable>` দিয়ে লক্ষ্যভিত্তিক ডিফল্ট বেছে নিন।
- **নেটিভ EPS পঠন ও লিখন।** `DocumentFormat::Eps` সীমাবদ্ধ Pure Rust PostScript গ্রাফিক্স সাবসেট রিডারের মাধ্যমে ASCII `%!PS-Adobe-` EPSF ও বাইনারি DOS EPS হেডার ডিকোড করে, আর `OutputFormat::Eps` নির্ভুল `%%BoundingBox` এবং `%%HiResBoundingBox` সহ পরিষ্কার `%!PS-Adobe-3.0 EPSF-3.0` তৈরি করে।
- **হালকা `ruoffice` ক্রেট, HTML `Story` ও Mustache টেমপ্লেট।** JS, OCR বা বারকোড ডিপেন্ডেন্সি ছাড়াই কেবল DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX বা পুরোনো Office প্রয়োজন হলে `ruoffice` ব্যবহার করুন। `Story` দিয়ে HTML5/CSS/Taffy থেকে পেজিনেটেড PDF তৈরি করুন অথবা `rupdf template` দিয়ে Mustache HTML ও Word `.docx` টেমপ্লেট পূরণ করুন।

### 🔍 টেক্সট নিষ্কাশন, OCR এবং বারকোড

- **নির্বাচনযোগ্য ক্রমসহ কাঠামোবদ্ধ টেক্সট।** `ReadingOrder::Automatic`, `Layout`, `Tags` অথবা সরাসরি কনটেন্ট-স্ট্রিম ক্রমে (`--order <auto|stream|layout|visual|tags>`) সেমান্টিক টেক্সট, স্টাইল ও নির্ভুল অক্ষর-বক্স নিষ্কাশন করুন। রানিং হেডার/ফুটার বাদ দেওয়ার নির্দেশ না দেওয়া পর্যন্ত ডট লিডার ও পৃষ্ঠা নম্বর ডিফল্টভাবে অক্ষত থাকে।
- **টেবিল, RAG চাংক এবং ডকুমেন্ট ইন্টেলিজেন্স।** ৫-কৌশলের স্কোরকৃত টেবিল নিষ্কাশন (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) এবং শিরোনাম-প্রসঙ্গসহ RAG চাংকিং (`rupdf chunks` এবং `tsv`, `hocr`, `alto`, `exact-html`) চালান। পাশাপাশি স্থায়ী ট্রাইগ্রাম বা OCR-সচেতন ফাজি অনুসন্ধান (`rupdf grep`) এবং লেআউট, চার্ট-টু-টেবিল, কী-ভ্যালু ও MathML নিষ্কাশন (`rupdf intel`) যোগ করুন।
- **অফলাইন Pure Rust OCR ও ২১টি বারকোড সিম্বোলজি।** কোনো স্বয়ংক্রিয় ডাউনলোড ছাড়াই লোকাল `.rten` (`ocrs`/`rten`) বা Safetensors নিউরাল ওয়েট ব্যবহার করে স্ক্যান করা পৃষ্ঠা বা শুধু-ছবির অংশকে অনুসন্ধানযোগ্য `ocr.pdf` ফাইলে রূপান্তর করুন। বাঁকা বা নয়েজযুক্ত স্ক্যানের জন্য স্বয়ংক্রিয় ডেস্কিউ ও ডেস্পেকল ফলব্যাকসহ ISO/IEC ও SMPTE-এর ২১টি 1D/2D বারকোড এনকোড বা ডিকোড করুন।

### 🖥️ ডেস্কটপ ভিউয়ার, WebViewer ও MCP

- **নেটিভ GPU ডেস্কটপ ভিউয়ার (`rupdf-viewer`)।** এই ক্রস-প্ল্যাটফর্ম `wgpu`, `winit` ও `AccessKit` মাল্টি-ট্যাব ভিউয়ারে রয়েছে সীমাবদ্ধ LRU টাইল ক্যাশিং, ছবি-সংরক্ষণকারী ডার্ক মোড, ডুয়াল-টোন টিন্ট এবং নাইট লাইট। এটি SyncTeX ফরওয়ার্ড/ইনভার্স সার্চ, প্রগ্রেসিভ HTTPS রেঞ্জ লোডিং, ইন্টারঅ্যাক্টিভ প্রিন্ট অপশন (`PrintOptions`), অ্যানোটেশন, AcroForms এবং কাস্টমাইজযোগ্য JSON কীম্যাপ যোগ করে।
- **ফ্রেমওয়ার্ক-মুক্ত ব্রাউজার WebViewer (`apps/webviewer/`)।** `@rupdf/wasm` ও Web Worker `RenderPool` দ্বারা চালিত ড্রপ-ইন ডার্ক/লাইট ব্রাউজার ভিউয়ারে রয়েছে ড্র্যাগ-অ্যান্ড-ড্রপ, থাম্বনেইল, জুম, সার্চ হাইলাইট, টেক্সট কপি, PNG এক্সপোর্ট এবং মেটাডেটা/আউটলাইন ড্রয়ার।
- **স্যান্ডবক্সড MCP সার্ভার (`rupdf-mcp`) ও মাল্টিকল CLI (`rupdf`)।** কঠোরভাবে ক্যানোনিকালাইজড `AllowedRoot` স্যান্ডবক্সের ভেতর JSON-RPC 2.0 stdio-এর মাধ্যমে ১১টি ডকুমেন্ট টুল সরবরাহ করুন। ৪৩-সাবকমান্ডের মাল্টিকল `rupdf` বাইনারি দিয়ে পাইপলাইন স্বয়ংক্রিয় করুন, যার মধ্যে `rupdf raster` ও স্যান্ডবক্সড `rupdf run` JS স্ক্রিপ্টিং অন্তর্ভুক্ত।

<a id="security-and-safety"></a>

### 🔒 নিরাপত্তা ও সুরক্ষা

ওয়ার্কস্পেসের প্রতিটি স্তরে অবিশ্বস্ত ডকুমেন্টকে আক্রমণাত্মক ইনপুট হিসেবে বিবেচনা করা হয়।

- **কম্পাইল-টাইম নিরাপত্তা ও শূন্য C/C++ ইঞ্জিন নীতি।** ওয়ার্কস্পেসের ২০টি ক্রেটই `#![forbid(unsafe_code)]` ও `#![forbid(unsafe_op_in_unsafe_fn)]` বাধ্যতামূলক করে, আর `cargo deny` মূল ইঞ্জিন, CLI, MCP এবং WebAssembly টার্গেটজুড়ে `cc`, `cmake` ও `bindgen` নিষিদ্ধ করে।
- **কঠোর রিসোর্স সীমা, টাইমআউট এবং কঠোর সতর্কতা।** `Limits` ও `CancelToken` ডিকোডকৃত স্ট্রিম, মেমোরি বরাদ্দের আগে ছবির মাত্রা ও ডিকম্প্রেশন অনুপাত, নেস্টেড Form XObject সম্প্রসারণ, অক্ষরের সংখ্যা, রিকার্শন গভীরতা ও JS নির্বাহ সীমাবদ্ধ করে। CLI যোগ করে গ্লোবাল `--timeout <secs>` ওয়াচডগ বাতিলকরণ ও `--strict-warnings`, যাতে ফাঁকা বা ক্ষতিগ্রস্ত পৃষ্ঠা এবং অসমর্থিত ডিকোডার (যেমন AVIF) নীরবে পার না হয়ে যায়।
- **প্রকৃত রিড্যাকশন ও নিরাপদ এনক্রিপশন ডিফল্ট।** `rupdf redact` কনটেন্ট স্ট্রিম পুনর্লিখন করে, রাস্টার পিক্সেল মুছে ফেলে এবং সোজা বা বাঁকা উদ্ধৃতি ও ড্যাশ স্বাভাবিকীকরণ করে। এটি `uninspected_attachments` নিয়ে সতর্ক করে, `--scrub-attachments` সমর্থন করে এবং ০টি মিল বা অপরীক্ষিত সংযুক্তি থাকলে এক্সিট কোড `3` ফেরত দেয়। `-E` ছাড়া `rupdf clean`-এ `-U` বা `-O` দিলে তা নিরাপদভাবে ডিফল্ট `aes-256` ব্যবহার করে (`aes-256-gcm`-কে সীমিত থার্ড-পার্টি ভিউয়ার সমর্থনসহ পরীক্ষামূলক ISO/TS 32003 এক্সটেনশন হিসেবে নথিভুক্ত করা হয়েছে)।
- **নিরবচ্ছিন্ন ফাজিং ও আক্রমণাত্মক সোক টেস্টিং।** `fuzz/fuzz_targets/`-এ ১৩টি libFuzzer টার্গেট, CI-তে ২,৫০০-পুনরাবৃত্তির fuzz-smoke গেট, ১,০০০-ডকুমেন্টের soak গেট এবং ৩,০০০ এলোমেলো ক্ষতিগ্রস্ত PDF-এ `0` ক্র্যাশ। সম্পূর্ণ [নিরাপত্তা ও সুরক্ষা মডেল](../reference/security-and-safety.md) পড়ুন।

<details>
<summary><b>ওয়ার্কস্পেসের ২০টি ক্রেট, সংখ্যায় বিস্তারিত চাইলে</b></summary>

<br>

বিশটি `#![forbid(unsafe_code)]` Pure Rust ক্রেট (Edition 2024, MSRV 1.93) একটি পরিষ্কার, নিরীক্ষাযোগ্য ওয়ার্কস্পেস গঠন করে:

| ক্রেট | দায়িত্ব |
|---|---|
| `crates/rupdf` | সমন্বিত `Send + Sync` মাল্টি-ফরম্যাট ফ্যাসাড (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, রাইটার, তুলনা, যাচাই, রিফ্লো) ৭টি সংযোজনযোগ্য Cargo ফিচারসহ |
| `crates/ruoffice` | JS, OCR বা বারকোড ডিপেন্ডেন্সি ছাড়া হালকা Pure Rust Office ফ্যাসাড (`OfficeDocument`, `OfficePage`, টেমপ্লেট, ঐচ্ছিক `pdf-export`) |
| `crates/core` | জ্যামিতি (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (২৯+), আর্কাইভ (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | স্ট্রিম ফিল্টার (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, প্রেডিক্টর), ১৫+ ইমেজ ডিকোডার, Pure Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 প্রোফাইল ম্যানেজমেন্ট, Device/Calibrated/Lab/Indexed/Separation/DeviceN কালার স্পেস, সফট-প্রুফিং, ওভারপ্রিন্ট |
| `crates/font` | OpenType/TrueType/CFF/Type 1 পার্সিং, HarfRust শেপিং, Adobe CJK CMaps, ফন্ট সাবসেটিং, রঙিন গ্লিফ (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | স্টেপ, মেমোরি ও রিকার্শন বাজেটসহ মিটারকৃত স্যান্ডবক্সড JavaScript রানটাইম (`boa_engine`) |
| `crates/display` | ফরম্যাট-নিরপেক্ষ `Device` প্রোটোকল, `DisplayList` রেকর্ডিং/রিপ্লে, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | স্বতন্ত্র PDF 1.0–2.0 পার্সার, XRef মেরামত, অপরিবর্তনীয় `Edit`/`History`, ইন্টারপ্রেটার, AcroForms, রিড্যাকশন, PAdES স্বাক্ষর, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` ও `Book` পেজিনেশন, ই-বুক (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office স্যুট, স্থির ফরম্যাট (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), টেমপ্লেট, XFA |
| `crates/render` | নির্ভুল-এলাকা-কভারেজ সফটওয়্যার রাস্টারাইজার, `Pixmap`, ব্যান্ডেড স্ট্রিমিং, ঘন গ্লিফ/আউটলাইন ক্যাশিং, টাইল বিভাজন |
| `crates/stext` | কাঠামোবদ্ধ টেক্সট নিষ্কাশন (`TextPage`), রিডিং-অর্ডার পুনর্গঠন, ৫-কৌশলের স্কোরকৃত টেবিল, নির্ভুল/রেজেক্স/ফাজি সার্চ, ট্রাইগ্রাম `SearchIndex`, MathML |
| `crates/output` | ৩৪টি অ-PDF রাইটার (রাস্টার, মাল্টি-পেজ TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Radon ডেস্কিউ ও মিডিয়ান ডেস্পেকল ফলব্যাকসহ ২১টি 1D/2D সিম্বোলজির Pure Rust এনকোডার ও ডিকোডার |
| `crates/ocr` | Pure Rust নির্বাচনী OCR (`ocrs`/`rten` + Safetensors), ডেস্কিউ/বাইনারাইজেশন, `ocr.*` আউটপুট এবং লেআউট/চার্ট/KV ডকুমেন্ট ইন্টেলিজেন্স |
| `crates/cli` | ৪৩-সাবকমান্ডের মাল্টিকল `rupdf` CLI (`rupdf raster` ও `rupdf run` JS হোস্টসহ) এবং স্বতন্ত্র `rupdf-raster` বাইনারি |
| `crates/viewer` | ট্যাব, ডার্ক মোড, SyncTeX, HTTPS স্ট্রিমিং ও প্রিন্ট ডায়ালগসহ ক্রস-প্ল্যাটফর্ম GPU ডেস্কটপ ভিউয়ার (`wgpu` + `winit` + `AccessKit`) |
| `crates/mcp` | ১১টি `AllowedRoot`-স্যান্ডবক্সড টুল সরবরাহকারী Model Context Protocol (MCP) JSON-RPC 2.0 stdio সার্ভার |
| `crates/parity` | ডিফারেনশিয়াল প্যারিটি হারনেস, ১,০১৭-PDF ওয়াইল্ড-কর্পাস রানার, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak ও CI বেঞ্চমার্ক |
| `crates/xtask` | ওয়ার্কস্পেস যাচাইকরণ, বাহ্যিক কর্পাস সংগ্রহ এবং অটোমেশন কাজ |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI ও SDKs

### CLI (`rupdf` ও `rupdf raster`)

```bash
# মেটাডেটা পরীক্ষা করুন এবং ১৫০ DPI-তে ১–৩ পৃষ্ঠা রেন্ডার করুন
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# এক-ফ্ল্যাগ প্রিসেট (archive | print | web | rag | editable) বা EPS-এ/থেকে রূপান্তর করুন
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# সহযোগী টাইমআউট ও কঠোর সতর্কতাসহ স্ট্রিম ক্রমে সার্ভার-নিরাপদ টেক্সট নিষ্কাশন
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# স্থায়ী PII রিড্যাকশন + এমবেডেড সংযুক্তি পরিষ্কার (০টি মিল বা অপরীক্ষিত ফাইলে কোড 3 ফেরত দেয়)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# মাল্টিকল `rupdf raster`-এর মাধ্যমে ৬০০-DPI ব্যান্ডেড প্রিন্টার রাস্টারাইজেশন
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` ও `ruoffice`)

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
<summary><b>সব ৬টি ল্যাঙ্গুয়েজ বাইন্ডিং ও WebViewer-এর দ্রুত নির্দেশিকা</b></summary>

<br>

| ইকোসিস্টেম | পাথ ও প্যাকেজ | দ্রুত বিল্ড / ইনস্টল | গাইড |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, GIL-মুক্তকারী `abi3-py39`) | `pip install rupdf-*.whl` অথবা `cd bindings/python && maturin develop --release` | [Python রেফারেন্স](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM ও TS রেফারেন্স](../reference/wasm-typescript.md) |
| **Browser WebViewer** | `apps/webviewer/` (ফ্রেমওয়ার্ক-মুক্ত স্টার্টার ভিউয়ার) | `cd apps/webviewer && npm install && npm start` | [WASM ও TS রেফারেন্স](../reference/wasm-typescript.md) |
| **Apple iOS ও macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + SwiftUI স্যাম্পল) | আনপ্যাক করা `rupdf-*-apple-xcframework` Swift Package ডিপেন্ডেন্সি হিসেবে যোগ করুন | [Java, Android ও iOS](../reference/java-android.md) |
| **Android ও JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` ৪-ABI AAR) | `app/libs/`-এ `rupdf-*-android.aar` রাখুন বা `cd bindings/java && ./gradlew test` চালান | [Java, Android ও iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [C, C++ ও C# রেফারেন্স](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, হেডার-অনলি `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ ও C# রেফারেন্স](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ সাধারণ প্রশ্নোত্তর (FAQ)

<details>
<summary><b>RuPDF কি কোনো C বা C++ লাইব্রেরি লিংক করে?</b></summary>
<br>
মূল ইঞ্জিন, CLI, MCP সার্ভার বা WebAssembly বিল্ডের কোথাও কোনো C বা C++ লাইব্রেরি কম্পাইল বা লিংক করা হয় না। প্রতিটি পুশে CI <code>cargo deny</code> চালায় যার <code>deny.toml</code> নীতি ডেস্কটপ ও <code>wasm32-unknown-unknown</code> টার্গেটজুড়ে <code>cmake</code>, <code>bindgen</code> এবং <code>cc</code> নিষিদ্ধ করে, এবং কেবল <code>rupdf-viewer</code>-এ Linux ডেস্কটপ Wayland উইন্ডোয়িংয়ের জন্য একটি নির্দিষ্ট ব্যতিক্রম অনুমোদন করে।
</details>

<details>
<summary><b>Cargo ফিচার বা <code>ruoffice</code> দিয়ে কি ডিপেন্ডেন্সি কমানো যায়?</b></summary>
<br>
হ্যাঁ। শীর্ষ-স্তরের <code>rupdf</code> ক্রেট সাতটি সংযোজনযোগ্য ফিচার ফ্ল্যাগ (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>) প্রদান করে, যেগুলো ডিফল্টভাবে সব চালু থাকে এবং CI-তে <code>--no-default-features</code> সহ যাচাইকৃত। আপনার যদি JS, OCR বা বারকোড ছাড়া শুধু Office ডকুমেন্ট ও টেমপ্লেট লাগে, তবে সরাসরি হালকা <code>ruoffice</code> ক্রেট ব্যবহার করুন (ঐচ্ছিক <code>pdf-export</code> সহ)। এটি DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX এবং পুরোনো DOC/XLS/PPT সমর্থন করে।
</details>

<details>
<summary><b>MuPDF, PDFium এবং Poppler-এর তুলনায় RuPDF কেমন?</b></summary>
<br>
৫৭২টি অদেখা GovDocs1 ও SafeDocs ওয়েব PDF-এ (১,০৩১ পৃষ্ঠা) RuPDF-এর স্বতন্ত্র ভিজ্যুয়াল আউটলায়ার হার ছিল <code>0.21%</code> এবং MuPDF-এর সাথে <code>98.9%</code> মিল ছিল। এটি PDFium ও hayro-এর সমকক্ষ এবং MuPDF 1.28.7 (<code>0.42%</code>) ও Poppler (<code>1.55%</code>)-এর চেয়ে ভালো। প্রসেস স্টার্টআপ বাদ দিলে ১২ &times; ১০০-পৃষ্ঠার বইয়ে RuPDF #1 হয়েছে (<code>21.2 s</code> বনাম MuPDF <code>21.5 s</code> এবং PDFium <code>23.8 s</code>)। ৪০টি মিশ্র ফাইলে এটি <code>12.4 s</code> সময়ে শেষ করেছে, যা MuPDF ও PDFium-এর ~১০% এর মধ্যে। এটি ৮ থ্রেডে MuPDF CLI-এর চেয়ে 2.55&times; দ্রুততর চলেছে (<code>3.1 s</code> বনাম <code>7.9 s</code>) এবং ৩,০০০ ক্ষতিগ্রস্ত PDF-এ <code>0</code> ক্র্যাশ করেছে। সম্পূর্ণ তথ্য ও শর্তাবলির জন্য <a href="../benchmarks/index.md">বেঞ্চমার্ক ও যাচাইকরণ</a> দেখুন।
</details>

<details>
<summary><b>আইনগতভাবে বাধ্যতামূলক আর্কাইভাল সার্টিফিকেশনের জন্য RuPDF-এর PDF/A যাচাইকারী কি একাই যথেষ্ট?</b></summary>
<br>
বর্তমানে এককভাবে নয়। RuPDF-এর যাচাইকারী কাঠামোগত সিনট্যাক্স এবং প্রধান ISO 19005/14289 নিয়মাবলি পরীক্ষা করে, যার মধ্যে রয়েছে XMP স্কিমা ও প্রপার্টি, <code>pdfaid</code>, <code>Interpolate</code>, অ্যানোটেশন <code>/F</code> ও <code>/AP</code>, <code>/CIDSet</code>, ট্রান্সফার ফাংশন, স্বচ্ছতা এবং LZW-থেকে-Flate পুনঃ-এনকোডিং। পরিষ্কার হলে এটি <i>"no issues detected by RuPDF's built-in checks"</i> জানায়। আইনগতভাবে বাধ্যতামূলক আর্কাইভাল কমপ্লায়েন্সের জন্য RuPDF-এর পাশাপাশি বাহ্যিক <a href="https://verapdf.org/"><code>veraPDF</code></a> চালান।
</details>

<details>
<summary><b>ক্ষতিকর PDF এবং অসম্পূর্ণ রিড্যাকশন থেকে RuPDF কীভাবে সার্ভারকে রক্ষা করে?</b></summary>
<br>
ওয়ার্কস্পেসের ২০টি ক্রেটই <code>unsafe</code> কোড নিষিদ্ধ করে এবং <code>Limits</code> ও সহযোগী <code>CancelToken</code> বাজেট প্রয়োগ করে। এগুলো বরাদ্দের আগে ছবির পিক্সেল ও কম্প্রেশন অনুপাত, নেস্টেড Form XObject এবং প্রতি-পৃষ্ঠা অক্ষর সীমাবদ্ধ করে, পাশাপাশি থাকে CLI <code>--timeout &lt;secs&gt;</code> এবং <code>--strict-warnings</code>। ১৬টি ক্ষতিকর DoS ফাইলে RuPDF-এর ড্রয়িং মেমোরি সর্বোচ্চ <code>532 MB</code> ছিল, যেখানে PDFium নিয়েছে <code>5.1 GB</code>। গোপনীয়তার কাজে <code>rupdf redact</code> <code>36/39</code> লুকানোর স্থান পরিষ্কার করেছে, <code>--scrub-attachments</code> সমর্থন করে এবং টাইপোগ্রাফিক উদ্ধৃতি ও ড্যাশ স্বাভাবিক করে। ০টি মিল পাওয়া গেলে বা অপরীক্ষিত সংযুক্তি থাকলে এটি এক্সিট কোড <code>3</code> ফেরত দেয়।
</details>

<details>
<summary><b>কোন কোন প্ল্যাটফর্ম ও ল্যাঙ্গুয়েজ বাইন্ডিংয়ের জন্য প্রি-বিল্ট বাইনারি আছে?</b></summary>
<br>
প্রতিটি GitHub Release-এ Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) এবং Linux (<code>x86_64</code>, <code>aarch64</code>, স্ট্যাটিক <code>musl</code>, <code>i686</code>, <code>armv7</code>)-এর জন্য প্রি-বিল্ট CLI, MCP এবং Viewer আর্কাইভ ও ইনস্টলার থাকে। রিলিজগুলোতে আরও থাকে শেয়ার্ড ও স্ট্যাটিক C/C++ SDK, Python <code>cp39-abi3</code> wheels, ৪-ABI Android AAR এবং Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package। এর সাথে যুক্ত থাকে multi-RID .NET 8 NuGet প্যাকেজ, মাল্টি-প্ল্যাটফর্ম JNI নেটিভসহ Java JAR এবং ওয়েব/বান্ডলার/Node-এর জন্য <code>@rupdf/wasm</code> টারবল।
</details>

<details>
<summary><b>RuPDF-এর লাইসেন্স কী?</b></summary>
<br>
RuPDF <b>GNU Affero General Public License v3.0 or later (<code>AGPL-3.0-or-later</code>)</b>-এর অধীনে লাইসেন্সকৃত, যা এর সাথে যুক্ত URW Base 35 ফন্টের (প্রচলিত PostScript/PDF এমবেডিং ব্যতিক্রমসহ) সাথে সামঞ্জস্যপূর্ণ। সমস্ত থার্ড-পার্টি Rust ডিপেন্ডেন্সি <code>deny.toml</code>-এর একটি সুস্পষ্ট SPDX অনুমোদিত তালিকার বিপরীতে যাচাই করা হয় এবং <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>-এ নথিভুক্ত আছে।
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ নিজে বিল্ড করুন

প্রয়োজন Rust `1.93+` ([`rust-toolchain.toml`](../../rust-toolchain.toml)-এ `stable` চ্যানেল, Edition 2024)। Rust লাইব্রেরি, CLI, MCP সার্ভার বা WebAssembly বিল্ডের জন্য কোনো C বা C++ কম্পাইলারের প্রয়োজন নেই। Linux ডেস্কটপে `rupdf-viewer` কম্পাইল করার সময় সিস্টেমের উইন্ডোয়িং হেডার ইনস্টল করুন (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)।

```bash
# মাল্টিকল CLI, GPU ডেস্কটপ ভিউয়ার অথবা স্যান্ডবক্সড MCP সার্ভার ইনস্টল করুন
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# সম্পূর্ণ ওয়ার্কস্পেস যাচাইকরণ: ফরম্যাটিং, clippy (-D warnings), টেস্ট, লাইসেন্স/নীতি পরীক্ষা এবং ডকুমেন্টেশন
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>প্রজেক্টের কাঠামো</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo কনফিগারেশন ও অ্যালিয়াস
├── .github/
│   └── workflows/              # CI, wild-corpus (১,০১৭ PDF), fuzz এবং ২৭-জবের রিলিজ পাইপলাইন
├── apps/
│   └── webviewer/              # ফ্রেমওয়ার্ক-মুক্ত ইন্টারঅ্যাক্টিভ ব্রাউজার WebViewer (@rupdf/wasm + RenderPool)
├── assets/                     # Folded-Forge R ব্র্যান্ড মার্ক SVG ও পরিচয়পত্র
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + হেডার-অনলি C++20 RAII র‍্যাপার (`rupdf.hpp`)
│   ├── csharp/                 # NativeAOT-প্রস্তুত .NET 8 C# বাইন্ডিং (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM প্যাকেজ (`Package.swift`), Swift র‍্যাপার এবং SwiftUI স্যাম্পল
│   ├── java/                   # JVM 17+ JNI বাইন্ডিং, ৪-ABI Android AAR এবং Jetpack Compose স্যাম্পল
│   ├── python/                 # Pure Rust `abi3-py39` PyO3 wheel (`rupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) ও Web Worker `RenderPool`
├── crates/                     # ২০টি `#![forbid(unsafe_code)]` Pure Rust ওয়ার্কস্পেস ক্রেট
│   ├── barcode/                # ২১টি Pure Rust 1D/2D বারকোড কোডেক + ডেস্কিউ/ডেস্পেকল
│   ├── cli/                    # ৪৩-সাবকমান্ডের মাল্টিকল `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # স্ট্রিম ফিল্টার, ১৫+ ইমেজ কোডেক এবং Pure Rust ক্রিপ্টোগ্রাফি
│   ├── color/                  # ICC v2/v4 কালার ম্যানেজমেন্ট, CMYK/স্পট সেপারেশন ও ওভারপ্রিন্ট
│   ├── core/                   # জ্যামিতি, সীমা, বাতিলকরণ, আর্কাইভ এবং ২৯+ ফরম্যাট শনাক্তকরণ
│   ├── display/                # ফরম্যাট-নিরপেক্ষ `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust শেপিং, Adobe CMaps ও সাবসেটিং
│   ├── js/                     # মিটারকৃত স্যান্ডবক্সড JavaScript ইঞ্জিন (`boa_engine`)
│   ├── mcp/                    # স্যান্ডবক্সড Model Context Protocol JSON-RPC 2.0 সার্ভার (১১টি টুল)
│   ├── ocr/                    # Pure Rust `ocrs`/`rten` ও Safetensors OCR + লেআউট/চার্ট/KV ইন্টেল
│   ├── output/                 # ৩৪টি অ-PDF রাইটার (রাস্টার, TIFF, প্রিন্ট, EPS, SVG, Office, RAG)
│   ├── parity/                 # ডিফারেনশিয়াল প্যারিটি, wild-corpus, veraPDF ও লিনিয়ারাইজেশন গেট
│   ├── pdf/                    # স্বতন্ত্র PDF 1.0-2.0 ইঞ্জিন, এডিটর, রিড্যাকশন, স্বাক্ষর, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, ই-বুক, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # নির্ভুল-কভারেজ সফটওয়্যার রাস্টারাইজার, `Pixmap`, ব্যান্ড ও টাইল
│   ├── ruoffice/               # হালকা Pure Rust Office ফ্যাসাড (`OfficeDocument`, টেমপ্লেট, PDF এক্সপোর্ট)
│   ├── rupdf/                  # ৭টি মডুলার Cargo ফিচারসহ সমন্বিত `Send + Sync` ছাতা ফ্যাসাড
│   ├── stext/                  # কাঠামোবদ্ধ টেক্সট, রিডিং অর্ডার, ৫-কৌশল টেবিল, ট্রাইগ্রাম/ফাজি সার্চ
│   ├── viewer/                 # ক্রস-প্ল্যাটফর্ম `wgpu` + `winit` + `AccessKit` ডেস্কটপ ভিউয়ার
│   └── xtask/                  # ওয়ার্কস্পেস যাচাইকরণ এবং বাহ্যিক কর্পাস অটোমেশন
├── docs/
│   ├── images/                 # অভিযোজিত ডার্ক/লাইট Folded-Forge SVG হোমপেজ ব্যানার
│   └── ...                     # ২৫-পৃষ্ঠার Read the Docs / Material for MkDocs পোর্টাল ও অনূদিত README সমূহ
├── fuzz/                       # ১৩টি বিচ্ছিন্ন libFuzzer হারনেস
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # পিনকৃত SHA-256 বাহ্যিক প্যারিটি কর্পাস ম্যানিফেস্ট ও ফিক্সচার
├── tools/                      # ডিফারেনশিয়াল ওরাকল সহায়ক টুল
├── .readthedocs.yaml           # Read the Docs v2 কনফিগারেশন
├── Cargo.toml                  # ২০-ক্রেট ওয়ার্কস্পেস ম্যানিফেস্ট ও forbid(unsafe_code) লিন্ট
├── CONTRIBUTING.md             # স্বতন্ত্র-বাস্তবায়ন নিয়মাবলি ও PR চেকলিস্ট
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── THIRD_PARTY_NOTICES.md      # ডিপেন্ডেন্সি, ফন্ট, CMap ও গ্লিফ তালিকার পূর্ণ স্বীকৃতি
├── deny.toml                   # শূন্য-C/C++ বিল্ড নীতি ও SPDX লাইসেন্স অনুমোদিত তালিকা
├── mkdocs.yml                  # Material for MkDocs কনফিগারেশন (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # পিনকৃত স্থিতিশীল Rust টুলচেইন + rustfmt/clippy উপাদান
```

</details>

---

<a id="credits"></a>

## 📜 কৃতজ্ঞতা ও লাইসেন্স

RuPDF একটি স্বতন্ত্র বাস্তবায়ন। অবদানকারীরা কোনো কোড কপি না করে উন্মুক্ত স্পেসিফিকেশন ও প্রতিষ্ঠিত ইঞ্জিন অধ্যয়ন করেন। অবদানের সম্পূর্ণ নিয়মাবলি রয়েছে [`CONTRIBUTING.md`](../../CONTRIBUTING.md)-এ, এবং থার্ড-পার্টি ক্রেট, ফন্ট, CMap ও গ্লিফ তালিকার পূর্ণ স্বীকৃতি রয়েছে [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)-এ। পূর্ণাঙ্গ ব্যবহারকারী ও API ডকুমেন্টেশন পোর্টাল হোস্ট করা আছে **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)**-এ (উৎস [`docs/index.md`](../index.md))।

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts ও skrifa](https://github.com/googlefonts/fontations)** এবং **[fontique](https://github.com/linebender/parley)**, Pure Rust OpenType শেপিং, আউটলাইন ডিকোডিং ও হোস্ট ফন্ট অনুসন্ধানের জন্য।
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** এবং **[comrak](https://github.com/kivikakk/comrak)**, HTML5, CSS Flexbox/Grid ও CommonMark লেআউটের জন্য।
- **[ocrs ও rten](https://github.com/robertknight/ocrs)**, Pure Rust অফলাইন নিউরাল OCR-এর জন্য এবং **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)**, নেটিভ GPU ভিউয়িং ও OS স্ক্রিন-রিডার অভিগম্যতার জন্য।
- **URW Base 35 ফন্ট** (ফন্ট ব্যতিক্রমসহ `AGPL-3.0-or-later`) এবং **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD)।

**GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**-এর অধীনে লাইসেন্সকৃত। পূর্ণ পাঠ্যের জন্য [`LICENSE`](../../LICENSE) দেখুন।
