<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>ภาษา:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### เร็ว. ปลอดภัย. Pure Rust ล้วน.

**RuPDF อ่าน เรนเดอร์ แก้ไข ลงนาม และลบข้อมูลลับถาวรในไฟล์ PDF ได้ครบจบในตัว.** นอกจากนี้ยังแปลงชุดเอกสาร Office, อีบุ๊ก, เวกเตอร์ และรูปภาพเป็นรูปแบบปลายทางมากกว่า 35 รูปแบบ ทุกอย่างทำงานออฟไลน์ในเอนจิน Pure Rust เดียวที่ไร้ไลบรารี C หรือ C++ ครอบคลุม CLI, โปรแกรมอ่านเดสก์ท็อป, WebViewer บนเบราว์เซอร์, เซิร์ฟเวอร์ MCP และไบน์ดิงอีก 6 ภาษา

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="รุ่น v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android และ WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="สถานะ CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="ห้ามใช้ unsafe_code"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="รองรับไฟล์เข้า 29+ และไฟล์ออก 35+ รูปแบบ"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="เอกสารประกอบ"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="สัญญาอนุญาต AGPL-3.0-or-later"></a>

<a href="#download">ดาวน์โหลด</a> · <a href="#quickstart">เริ่มต้นเร็ว</a> · <a href="#features">ความสามารถ</a> · <a href="#independent-benchmarks">ผลทดสอบ</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">ความปลอดภัย</a> · <a href="#build-it-yourself">คอมไพล์เอง</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="ดาวน์โหลด v0.1.0-beta.6"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="อ่านเอกสารประกอบ"></a>

</div>

---

> **สถานะเบต้า (`v0.1.0-beta.6`):** พร้อมสำหรับการประเมิน การเรนเดอร์ PDF การดึงข้อความ การลบข้อมูลลับที่ตรวจยืนยันได้ และการแปลงเอกสาร การเขียนไฟล์ PDF/A และ PDF/UA ยังอยู่ในช่วงเบต้าเชิงรุก จึงควรตรวจไฟล์เก็บถาวรหรือไฟล์ช่วยการเข้าถึงสำคัญด้วย [`veraPDF`](https://verapdf.org/) ภายนอก (และโปรแกรมอ่านหน้าจอหรือ PAC สำหรับ PDF/UA) อ่าน [ข้อจำกัดที่ทราบ](../reference/known-limits.md), [การแก้ปัญหา](../guides/troubleshooting.md) และ [`CHANGELOG.md`](../../CHANGELOG.md) เอกสารหลักอยู่ที่ **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (กระจกสำรองที่ [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)) คู่มือเอกสารฉบับเต็มที่เชื่อมโยงไว้เป็นภาษาอังกฤษ

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="ตัวอย่างโปรแกรมอ่านเดสก์ท็อป GPU เนทีฟของ RuPDF ขณะแสดงไฟล์ PDF ทางวิทยาศาสตร์พร้อมกราฟกระจายแบบเวกเตอร์ที่ฝังอยู่" width="900"></a>
</p>
<p align="center"><em><strong>โปรแกรมอ่านเดสก์ท็อป GPU เนทีฟ RuPDF (<code>rupdf-viewer</code>).</strong> เรนเดอร์หลายแท็บ ค้นหาทันใจ จัดการสี ICC ใส่คำอธิบายประกอบ AcroForms และลบข้อมูลลับถาวร (<a href="../guides/viewer.md">คู่มือโปรแกรมอ่าน</a>)</em></p>

<a id="download"></a><a id="install"></a>

## 📥 ควรดาวน์โหลดไฟล์ไหน?

ดาวน์โหลดไบนารี **`v0.1.0-beta.6`** ที่ตรวจสอบแล้วพร้อม `SHA256SUMS.txt` จาก **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)** (รีจิสทรีอย่าง crates.io, PyPI, npm, NuGet และ Maven Central ยังไม่ได้เปิดเผยแพร่ในช่วงเบต้า):

| เป้าหมายของคุณ | เลือกไฟล์นี้ (`v0.1.0-beta.6`) | ขั้นตอนถัดไป |
|---|---|---|
| **โปรแกรมอ่านเดสก์ท็อป Windows** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | รันตัวติดตั้ง (มีรุ่น `x86` และ `arm64` ด้วย) |
| **บรรทัดคำสั่ง Windows** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | รันตัวติดตั้ง แล้วเปิดเทอร์มินัลและรัน `rupdf --version` |
| **โปรแกรมอ่านเดสก์ท็อป macOS** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | เปิดไฟล์ `.dmg` แล้วลาก `RuPDF Viewer` ไปยัง Applications |
| **บรรทัดคำสั่ง macOS** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | แตกไฟล์แล้วนำ `rupdf` ไว้ใน `PATH` ของคุณ |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | รัน `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` (มีรุ่น `arm64` ด้วย) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | รัน `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` (มีรุ่น `aarch64` ด้วย) |
| **Linux รุ่นเก่า / Alpine / คอนเทนเนอร์** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | แตกไฟล์แล้วรันได้ทันที (ไม่ต้องพึ่งไลบรารีไดนามิก) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b6-cp39-abi3-*.whl` สำหรับระบบของคุณ | รัน `pip install --find-links . pyrupdf --pre` (**อย่า** ติดตั้ง `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | รัน `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | เพิ่มเข้า classpath (แตกไฟล์และแคชไลบรารี JNI ที่แนบมาให้อัตโนมัติ) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | วางใน `app/libs/` (รวมครบทั้ง 4 ABI) |
| **Apple iOS และ macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | แตกไฟล์และเพิ่มเป็น Swift Package ภายในเครื่อง |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | แตกไฟล์และรัน `npm install` กับ tarball ที่แนบมา |

การอัปเกรดแพ็กเกจ Debian `.deb` จาก `v0.1.0-beta.2` ต้องรัน `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb` เพียงครั้งเดียว เมทาดาทาแพ็กเกจใช้รุ่น `0.1.0~beta.6` เพื่อให้การอัปเกรดสู่ `0.1.0` รุ่นเต็มราบรื่น ดู [คู่มือการติดตั้ง](../getting-started/installation.md) ฉบับเต็มสำหรับ C/C++ SDK, ฟีเจอร์ Cargo และเทมเพลตตัวจัดการแพ็กเกจ

<a id="quickstart"></a>

## ⚡ เริ่มต้นเร็วด้วย 3 คำสั่ง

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

## ✨ สิ่งที่รวมอยู่ใน RuPDF

| หมวดหมู่ | จุดเด่น |
|---|---|
| 🖼️ **การเรนเดอร์และการแสดงผล** | ซอฟต์แวร์แรสเตอร์ไรเซอร์ Pure Rust, การจัดการสี ICC v2/v4, CMYK overprint, สตรีมแบบแถบ 600+ DPI (`rupdf raster`), โปรแกรมอ่านเดสก์ท็อป GPU เนทีฟ (`rupdf-viewer`) และ WebViewer บนเบราว์เซอร์แบบไร้เฟรมเวิร์ก (`apps/webviewer/`). |
| 🔄 **ไฟล์เข้า 29+ สู่ไฟล์ออก 35+ รูปแบบ** | เปิด PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT รุ่นเก่า, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, ไม่รองรับ `JB2`), OFD, คอมิก และตัวถอดรหัสภาพกว่า 15 ชนิด. ส่งออกเป็น PDF, EPS, SVG, รูปภาพ, สตรีมงานพิมพ์, Markdown, Office หรือ EPUB ด้วย `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **การแก้ไข ฟอร์ม และการลงนาม** | แก้ไขแบบสแนปช็อตที่แก้ทับไม่ได้, `merge`/`split`/`resize` ที่คงแท็กโครงสร้าง, AcroForms, `multifill`, XFDF/FDF, ตราประทับและเลข Bates, การตรวจสอบและเขียนแบบเบต้าสำหรับ PDF/A (`1b`–`4f`) และ PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD และการลงนาม SHA-256 PAdES / Ed25519. |
| 🔍 **ข้อความ ตาราง OCR และ RAG** | ดึงข้อความเรียงลำดับการอ่านรายหน้า (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), ตรวจจับตาราง 5 กลยุทธ์, แบ่งชังก์ RAG ตามหัวข้อ (`rupdf chunks`), ค้นหาแบบไตรแกรมและฟัซซี, OCR ออฟไลน์ด้วย Pure Rust (`ocrs`/`rten`) และบาร์โค้ด 21 ชนิด. |
| 🔐 **การลบข้อมูลลับถาวรและความปลอดภัย** | ล้างสตรีมเนื้อหา, พิกเซล, เป้าหมายลิงก์, ค่าฟอร์มแบบสตรีม, ชื่อเลเยอร์ OCG, ป้ายชื่อหน้า, เมทาดาทา JPEG และไฟล์แนบทั้งหมด พร้อมบังคับตรวจสอบซ้ำหลังบันทึกทั้งสตริง, ชื่อ PDF นอกมาตรฐาน และสตรีม คุมทั้งเวิร์กสเปซด้วย `#![forbid(unsafe_code)]`, `--timeout` และ `--strict-warnings`. |
| 🧩 **คราตแบบโมดูลาร์ MCP และ SDKs** | คราตหลัก `rupdf` (7 ฟีเจอร์ Cargo เสริม), คราต `ruoffice` เฉพาะงาน Office, CLI 44 คำสั่งย่อย (`rupdf`, รวม `pdfua` และ `raster`), เซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์ 11 เครื่องมือ (`rupdf-mcp`) พร้อมไบน์ดิง C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift และ `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 ผลทดสอบประสิทธิภาพอิสระ (`v0.1.0-beta.5`, 1 มกราคม 2027)

การตรวจสอบอิสระได้ทดสอบไบนารี **`v0.1.0-beta.5`** ที่เผยแพร่เมื่อวันที่ 1 มกราคม 2027 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, ใช้หนึ่งเธรดสำหรับการวาดเว้นแต่ระบุไว้) อ่านตารางฉบับเต็มและการแก้ไข `v0.1.0-beta.6` ที่ [เกณฑ์มาตรฐานและการตรวจสอบ](../benchmarks/index.md) และข้อจำกัดที่ [ข้อจำกัดที่ทราบ](../reference/known-limits.md)

| เกณฑ์มาตรฐาน | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | หมายเหตุและการอัปเดต `v0.1.0-beta.6` |
|---|---|---|---|---|
| **ไฟล์ผสม** (ใหม่ 40 / เดิม 40, เปิดใหม่ทุกไฟล์) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | อันดับ 1 ครบทั้ง 8 คอลัมน์ความเร็ว เวลาทำงานล้วน `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **เอกสารยาว** (ใหม่ 10 / เดิม 12, เปิดใหม่ทุกไฟล์) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | เวลาทำงานล้วน `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **หลายเธรด** (300 หน้า, 8 เธรด, CLI) | **`2.6 s`** | `9.8 s` | เธรดเดียว | 1 เธรด `8.3 s` เทียบ MuPDF `14.5 s` แรมใน 40 ไฟล์ใหม่ลดเหลือ **`27 MB`** ปกติ / **`49 MB`** สูงสุด |
| **ความเร็วข้อความ** (ใหม่ 40 / เดิม 40) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | หลายเธรดเป็นค่าเริ่มต้น เธรดเดียว `-T 1` `1.31 s` เทียบ MuPDF `1.42 s` |
| **ความแม่นยำภาพ** (ใหม่ 241 / เดิม 2,136 หน้า) | **`0 / 430`** / ถดถอย `0` | `4 / 442` | `0 / 435` | ผิดปกติ `0` บน GovDocs1 ใหม่ (Poppler `17 / 453`) และถดถอย `0` ใน 2,136 หน้าเดิม |
| **ความแม่นยำข้อความ** (เว็บ 254 / บทความ 15, คำและลำดับ) | `97.66%` / `94.13%` และ `95.46%` / `96.55%` | `97.11%` / `97.93%` และ `94.13%` / `98.17%` | `97.85%` / **`98.22%`** และ `94.28%` / `98.06%` | `--keep-hyphens` เพิ่มคำบนเว็บเป็น **`97.98%`** (ลำดับ `94.16%`) ลำดับเว็บเพิ่มจาก `93.57%` เป็น `94.13%` |
| **PDF เสียหาย** (ไฟล์เสียหายใหม่ 5,800 ไฟล์) | **`0` แครช / `0` ค้าง** (เปิดได้ `5,025`) | `0` แครช (`4` &gt;15 s) | `0` แครช (`4` &gt;15 s) | เปิดได้ `87%` (hayro แครช `1,115`, Poppler `7` &gt;15 s) ไฟล์ที่เปิดได้เฉพาะ RuPDF แสดงหน้าว่างพร้อมคำเตือน `45%` |
| **การปกปิดและลายเซ็น** (63 จุด / 18 ลายเซ็น) | **`0` รั่วไหล** (`54` สะอาด, `9` ปฏิเสธ), `17/18` ลายเซ็น | — | — | ไม่รั่วไหลทั้ง 63 จุด `clean -S` CFF ตรงพิกเซลใน MuPDF และ Poppler ยอมรับ 1 ลายเซ็นที่มีข้อมูลต่อท้ายพร้อมหมายเหตุ (เหมือน `pyHanko`) |
| **สีการพิมพ์** (500 แผ่นสี CMYK, CIE76) | เฉลี่ย **`1.6`** (`beta.4` `4.0`) | เฉลี่ย **`0.2`** | เฉลี่ย `0.7` | ค่าเฉลี่ยลดจาก `4.0` เหลือ **`1.6`** (Poppler `5.0`) CI ของ `beta.6` คงที่ `1.418` (`1.210` ที่ `K=100%`) |
| **PDF/A และ PDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 และ **`76/84`** UA-2 (`0` FP), `1,168/1,333` PDF/A | — | — | หน้าเล็ก `36/37` และ `55/62`, เอกสารจริง `13/158` (`57/158` เมื่อใส่ `-O`) รุ่น `beta.6` แก้ `W-01`–`W-14` (รอตรวจซ้ำ) |
---

<a id="cli-and-sdks"></a>

## 💻 ตัวอย่างโค้ดอย่างเร็ว

### Rust (`rupdf` และ `ruoffice`, Edition 2024, MSRV 1.93)

ระหว่างช่วงเบต้ายังไม่ได้เผยแพร่คราตขึ้น crates.io จึงให้ระบุแท็กรีลีส Git แบบตรึงรุ่น:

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

ชื่อแพ็กเกจอย่างเป็นทางการคือ **`pyrupdf`** (ไม่ใช่ `rupdf` ซึ่งเป็นโปรเจกต์อื่นที่ไม่เกี่ยวข้องบน PyPI) ติดตั้งไฟล์ wheel ที่ดาวน์โหลดด้วย `pip install --find-links . pyrupdf --pre`:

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

### ไบน์ดิงภาษาทั้งหมดและคู่มือการย้ายระบบ

| ระบบนิเวศ | เริ่มต้นเร็ว | เอกสารประกอบ |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [คู่มืออ้างอิง Python](../reference/python.md) · [ย้ายจาก PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS และ WebViewer** | `cd apps/webviewer && npm install && npm start` | [คู่มืออ้างอิง WASM และ TS](../reference/wasm-typescript.md) |
| **C11 และ C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [คู่มืออ้างอิง C, C++ และ C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [คู่มืออ้างอิง C, C++ และ C#](../reference/c-cpp-csharp.md) |
| **Java, Android และ iOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java, Android และ iOS](../reference/java-android.md) |
| **ย้ายจากเครื่องมืออื่น** | ตารางเทียบคำสั่ง CLI และ API แบบเคียงข้าง | [จาก MuPDF](../migration/from-mupdf.md) · [จาก PDFium, Poppler และ qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 ความปลอดภัยและความมั่นคง

- **เอนจิน Rust ปลอดภัย 100%.** คราตทั้ง 20 ตัวในเวิร์กสเปซบังคับใช้ `#![forbid(unsafe_code)]` และ `cargo deny` ห้าม `cc`, `cmake` และ `bindgen` ในเอนจินหลัก, CLI, MCP และเป้าหมาย WebAssembly
- **ควบคุมทรัพยากรและคำเตือนอย่างเข้มงวด.** ค่าจำกัด `Limits`, เพดาน Form XObject แบบแนวราบและซ้อนชั้น (`1,000,000`) พร้อมตัวกันการเรียกซ้ำขยายตัวที่ `4,096`, `--timeout <secs>`, `--max-form-expansions` และ `--strict-warnings` ช่วยปกป้องเซิร์ฟเวอร์จากไฟล์อันตราย
- **การลบข้อมูลลับที่ตรวจยืนยันได้และการรายงานแบบส่วนตัว.** `rupdf redact` ลบสตรีมเนื้อหา, พิกเซล, เป้าหมายลิงก์, ค่าฟอร์มแบบสตรีม, ชื่อ OCG, ป้ายชื่อหน้า, เมทาดาทา JPEG และไฟล์แนบทั้งหมดภายใต้ `--scrub-attachments` จากนั้นจะเปิดไฟล์ซ้ำเพื่อตรวจยืนยันสตริง, ชื่อ PDF นอกมาตรฐาน และสตรีมก่อนออกด้วยรหัส `0` รายงานช่องโหว่แบบส่วนตัวผ่าน [`SECURITY.md`](../../SECURITY.md) และอ่าน [โมเดลความปลอดภัย](../reference/security-and-safety.md)

---

<a id="build-it-yourself"></a>

## ⚙️ คอมไพล์จากซอร์สโค้ด

ต้องใช้ Rust `1.93+` (แชนเนล `stable` ใน [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) โดยไม่ต้องมีคอมไพเลอร์ C หรือ C++ สำหรับไลบรารีหลัก, CLI, MCP หรือ WebAssembly สำหรับการคอมไพล์ `rupdf-viewer` บนเดสก์ท็อป Linux ให้ติดตั้งเฮดเดอร์หน้าต่างของระบบ (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)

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

## 📜 เอกสารประกอบ กิตติกรรมประกาศ และสัญญาอนุญาต

- **เอกสารประกอบ:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (กระจก Read the Docs ที่ **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, ต้นฉบับใน [`docs/index.md`](../index.md))
- **ธรรมาภิบาลโปรเจกต์:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) และ [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)
- **ไลบรารีโอเพนซอร์สหลัก:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts และ skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs และ rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (`AGPL-3.0-or-later` พร้อม Font Exception) และ Adobe CMap Resources & Glyph List (3-Clause BSD)

เผยแพร่ภายใต้สัญญาอนุญาต **GNU Affero General Public License v3.0 หรือใหม่กว่า (`AGPL-3.0-or-later`)** ดูรายละเอียดฉบับเต็มใน [`LICENSE`](../../LICENSE)
