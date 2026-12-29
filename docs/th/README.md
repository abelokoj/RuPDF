<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>ภาษา:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### เร็ว ปลอดภัย ด้วย Pure Rust ล้วน

เอนจินจัดการเอกสารแบบอิสระที่ปลอดภัยด้านหน่วยความจำ 100% (`#![forbid(unsafe_code)]`) พัฒนาขึ้นใหม่ทั้งหมดด้วย Pure Rust โดยไม่มีไลบรารีเอนจิน C/C++ เลย ครอบคลุมทั้ง PDF, Office, อีบุ๊ก, EPS, SVG, OCR, บาร์โค้ด, การลบข้อมูลลับถาวร, การลงนามดิจิทัล และ RAG ผ่านคราตแบบโมดูลาร์ `rupdf` และ `ruoffice` เวิร์กสเปซนี้มาพร้อม CLI 43 คำสั่งย่อย, โปรแกรมอ่านเดสก์ท็อปเร่งความเร็วด้วย GPU, WebViewer บนเบราว์เซอร์, เซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์ และไบน์ดิงเนทีฟอีก 6 ภาษา

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="เวอร์ชัน v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android และ WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="สถานะ CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="ห้ามใช้ unsafe_code"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="รองรับไฟล์เข้า 29+ และไฟล์ออก 35+ รูปแบบ"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="เอกสารประกอบบน GitHub Pages"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="สัญญาอนุญาต AGPL-3.0-or-later"></a>

<a href="#why-it-exists">เหตุผลที่สร้าง</a> · <a href="#overview">ภาพรวม</a> · <a href="#independent-benchmarks">ผลทดสอบประสิทธิภาพ</a> · <a href="#download">ดาวน์โหลด</a> · <a href="#the-tour">เจาะลึกความสามารถ</a> · <a href="#security-and-safety">ความปลอดภัย</a> · <a href="#cli-and-sdks">CLI และ SDKs</a> · <a href="#faq">คำถามที่พบบ่อย</a> · <a href="#build-it-yourself">คอมไพล์เอง</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="ดาวน์โหลด v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="อ่านเอกสารประกอบ"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 เหตุผลที่สร้าง RuPDF

ไฟล์ PDF, ชุดเอกสาร Office, ฟอนต์ และรูปภาพฝังตัวที่ไม่น่าเชื่อถือ ถือเป็นหนึ่งในพื้นผิวการโจมตีของพาร์เซอร์ที่มีความเสี่ยงสูงสุดในซอฟต์แวร์ยุคใหม่ แต่ระบบประมวลผลเอกสารส่วนใหญ่ยังคงนำไลบรารี C และ C++ อายุหลายสิบปีมาต่อเข้าด้วยกันสำหรับการเรนเดอร์ พร้อมแยกรันไทม์ต่างหากสำหรับการแปลง Office และ OCR อีกทั้งยังอาศัยการวาดกล่องทับแบบเปราะบางในการปกปิดข้อมูลลับ และล็อกคอนเท็กซ์รายเธรดที่เป็นอุปสรรคต่อเซิร์ฟเวอร์มัลติคอร์และ WebAssembly

**RuPDF** เลือกเส้นทางใหม่ตั้งแต่ศูนย์ พาร์เซอร์ทุกตัว ตัวถอดรหัสภาพ ระบบจัดการสี ICC ตัวจัดรูปตัวอักษร OpenType ตัวแรสเตอร์ซอฟต์แวร์ เอนจินจัดหน้า Office/อีบุ๊ก ตัวอ่าน-สร้างบาร์โค้ด รันไทม์ OCR และระบบลงนามดิจิทัล ทั้งหมดอยู่ในเวิร์กสเปซ Pure Rust เดียวที่บังคับใช้ `#![forbid(unsafe_code)]` เอนจินนี้ปราศจากไลบรารี C/C++ และเปิดให้ใช้งานสแนปช็อตเอกสารแบบไม่เปลี่ยนแปลงที่รองรับ `Send + Sync` เอนจินเดียวขับเคลื่อนทั้ง CLI แบบมัลติคอล 43 คำสั่งย่อย, โปรแกรมอ่านเดสก์ท็อป GPU เนทีฟ, WebViewer บนเบราว์เซอร์, เซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์, คราต Rust แบบโมดูลาร์ (`rupdf` และ `ruoffice`) และไบน์ดิงเนทีฟอีก 6 ภาษา

> **สถานะเบต้า (`v0.1.0-beta.2`):** ตัวเรนเดอร์ การกู้คืนไฟล์เสียหาย เอนจินลบข้อมูลลับถาวร และตัวตรวจสอบลายเซ็นดิจิทัลของ RuPDF ผ่านการตรวจสอบอิสระเมื่อวันที่ 28–29 ธันวาคม 2026 เทียบกับ MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf และ pyHanko API สาธารณะและการตรวจสอบมาตรฐาน PDF/A ยังอยู่ระหว่างการพัฒนา และแพ็กเกจบน crates.io, PyPI (`pyrupdf`), npm และ NuGet ยังไม่ได้เผยแพร่ สำหรับการรับรองมาตรฐานเก็บถาวร PDF/A ที่มีผลผูกพันทางกฎหมาย ให้รัน [`veraPDF`](https://verapdf.org/) ภายนอกควบคู่ไปกับ RuPDF

---

<a id="overview"></a>

## 🚀 ภาพรวม

RuPDF ผสานเอกสารเลย์เอาต์คงที่ อีบุ๊กแบบปรับหน้าอัตโนมัติ เอกสาร Office รุ่นใหม่และรุ่นเก่า กราฟิกเวกเตอร์ และภาพแรสเตอร์ไว้ภายใต้ไปป์ไลน์ Pure Rust เดียวที่ปลอดภัยต่อการทำงานหลายเธรด ทุกอย่างทำงานแบบออฟไลน์โดยไม่ต้องใช้ทูลเชนคอมไพล์ C/C++ และไม่มีการเชื่อมต่อเครือข่ายแบบเงียบ

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ ความเร็วระดับ C/C++ อย่างปลอดภัย</h3><p>อัตราความคลาดเคลื่อนภาพเดี่ยวเพียง <b>0.21%</b> จาก PDF 572 ไฟล์ เท่ากับ PDFium และ hayro พร้อม <b>0 แครช</b> จากไฟล์เสียหาย 5,000 ไฟล์ เสมอกับ MuPDF และ PDFium บนหนังสือ 1,200 หน้า (<code>27.7 s</code> เฉพาะงาน) และ <b>เร็วกว่า ~2.5&times;</b> เมื่อเทียบกับ MuPDF CLI ที่ 8 เธรด</p></td>
<td width="33%" valign="top"><h3>🔐 ความปลอดภัยและการลบข้อมูลลับจริง</h3><p>บังคับใช้ <code>#![forbid(unsafe_code)]</code> ทั้งเวิร์กสเปซและนโยบายปลอดเอนจิน C/C++, เพดาน <code>Limits</code>/<code>--timeout</code> ขณะแปลคำสั่ง, กวาดล้างจุดซ่อนข้อมูลลับได้ <b>36/39</b> จุดในโหมดเริ่มต้น (เพิ่มการล้าง <code>/AF</code> และการสแกนหลังบันทึกใน <code>beta.2</code>) และตรวจจับการปลอมแปลงลายเซ็นได้ครบ <b>16/16</b> รูปแบบ</p></td>
<td width="33%" valign="top"><h3>🖥️ เอนจินเดียว ใช้ได้ทุกแพลตฟอร์ม</h3><p>รองรับไฟล์เข้า <b>29+</b> สู่ไฟล์ออก <b>35+</b> รูปแบบ (PDF, Office, EPS, อีบุ๊ก, OCR, บาร์โค้ด 21 ชนิด), คราต <code>rupdf</code> แบบโมดูลาร์และ <code>ruoffice</code> ขนาดกะทัดรัด, CLI 43 คำสั่งย่อย, ตัวอ่านเดสก์ท็อป GPU, WebViewer บนเบราว์เซอร์, เซิร์ฟเวอร์ MCP และ SDK เนทีฟ 6 ภาษา</p></td>
</tr>
</table>

### ✨ ความสามารถหลักของ RuPDF

| ด้าน | จุดเด่น |
| :--- | :--- |
| 🖼️ **การเรนเดอร์และการแสดงผล** | ตัวแรสเตอร์ซอฟต์แวร์คำนวณพื้นที่ครอบคลุมแม่นยำ, ระบบจัดการสี ICC v2/v4, CMYK และ spot overprint, การสตรีมแบบแบ่งแถบ 600+ DPI (`rupdf raster`), ตัวอ่านเดสก์ท็อป GPU เนทีฟด้วย `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) และ WebViewer ตั้งต้นสำหรับเบราว์เซอร์ (`apps/webviewer/`) |
| 🔄 **การแปลงไฟล์ครอบจักรวาล** | **รองรับไฟล์เข้า 29+ รูปแบบ** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT รุ่นเก่า, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, หนังสือการ์ตูน, โคเดกภาพ 15+ รูปแบบ) สู่ **ไฟล์ออก 35+ รูปแบบ** พร้อมพรีเซ็ตแฟล็กเดียว (`--preset archive\|print\|web\|rag\|editable`) |
| ✍️ **การแก้ไข การลงนาม และการลบข้อมูลลับ** | การแก้ไขแบบสแนปช็อตไม่เปลี่ยนแปลง `Edit`/`History`, ฟอร์ม AcroForms และ XFDF/FDF/`multifill`, ตราประทับแบบลบออกได้และเลข Bates, การลงนาม PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) และ Ed25519, ใบแจ้งหนี้อิเล็กทรอนิกส์ Factur-X/ZUGFeRD และการลบข้อมูลลับจากสตรีมเนื้อหาจริงพร้อม `--scrub-attachments` |
| 🔍 **ข้อความ ตาราง และ RAG** | ดึงข้อความตามลำดับการอ่านหรือสตรีมเนื้อหา (`--order stream`), ตรวจจับตารางแบบให้คะแนน 5 กลยุทธ์, แบ่งชิ้นส่วน RAG พร้อมบริบทหัวข้อ (`rupdf chunks` รวมถึง `tsv`, `hocr`, `alto`, `exact-html`), ค้นหาแบบ trigram และค้นหาคลุมเครือรองรับ OCR รวมถึง `rupdf intel` สำหรับ MathML/กราฟ/คู่คีย์-ค่า |
| 🏷️ **OCR และบาร์โค้ด 21 ชนิด** | OCR โครงข่ายประสาทแบบออฟไลน์ด้วย Pure Rust (`ocrs`/`rten` และ Safetensors) แบบเลือกหน้าเพื่อสร้างชั้น `ocr.pdf` ที่ค้นหาได้ พร้อมตัวเข้ารหัสและถอดรหัส Pure Rust ครบทั้ง 21 มาตรฐานบาร์โค้ด 1D/2D ของ ISO/IEC และ SMPTE ที่มีระบบแก้เอียงและลดสัญญาณรบกวนอัตโนมัติ |
| 🧩 **คราตแบบโมดูลาร์และ SDK** | ฟีเจอร์ Cargo แบบเพิ่มเติมได้ 7 ตัวบน `rupdf` + คราต `ruoffice` ขนาดกะทัดรัด, CLI มัลติคอล 43 คำสั่งย่อย, เซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์ 11 เครื่องมือ (`rupdf-mcp`), พร้อมไบน์ดิง C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android AAR 4-ABI, Apple iOS/macOS XCFramework และ `@rupdf/wasm` |

---

<a id="independent-benchmarks"></a>

## 📊 ผลทดสอบประสิทธิภาพอย่างอิสระ

การตรวจสอบอิสระได้วัดผลไบนารีรุ่น `v0.1.0-beta.1` เมื่อวันที่ 29 ธันวาคม 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, เอาต์พุตไม่บีบอัด 150 DPI, ค่ามัธยฐานจาก 3 รอบ และ 2 รอบสำหรับหนังสือยาว) ด้านล่างรายงานทั้งเวลา **เฉพาะงาน** (ตัดเวลาสตาร์ตอัปออก) และ **สตาร์ตอัปหนึ่งครั้งต่อไฟล์** ชุดไฟล์เหล่านี้ยังไม่เคยถูกใช้พัฒนาในวันที่ 28 ธันวาคม และผลตรวจตั้งแต่นั้นได้ถูกนำไปแก้ไขใน `v0.1.0-beta.2` ดังนั้นรุ่นถัดไปจะประเมินบนชุดไฟล์ใหม่แยกต่างหาก ดูช่วงความเชื่อมั่น ข้อควรระวัง และเกต CI ได้ที่ [ผลทดสอบประสิทธิภาพและการตรวจสอบ](../benchmarks/index.md)

| การทดสอบ | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | เอนจินอื่น |
|---|---|---|---|---|
| **ความแม่นยำด้านภาพ** (PDF 572 ไฟล์จาก GovDocs1 + SafeDocs, 1,031 หน้า, อัตราภาพผิดเพี้ยนเดี่ยว, ยิ่งต่ำยิ่งดี) | **`0.21%`** (2/952 หน้า, ตรงกับ MuPDF **98.9%**) | `0.41%` (4/965 หน้า) | `0.21%` (2/967 หน้า) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 หน้า) |
| **หนังสือขนาดยาว** (12 &times; 100 หน้า = 1,200 หน้า, เฉพาะงาน) | `27.7 s` (เสมอ) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **ไฟล์ผสม เฉพาะงาน** (40 ไฟล์ &le;8 หน้า, หักเวลาสตาร์ตอัป) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **ไฟล์ผสม สตาร์ต 1 ครั้ง/ไฟล์** (40 ไฟล์ &le;8 หน้า, รวมเวลาสตาร์ตอัป) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **เวลาสตาร์ตอัป** (หน้าว่าง / สแกนฟอนต์ไม่ได้ฝัง) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **มัลติเธรด** (8 เธรด, 300 หน้า, ค่ามัธยฐาน 3 รอบ, เฉพาะ CLI) | **`3.7 s`** (**เร็วกว่า MuPDF CLI ~2.5&times;**) | `9.0 s` | เธรดเดียว | 1 เธรด `9.6 s` เทียบ MuPDF CLI `13.0 s` (ผู้เรียกไลบรารี MuPDF สามารถรันขนานรายหน้าเองได้) |
| **PDF เสียหาย** (สุ่มทำลายไฟล์ 5,000 ไฟล์) | **`0` แครช / `0` ค้าง** (เปิดได้ `4,330`, ปฏิเสธ `670`) | `0` แครช (เปิดได้ `2,919`) | `0` แครช (เปิดได้ `2,892`, `1` ไฟล์ &gt;15 s) | Poppler `1` แครช (`2` &gt;15 s), hayro `986` แครช โดย 37% ของ 260 ไฟล์ที่ RuPDF เปิดได้ฝ่ายเดียวแสดงหน้าว่างพร้อมคำเตือน |
| **RAM สูงสุดเมื่อเจอไฟล์ DoS มุ่งร้าย** (16 ไฟล์) | **`532 MB`** | — | `5.1 GB` | RAM ปกติ 40 ไฟล์ของ RuPDF อยู่ที่ `31 MB` เทียบ MuPDF/PDFium `24 MB` และ Xpdf `20 MB` |
| **ความครอบคลุมการลบข้อมูลลับ** (39 จุดซ่อนข้อมูล, โหมดเริ่มต้น) | ล้างได้ **`36 / 39`** *(ไม่ใช้ `--scrub-attachments`)* | — | — | PyMuPDF ค่าเริ่มต้น `19 / 39`, ล้างเพิ่ม `25 / 39` โดย `beta.2` แก้การล้าง `/AF` และเพิ่มการตรวจสอบหลังบันทึก |
| **การปลอมแปลงลายเซ็นดิจิทัล** (16 การโจมตี) | ตรวจจับได้ **`16 / 16`** | — | — | เทียบเท่า `pyHanko 0.38.2` (`21/21` ทั้งไฟล์ถูกต้องและถูกแก้ไข) |

---

<a id="download"></a><a id="install"></a>

## 📥 ดาวน์โหลดและติดตั้ง

ระบบบิลด์อัตโนมัติ GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) เผยแพร่ไฟล์ที่ผ่านการตรวจสอบพร้อม `SHA256SUMS.txt` สำหรับ **`v0.1.0-beta.2`** บน **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** โดยผ่านด่านทดสอบควันฝั่งผู้ใช้บนสภาพแวดล้อมสะอาด Debian 12, Node 22, JVM 17 และ Python:

| แพลตฟอร์ม / เป้าหมาย | รูปแบบแพ็กเกจ (`v0.1.0-beta.2`) | หมายเหตุ |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` และ `.zip`, แพ็กเกจเฉพาะ `RuPDF-Viewer-*.msi`/`.zip`, SDK แบบแชร์ `rupdf-c-sdk-*.zip` และแบบสแตติก `rupdf-c-static-*.zip` | ไบนารีมัลติคอล `rupdf.exe` + ชิม `rupdf-raster.cmd` + `rupdf-mcp.exe` พร้อมฝัง `VERSIONINFO` และวันที่ออกรุ่น มีเทมเพลต Winget และ Scoop |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, C/C++ SDK แบบแชร์และสแตติก `.tar.gz` | บิลด์เนทีฟสำหรับ Apple Silicon, Intel และ Universal2 มีเทมเพลต Homebrew formula และ cask ใน `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, สแตติก `musl`, `i686`, `armv7`) | CLI และ `rupdf-viewer` แยกแพ็กเกจ `.tar.gz`, `.deb`, `.rpm`, C/C++ SDK แบบแชร์และสแตติก `.tar.gz` | บิลด์เดสก์ท็อปมุ่งเป้า `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) คู่กับบิลด์ `musl` สแตติกไร้ไลบรารีภายนอก มีเทมเพลต AppImage และ Flatpak |
| **Apple iOS และ macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | แพ็กเกจ SwiftPM (`Package.swift`, `RuPDF.xcframework` สำหรับ iOS, Simulator, macOS ด้วย `opt-level = "s"`), ตัวหุ้ม Swift และตัวอย่าง SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | รวมครบทั้ง 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86` ด้วย `opt-level = "s"`) + `AndroidDrawDevice` แบบ zero-copy + ตัวอย่าง Jetpack Compose |
| **แพ็กเกจภาษาโปรแกรม** | Python `pyrupdf` `cp39-abi3` wheels + sdist สะอาด, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (แตกไลบรารีเนทีฟที่ฝังไว้ให้อัตโนมัติ) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | คอมไพล์ล่วงหน้าสำหรับ Linux/macOS/Windows ตรวจสอบทุกไฟล์ที่ดาวน์โหลดเทียบกับ `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

ระหว่างช่วงเบต้ายังไม่ได้เผยแพร่คราตขึ้น crates.io จึงให้ระบุแท็กรีลีส Git แบบตรึงรุ่นไปก่อน:

```toml
[dependencies]
# เอนจินเต็มรูปแบบ (ฟีเจอร์เริ่มต้น: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# บิลด์เฉพาะ PDF ขนาดกะทัดรัด (ฟีเจอร์เพิ่มเติมได้, ตัดส่วนที่ไม่ใช้ทิ้งได้):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# คราตคู่ขนานเฉพาะ Office ขนาดเล็ก (ไม่มี JS, OCR หรือบาร์โค้ด):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

ดู [คู่มือการติดตั้ง](../getting-started/installation.md) ฉบับเต็มสำหรับแฟล็ก cross-compilation, การบิลด์ Android ด้วย `cargo-ndk` และเทมเพลตตัวจัดการแพ็กเกจใน `packaging/`

---

<a id="the-tour"></a>

## 🧭 เจาะลึกความสามารถ

### 📄 การเรนเดอร์ การแก้ไข และมาตรฐานเอกสาร

- **การเรนเดอร์ระดับ C/C++ ใน Rust ที่ปลอดภัย** ใช้ fixed-point DDA scanline stepping, แคชเส้นโครงร่างฟอนต์แบบไร้ล็อก `OnceLock`, แคชไกล์ฟ L1 ขนาด 2,048 ช่อง และการสตรีมทั้งหน้าโดยตรง (`PdfDocument::interpret_into`) เพื่อรักษาความเร็วสูง ไปป์ไลน์รองรับ RGB, Gray และ CMYK 8 บิตและ 16 บิต, ICC soft-proofing, overprint, soft mask และฟอนต์สี OpenType SVG/COLR
- **การแก้ไข PDF แบบไม่เปลี่ยนแปลงพร้อมประวัติสแนปช็อต** สร้าง รวม เรียงพิมพ์สองหน้า แยกหน้า ตัดขอบ ทำโปสเตอร์ ทำ Linearize (`clean -l`) ตัดเฉพาะชุดอักษรที่ใช้จริง และฟลัตเทน (`bake`) ผ่านสแนปช็อตที่ไม่เปลี่ยนแปลง รวมถึงแก้ไขวิดเจ็ต AcroForm เติมข้อมูลเป็นชุดจาก CSV/JSON (`multifill`) แลกเปลี่ยน FDF/XFDF และติดตราประทับแบบแท็กที่ถอดออกได้ ลายน้ำ หัว/ท้ายกระดาษ และเลข Bates
- **มาตรฐาน ใบแจ้งหนี้อิเล็กทรอนิกส์ และลายเซ็นดิจิทัล** ตรวจสอบและแปลงสู่ PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) และ PDF/X (`1a`/`3`/`4`) พร้อมฝังใบแจ้งหนี้ XML แบบ Factur-X, ZUGFeRD หรือ XRechnung และพอร์ตโฟลิโอ `/Collection` รองรับการลงนามและตรวจสอบ SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP และลายเซ็น `/MAC` ตาม ISO/TS 32004

### 🔄 การแปลงครอบจักรวาล Office และ EPS

- **จากไฟล์เข้า 29+ สู่ไฟล์ออก 35+ รูปแบบ** เปิดไฟล์เลย์เอาต์คงที่ อีบุ๊ก อาร์ไคฟ์ รูปภาพ และ Office ผ่าน API `Document` เดียว ส่งออกเป็น PDF, EPS, SVG, PNG, JPEG, JP2, TIFF หลายหน้า, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX หรือ EPUB หรือเลือกค่าตั้งต้นตามเป้าหมายด้วย `rupdf convert --preset <archive|print|web|rag|editable>`
- **อ่านและเขียน EPS แบบ Pure Rust ที่มีขอบเขตจำกัด** `DocumentFormat::Eps` ถอดรหัสไฟล์ ASCII `%!PS-Adobe-` EPSF และหัวไฟล์ไบนารี DOS EPS ด้วยซับเซ็ตกราฟิก PostScript แบบจำกัด (`copy` และโครงสร้างควบคุมที่จำกัดจำนวนขั้นและความลึก พร้อมระบุชื่อคำสั่งที่ไม่รองรับ) ขณะที่ `OutputFormat::Eps` ส่งออก `%!PS-Adobe-3.0 EPSF-3.0` ที่สะอาดพร้อม `%%BoundingBox` และ `%%HiResBoundingBox` ที่แม่นยำ
- **คราต `ruoffice` ขนาดเล็ก, HTML `Story` และเทมเพลต Mustache** เลือกใช้ `ruoffice` เมื่อต้องการเฉพาะ DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX หรือ Office รุ่นเก่าโดยไม่ต้องพ่วง JS, OCR หรือบาร์โค้ด สร้าง PDF แบ่งหน้าจาก HTML5/CSS/Taffy ด้วย `Story` หรือเติมเทมเพลต Mustache สำหรับ HTML และ Word `.docx` ด้วย `rupdf template`

### 🔍 การดึงข้อความ OCR และบาร์โค้ด

- **ข้อความมีโครงสร้างพร้อมเลือกลำดับได้** ดึงข้อความเชิงความหมาย สไตล์ และกรอบอักขระแม่นยำด้วย `ReadingOrder::Automatic`, `Layout`, `Tags` หรือเรียงตามสตรีมเนื้อหา (`--order <auto|stream|layout|visual|tags>`) เวอร์ชัน `0.1.0-beta.2` เพิ่มการคงไว้ซึ่งไกล์ฟช่องว่างพร้อมจุด, การตรวจจับระยะห่างตัวอักษร, การเชื่อมบรรทัดบนแนวฐานเดียวกัน และการจัดลำดับข้อความธรรมดารายหน้า
- **ตาราง ชิ้นส่วน RAG และความฉลาดด้านเอกสาร** ดึงตารางแบบให้คะแนน 5 กลยุทธ์ (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) และแบ่งชิ้นส่วน RAG พร้อมบริบทหัวข้อ (`rupdf chunks` รวมถึง `tsv`, `hocr`, `alto`, `exact-html`) เสริมด้วยการค้นหาแบบ trigram ถาวรหรือค้นหาคลุมเครือรองรับ OCR (`rupdf grep`) และการสกัดเลย์เอาต์ กราฟเป็นตาราง คู่คีย์-ค่า และ MathML ด้วย `rupdf intel`
- **OCR ออฟไลน์ด้วย Pure Rust และบาร์โค้ด 21 ชนิด** แปลงหน้าสแกนหรือบริเวณที่เป็นภาพให้กลายเป็นไฟล์ `ocr.pdf` ที่ค้นหาได้โดยใช้โมเดล `.rten` (`ocrs`/`rten`) หรือ Safetensors บนเครื่องโดยไม่มีการดาวน์โหลดอัตโนมัติ พร้อมเข้ารหัสและถอดรหัสครบทั้ง 21 มาตรฐานบาร์โค้ด 1D/2D ของ ISO/IEC และ SMPTE ที่มีตัวแก้เอียงและกรองจุดรบกวนอัตโนมัติ

### 🖥️ ตัวอ่านเดสก์ท็อป WebViewer และ MCP

- **ตัวอ่านเดสก์ท็อป GPU เนทีฟ (`rupdf-viewer`)** ตัวอ่านหลายแท็บข้ามแพลตฟอร์มด้วย `wgpu`, `winit` และ `AccessKit` นี้มาพร้อมแคชไทล์ LRU แบบมีเพดาน, โหมดมืดที่ถนอมสีรูปภาพ, โหมดย้อมสีทูโทน และ Night Light อีกทั้งเพิ่มการค้นหา SyncTeX ไป-กลับ, การโหลดแบบสตรีมผ่าน HTTPS range, ตัวเลือกการพิมพ์แบบโต้ตอบ (`PrintOptions`), คำอธิบายประกอบ, ฟอร์ม AcroForms และคีย์แมป JSON ที่ปรับแต่งได้
- **WebViewer บนเบราว์เซอร์แบบไม่พึ่งเฟรมเวิร์ก (`apps/webviewer/`)** ตัวอ่านโหมดมืด/สว่างพร้อมใช้งานที่ขับเคลื่อนด้วย `@rupdf/wasm` และ Web Worker `RenderPool` รองรับการลากวางไฟล์ ภาพย่อหน้า การซูม ไฮไลต์คำค้นหา คัดลอกข้อความ ส่งออก PNG และลิ้นชักข้อมูลเมตา/สารบัญ
- **เซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์ (`rupdf-mcp`) และ CLI มัลติคอล (`rupdf`)** เปิดบริการ 11 เครื่องมือเอกสารผ่าน JSON-RPC 2.0 stdio ภายใต้แซนด์บ็อกซ์ `AllowedRoot` ที่ผ่านการแปลงพาธมาตรฐานอย่างเข้มงวด พร้อมรันงานอัตโนมัติผ่านไบนารีมัลติคอล `rupdf` 43 คำสั่งย่อย รวมถึง `rupdf raster` และโฮสต์สคริปต์ JS แบบแซนด์บ็อกซ์ `rupdf run`

<a id="security-and-safety"></a>

### 🔒 ความปลอดภัยและความมั่นคง

เอกสารที่ไม่น่าเชื่อถือจะถูกปฏิบัติเสมือนอินพุตมุ่งร้ายในทุกชั้นของเวิร์กสเปซ

- **ความปลอดภัยระดับคอมไพล์และนโยบายปลอดเอนจิน C/C++** คราตทั้ง 20 ตัวในเวิร์กสเปซบังคับใช้ `#![forbid(unsafe_code)]` และ `#![forbid(unsafe_op_in_unsafe_fn)]` ขณะที่ `cargo deny` ห้าม `cc`, `cmake` และ `bindgen` ในเอนจินหลัก CLI เซิร์ฟเวอร์ MCP และเป้าหมาย WebAssembly
- **เพดานทรัพยากรเข้มงวด ตัวจำกัดเวลา และคำเตือนแบบเคร่งครัด** `Limits` และ `CancelToken` จำกัดขนาดสตรีมที่ถอดรหัส ขนาดพิกเซลและอัตราส่วนการบีบอัดภาพก่อนจองหน่วยความจำ การแตกขยาย Form XObject, จำนวนอีเวนต์แสดงผล และจำนวนอักขระขณะแปลคำสั่ง ความลึกของการเรียกซ้ำ และการทำงานของ JS ส่วน CLI เพิ่ม `--timeout <secs>` แบบโกลบอลสำหรับยกเลิกการทำงานร่วมกัน และ `--strict-warnings` เพื่อไม่ให้หน้าว่าง หน้าเสียหาย ไฟล์ `.xlsx` ว่าง ใบรับรองลงนามที่หมดอายุ หรือโคเดกที่ยังไม่รองรับ (เช่น AVIF) ผ่านไปอย่างเงียบ ๆ
- **การลบข้อมูลลับจริงและค่าเริ่มต้นการเข้ารหัสที่ปลอดภัย** `rupdf redact` เขียนสตรีมเนื้อหาใหม่ ล้างพิกเซลภาพ และแปลงเครื่องหมายคำพูดและขีดแบบตรงหรือโค้งให้ตรงกัน พร้อมเตือนเมื่อมี `uninspected_attachments` (รวมถึงไฟล์ `/AF` ระดับเอกสารและหน้า) และล้างลิงก์ไฟล์แนบกับสตรีม `/EF` ใต้พื้นหลังเมื่อใช้ `--scrub-attachments` การสแกนเปิดไฟล์ซ้ำหลังบันทึกแบบบังคับจะลบไฟล์ผลลัพธ์และออกด้วยรหัส `3` หากยังมีคำที่ต้องปกปิดหลงเหลืออยู่ การส่ง `-U` หรือ `-O` ให้ `rupdf clean` โดยไม่ระบุ `-E` จะตั้งค่าเริ่มต้นอย่างปลอดภัยเป็น `aes-256` (`aes-256-gcm` ถูกระบุชัดเจนว่าเป็นส่วนขยายทดลอง ISO/TS 32003 ที่ตัวอ่านภายนอกยังรองรับจำกัด)
- **การทดสอบ Fuzzing ต่อเนื่อง Soak Test และการรายงานช่องโหว่** มีเป้าหมาย libFuzzer 13 ชุดใต้ `fuzz/fuzz_targets/`, เกต fuzz-smoke 2,500 รอบใน CI, เกต soak 1,000 เอกสาร และ `0` แครชจาก PDF เสียหายแบบสุ่ม 5,000 ไฟล์ อ่านรายละเอียดทั้งหมดได้ที่ [โมเดลความปลอดภัยและความมั่นคง](../reference/security-and-safety.md) หรือรายงานช่องโหว่แบบส่วนตัวผ่าน [`SECURITY.md`](../../SECURITY.md)

<details>
<summary><b>คราตทั้ง 20 ตัวในเวิร์กสเปซ สำหรับผู้ที่ต้องการดูโครงสร้างเชิงลึก</b></summary>

<br>

คราต Pure Rust จำนวน 20 ตัวที่บังคับใช้ `#![forbid(unsafe_code)]` (Edition 2024, MSRV 1.93) รวมกันเป็นเวิร์กสเปซเดียวที่สะอาดและตรวจสอบได้ง่าย:

| คราต | หน้าที่รับผิดชอบ |
|---|---|
| `crates/rupdf` | ฟาซาดหลายรูปแบบแบบรวมศูนย์ที่รองรับ `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, ตัวเขียน, การเปรียบเทียบ, การตรวจสอบ, การจัดหน้าใหม่) พร้อมฟีเจอร์ Cargo เพิ่มเติมได้ 7 ตัว |
| `crates/ruoffice` | ฟาซาด Office ขนาดเล็กด้วย Pure Rust (`OfficeDocument`, `OfficePage`, เทมเพลต, `pdf-export` แบบเลือกเปิด) ปราศจาก JS, OCR และบาร์โค้ด |
| `crates/core` | เรขาคณิต (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), อาร์ไคฟ์ (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | ฟิลเตอร์สตรีม (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, predictors), ตัวถอดรหัสภาพ 15+ รูปแบบ, การเข้ารหัส Pure Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | จัดการโปรไฟล์ ICC v2/v4, ปริภูมิสี Device/Calibrated/Lab/Indexed/Separation/DeviceN, soft-proofing, overprint |
| `crates/font` | แยกวิเคราะห์ OpenType/TrueType/CFF/Type 1, การจัดรูป HarfRust, Adobe CJK CMaps, การตัดชุดฟอนต์ย่อย, ฟอนต์สี (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | รันไทม์ JavaScript แบบแซนด์บ็อกซ์ที่ควบคุมงบประมาณได้ (`boa_engine`) จำกัดจำนวนขั้น หน่วยความจำ และความลึก |
| `crates/display` | โปรโตคอล `Device` ไม่ขึ้นกับรูปแบบไฟล์, การบันทึก/เล่นซ้ำ `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | พาร์เซอร์ PDF 1.0–2.0 อิสระ, ซ่อม XRef, `Edit`/`History` แบบไม่เปลี่ยนแปลง, ตัวแปลคำสั่ง, AcroForms, การลบข้อมูลลับ, ลงนาม PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | จัดหน้า HTML5/CSS/Taffy ด้วย `Story` และ `Book`, อีบุ๊ก (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office, รูปแบบคงที่ (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), เทมเพลต, XFA |
| `crates/render` | ตัวแรสเตอร์ซอฟต์แวร์คำนวณพื้นที่แม่นยำ, `Pixmap`, การสตรีมแบบแถบ, แคชไกล์ฟ/เส้นโครงร่างความหนาแน่นสูง, การแบ่งไทล์ |
| `crates/stext` | ดึงข้อความมีโครงสร้าง (`TextPage`), จัดลำดับการอ่าน, ตารางให้คะแนน 5 กลยุทธ์, ค้นหาตรงตัว/regex/คลุมเครือ, `SearchIndex` แบบ trigram, MathML |
| `crates/output` | ตัวเขียนไฟล์ที่ไม่ใช่ PDF 34 รูปแบบ (แรสเตอร์, TIFF หลายหน้า, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | ตัวเข้ารหัสและถอดรหัส Pure Rust ครบทั้ง 21 มาตรฐาน 1D/2D พร้อม Radon deskew และ median despeckle |
| `crates/ocr` | OCR แบบเลือกหน้าด้วย Pure Rust (`ocrs`/`rten` + Safetensors), แก้เอียง/ไบนาไรซ์, เอาต์พุต `ocr.*` และวิเคราะห์เลย์เอาต์/กราฟ/KV |
| `crates/cli` | CLI มัลติคอล `rupdf` 43 คำสั่งย่อย (รวม `rupdf raster` และโฮสต์ JS `rupdf run`) พร้อมไบนารีเดี่ยว `rupdf-raster` |
| `crates/viewer` | ตัวอ่านเดสก์ท็อป GPU ข้ามแพลตฟอร์ม (`wgpu` + `winit` + `AccessKit`) พร้อมแท็บ โหมดมืด SyncTeX สตรีม HTTPS และกล่องโต้ตอบพิมพ์ |
| `crates/mcp` | เซิร์ฟเวอร์ Model Context Protocol (MCP) JSON-RPC 2.0 stdio ให้บริการ 11 เครื่องมือในแซนด์บ็อกซ์ `AllowedRoot` |
| `crates/parity` | ชุดทดสอบเปรียบเทียบความเข้ากันได้, ตัวรันชุด PDF 1,017 ไฟล์จริง, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak และเบนช์มาร์ก CI |
| `crates/xtask` | งานตรวจสอบเวิร์กสเปซ ดึงชุดข้อมูลทดสอบภายนอก และงานอัตโนมัติ |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI และ SDKs

### CLI (`rupdf` และ `rupdf raster`)

```bash
# ตรวจสอบเมตาดาตาและเรนเดอร์หน้า 1-3 ที่ 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# แปลงไฟล์ด้วยพรีเซ็ตแฟล็กเดียว (archive | print | web | rag | editable) หรือแปลงไป/กลับ EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# ดึงข้อความอย่างปลอดภัยบนเซิร์ฟเวอร์ตามลำดับสตรีมพร้อม timeout และ strict warnings
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# ลบข้อมูล PII ถาวร + ล้างไฟล์แนบฝังตัว (คืนรหัสออก 3 หากพบ 0 รายการหรือยังมีไฟล์แนบที่ไม่ได้ตรวจ)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# แรสเตอร์เครื่องพิมพ์แบบแบ่งแถบ 600 DPI ผ่านมัลติคอล `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` และ `ruoffice`)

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

แพ็กเกจ Python อย่างเป็นทางการของ RuPDF คือ **`pyrupdf`** (ไม่ใช่ `rupdf` ซึ่งเป็นโปรเจกต์อื่นที่ไม่เกี่ยวข้องบน PyPI) ติดตั้งไฟล์ wheel จาก GitHub Releases (หรือ `pip install pyrupdf` เมื่อเปิดการเผยแพร่บน PyPI):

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
<summary><b>คู่มืออ้างอิงฉบับย่อสำหรับไบน์ดิงทั้ง 6 ภาษาและ WebViewer</b></summary>

<br>

| ระบบนิเวศ | พาธและแพ็กเกจ | การบิลด์ / ติดตั้งอย่างรวดเร็ว | คู่มือ |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, `abi3-py39` ปล่อย GIL) | `pip install pyrupdf-*.whl` หรือ `cd bindings/python && maturin develop --release` | [อ้างอิง Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [อ้างอิง WASM และ TS](../reference/wasm-typescript.md) |
| **Browser WebViewer** | `apps/webviewer/` (ตัวอ่านตั้งต้นไร้เฟรมเวิร์ก) | `cd apps/webviewer && npm install && npm start` | [อ้างอิง WASM และ TS](../reference/wasm-typescript.md) |
| **Apple iOS และ macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + ตัวอย่าง SwiftUI) | เพิ่มโฟลเดอร์ `rupdf-*-apple-xcframework` ที่แตกไฟล์แล้วเป็น Swift Package | [อ้างอิง Java, Android และ iOS](../reference/java-android.md) |
| **Android และ JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` AAR 4-ABI) | วาง `rupdf-*-android.aar` ใน `app/libs/` หรือรัน `cd bindings/java && ./gradlew test` | [อ้างอิง Java, Android และ iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, รองรับ Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [อ้างอิง C, C++ และ C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [อ้างอิง C, C++ และ C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ คำถามที่พบบ่อย

<details>
<summary><b>RuPDF มีการลิงก์ไลบรารี C หรือ C++ หรือไม่?</b></summary>
<br>
ไม่มีการคอมไพล์หรือลิงก์ไลบรารี C หรือ C++ ใด ๆ ในเอนจินหลัก CLI เซิร์ฟเวอร์ MCP หรือบิลด์ WebAssembly เลย ทุกครั้งที่พุชโค้ด ระบบ CI จะรัน <code>cargo deny</code> ด้วยนโยบาย <code>deny.toml</code> ที่ห้าม <code>cmake</code>, <code>bindgen</code> และ <code>cc</code> ทั้งเป้าหมายเดสก์ท็อปและ <code>wasm32-unknown-unknown</code> โดยอนุญาตข้อยกเว้นเฉพาะจุดเพียงจุดเดียวสำหรับระบบหน้าต่าง Wayland บนเดสก์ท็อป Linux ใน <code>rupdf-viewer</code>
</details>

<details>
<summary><b>สามารถลดขนาด dependency ด้วย Cargo features หรือ <code>ruoffice</code> ได้หรือไม่?</b></summary>
<br>
ได้ คราตระดับบน <code>rupdf</code> มีแฟล็กฟีเจอร์แบบเพิ่มเติม 7 รายการ (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>) ซึ่งเปิดเป็นค่าเริ่มต้นทั้งหมดและผ่านการตรวจสอบภายใต้ <code>--no-default-features</code> ใน CI หากคุณต้องการเฉพาะเอกสาร Office และเทมเพลตโดยไม่ใช้ JS, OCR หรือบาร์โค้ด สามารถใช้คราตขนาดเล็ก <code>ruoffice</code> ได้โดยตรง (พร้อมฟีเจอร์เสริม <code>pdf-export</code>) โดยรองรับ DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX และ DOC/XLS/PPT รุ่นเก่า
</details>

<details>
<summary><b>RuPDF เทียบกับ MuPDF, PDFium และ Poppler เป็นอย่างไร?</b></summary>
<br>
บนชุดไฟล์ PDF จากเว็บ GovDocs1 และ SafeDocs 572 ไฟล์ (1,031 หน้า) RuPDF ทำอัตราความคลาดเคลื่อนภาพเดี่ยวได้ <code>0.21%</code> และตรงกับ MuPDF ถึง <code>98.9%</code> ซึ่งเท่ากับ PDFium และ hayro พร้อมดีกว่า MuPDF 1.28.7 (<code>0.41%</code>) และ Poppler (<code>1.54%</code>) บนหนังสือ 12 &times; 100 หน้า (เฉพาะงาน) RuPDF เสมอกับ MuPDF และ PDFium (<code>27.7 s</code> เทียบ <code>27.8 s</code> และ <code>28.1 s</code>) บนไฟล์ผสม 40 ไฟล์ MuPDF และ PDFium นำเล็กน้อยแบบเฉพาะงาน (<code>11.0 s</code> และ <code>10.7 s</code> เทียบ RuPDF <code>11.7 s</code>) ขณะที่ RuPDF นำ PDFium แบบรวมสตาร์ตต่อไฟล์ (<code>12.0 s</code> เทียบ <code>13.4 s</code>) ที่ 8 เธรด RuPDF เร็วกว่า MuPDF CLI ราว ~2.5&times; (<code>3.7 s</code> เทียบ <code>9.0 s</code> เฉพาะ CLI) และมี <code>0</code> แครชจาก PDF เสียหาย 5,000 ไฟล์ ดูข้อมูลและข้อควรระวังทั้งหมดใน <a href="../benchmarks/index.md">ผลทดสอบประสิทธิภาพและการตรวจสอบ</a>
</details>

<details>
<summary><b>ตัวตรวจสอบ PDF/A ของ RuPDF เพียงพอสำหรับการรับรองมาตรฐานเก็บถาวรที่มีผลทางกฎหมายหรือไม่?</b></summary>
<br>
ยังไม่เพียงพอด้วยตัวมันเองในปัจจุบัน RuPDF ตรวจไวยากรณ์โครงสร้างรวมถึงกฎ PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) และ PDF/UA ทั้งชนิดค่าพร็อพเพอร์ตี้ XMP และชนิดคอนเทนเนอร์ RDF โดย CI ติดตามความแม่นยำต่อเนื่องกับชุดทดสอบสาธารณะ <code>veraPDF</code> ฉบับเต็ม เมื่อไม่พบปัญหาจะรายงานว่า <i>"no issues detected by RuPDF's built-in checks"</i> สำหรับการรับรองการเก็บถาวรที่มีผลทางกฎหมาย ให้รัน <a href="https://verapdf.org/"><code>veraPDF</code></a> ภายนอกร่วมกับ RuPDF
</details>

<details>
<summary><b>RuPDF ป้องกันเซิร์ฟเวอร์จาก PDF มุ่งร้ายและการลบข้อมูลลับไม่สมบูรณ์ได้อย่างไร?</b></summary>
<br>
คราตทั้ง 20 ตัวในเวิร์กสเปซห้ามโค้ด <code>unsafe</code> และบังคับใช้ <code>Limits</code> คู่กับ <code>CancelToken</code> แบบร่วมมือ โดยกำหนดเพดานพิกเซลภาพและอัตราการคลายบีบอัดก่อนจองหน่วยความจำ เพดาน Form XObject, อีเวนต์แสดงผล และจำนวนอักขระต่อหน้าขณะแปลคำสั่ง ควบคู่กับ CLI <code>--timeout &lt;secs&gt;</code> และ <code>--strict-warnings</code> บนไฟล์ DoS มุ่งร้าย 16 ไฟล์ RuPDF ใช้หน่วยความจำเรนเดอร์สูงสุดเพียง <code>532 MB</code> เทียบกับ <code>5.1 GB</code> ของ PDFium ด้านความเป็นส่วนตัว <code>rupdf redact</code> ล้างจุดซ่อนข้อมูลได้ <code>36/39</code> จุดในโหมดเริ่มต้น ลบไฟล์แนบ <code>/AF</code> และ <code>/EF</code> เมื่อใช้ <code>--scrub-attachments</code> และรันการสแกนเปิดไฟล์ซ้ำหลังบันทึกแบบบังคับ หากยังมีคำต้องปกปิดหลงเหลือ ไม่พบข้อมูลที่ตรงกัน หรือยังมีไฟล์แนบที่ไม่ได้ตรวจสอบ จะออกด้วยรหัส <code>3</code>
</details>

<details>
<summary><b>มีไบนารีสำเร็จรูปสำหรับแพลตฟอร์มและภาษาโปรแกรมใดบ้าง?</b></summary>
<br>
ทุก GitHub Release แจกจ่ายไฟล์เก็บถาวรและตัวติดตั้งสำเร็จรูปของ CLI, MCP และ Viewer สำหรับ Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) และ Linux (<code>glibc 2.35+</code> สำหรับ <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> พร้อมสแตติก <code>musl</code>) รีลีสยังรวม C/C++ SDK แบบแชร์และสแตติก, Python <code>pyrupdf</code> <code>cp39-abi3</code> wheels, Android AAR 4-ABI และแพ็กเกจ Swift <code>RuPDF.xcframework</code> สำหรับ Apple iOS/macOS พร้อมแพ็กเกจ .NET 8 NuGet แบบ multi-RID, Java JAR ที่แตกไบนารี JNI ที่รวมมาให้อัตโนมัติ และทาร์บอล <code>@rupdf/wasm</code> สำหรับเว็บ/bundler/Node
</details>

<details>
<summary><b>RuPDF ใช้สัญญาอนุญาตแบบใด?</b></summary>
<br>
RuPDF เผยแพร่ภายใต้สัญญาอนุญาต <b>GNU Affero General Public License v3.0 หรือใหม่กว่า (<code>AGPL-3.0-or-later</code>)</b> ซึ่งสอดคล้องกับฟอนต์ URW Base 35 ที่รวมมาด้วย (พร้อมข้อยกเว้นการฝังฟอนต์มาตรฐานสำหรับ PostScript/PDF) dependency ภายนอกของ Rust ทุกตัวผ่านการตรวจสอบเทียบกับรายการอนุญาต SPDX อย่างชัดแจ้งใน <code>deny.toml</code> และระบุไว้ใน <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ คอมไพล์ด้วยตัวเอง

ต้องใช้ Rust `1.93+` (แชนเนล `stable` ใน [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024) ไม่จำเป็นต้องติดตั้งคอมไพเลอร์ C หรือ C++ สำหรับไลบรารี Rust, CLI, เซิร์ฟเวอร์ MCP หรือบิลด์ WebAssembly หากคอมไพล์ `rupdf-viewer` บนเดสก์ท็อป Linux ให้ติดตั้งเฮดเดอร์ระบบหน้าต่างของเครื่อง (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)

```bash
# ติดตั้ง CLI มัลติคอล, ตัวอ่านเดสก์ท็อป GPU หรือเซิร์ฟเวอร์ MCP แบบแซนด์บ็อกซ์
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# ตรวจสอบทั้งเวิร์กสเปซ: การจัดรูปแบบ, clippy (-D warnings), ชุดทดสอบ, สัญญาอนุญาต/นโยบาย และเอกสาร
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>โครงสร้างโปรเจกต์</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # การตั้งค่าและนามแฝงของ Cargo
├── .github/
│   └── workflows/              # ไปป์ไลน์ CI, เอกสาร GitHub Pages, wild-corpus (1,017 PDF), fuzz และ release
├── apps/
│   └── webviewer/              # WebViewer แบบโต้ตอบบนเบราว์เซอร์ไร้เฟรมเวิร์ก (@rupdf/wasm + RenderPool)
├── assets/                     # โลโก้เวกเตอร์ Folded-Forge R และชุดอัตลักษณ์แบรนด์
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + ตัวหุ้ม C++20 RAII แบบ header-only (`rupdf.hpp`)
│   ├── csharp/                 # ไบน์ดิง .NET 8 C# ที่รองรับ NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # แพ็กเกจ SwiftPM (`Package.swift`), ตัวหุ้ม Swift และตัวอย่าง SwiftUI
│   ├── java/                   # ไบน์ดิง JNI สำหรับ JVM 17+, Android AAR 4-ABI และตัวอย่าง Jetpack Compose
│   ├── python/                 # PyO3 wheel แบบ Pure Rust สำหรับ `abi3-py39` (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) และ Web Worker `RenderPool`
├── crates/                     # คราต Pure Rust 20 ตัวในเวิร์กสเปซที่บังคับใช้ `#![forbid(unsafe_code)]`
│   ├── barcode/                # โคเดกบาร์โค้ด 1D/2D Pure Rust 21 ชนิด + แก้เอียง/ลดจุดรบกวน
│   ├── cli/                    # CLI มัลติคอล `rupdf` 43 คำสั่งย่อย + `rupdf-raster`
│   ├── codec/                  # ฟิลเตอร์สตรีม, โคเดกภาพ 15+ ชนิด และการเข้ารหัส Pure Rust
│   ├── color/                  # จัดการสี ICC v2/v4, แยกสี CMYK/spot และ overprint
│   ├── core/                   # เรขาคณิต, ขีดจำกัด, การยกเลิก, อาร์ไคฟ์ และการตรวจจับ 29+ รูปแบบ
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` ที่เป็นอิสระจากรูปแบบไฟล์
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust shaping, Adobe CMaps และ subsetting
│   ├── js/                     # เอนจิน JavaScript แบบแซนด์บ็อกซ์และจำกัดงบ (`boa_engine`)
│   ├── mcp/                    # เซิร์ฟเวอร์ Model Context Protocol JSON-RPC 2.0 แบบแซนด์บ็อกซ์ (11 เครื่องมือ)
│   ├── ocr/                    # OCR ด้วย Pure Rust `ocrs`/`rten` และ Safetensors + วิเคราะห์เลย์เอาต์/กราฟ/KV
│   ├── output/                 # ตัวเขียนไฟล์ที่ไม่ใช่ PDF 34 รูปแบบ (แรสเตอร์, TIFF, พิมพ์, EPS, SVG, Office, RAG)
│   ├── parity/                 # ชุดทดสอบเทียบความเข้ากันได้, wild-corpus, veraPDF และเกต linearization
│   ├── pdf/                    # เอนจิน PDF 1.0-2.0 อิสระ, แก้ไข, ลบข้อมูลลับ, ลงนาม, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, อีบุ๊ก, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # ตัวแรสเตอร์ซอฟต์แวร์คำนวณพื้นที่แม่นยำ, `Pixmap`, แถบและไทล์
│   ├── ruoffice/               # ฟาซาด Office ขนาดเล็กด้วย Pure Rust (`OfficeDocument`, เทมเพลต, ส่งออก PDF)
│   ├── rupdf/                  # ฟาซาดรวมศูนย์ `Send + Sync` พร้อมฟีเจอร์ Cargo 7 โมดูล
│   ├── stext/                  # ข้อความมีโครงสร้าง, ลำดับการอ่าน, ตาราง 5 กลยุทธ์, ค้นหา trigram/คลุมเครือ
│   ├── viewer/                 # ตัวอ่านเดสก์ท็อปข้ามแพลตฟอร์ม (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # งานตรวจสอบเวิร์กสเปซและระบบอัตโนมัติสำหรับชุดไฟล์ภายนอก
├── docs/
│   ├── images/                 # แบนเนอร์ SVG Folded-Forge ปรับตามธีมมืด/สว่าง
│   └── ...                     # พอร์ทัลเอกสาร 25 หน้าบน GitHub Pages / Material for MkDocs และ README แปลภาษา
├── fuzz/                       # ฮาร์เนส libFuzzer แยกอิสระ 13 ชุด
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # ไฟล์รายการและชุดทดสอบภายนอกที่ตรึง SHA-256
├── tools/                      # เครื่องมือเสริมสำหรับ differential oracle
├── .readthedocs.yaml           # การตั้งค่ามิเรอร์ทางเลือก Read the Docs v2
├── Cargo.toml                  # ไฟล์แมนิเฟสต์เวิร์กสเปซ 20 คราตและลินต์ forbid(unsafe_code)
├── CONTRIBUTING.md             # กฎการพัฒนาแบบอิสระและเช็กลิสต์สำหรับ PR
├── LICENSE                     # สัญญาอนุญาต GNU Affero General Public License v3.0 หรือใหม่กว่า
├── SECURITY.md                 # นโยบายการรายงานช่องโหว่ด้านความปลอดภัยและรุ่นที่รองรับ
├── THIRD_PARTY_NOTICES.md      # การระบุเครดิต dependency, ฟอนต์, CMap และรายการไกล์ฟทั้งหมด
├── deny.toml                   # นโยบายปลอดบิลด์ C/C++ และรายการอนุญาต SPDX
├── mkdocs.yml                  # การตั้งค่า Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # เวอร์ชัน Rust stable ที่ตรึงไว้พร้อมคอมโพเนนต์ rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 กิตติกรรมประกาศและสัญญาอนุญาต

RuPDF เป็นการพัฒนาขึ้นอย่างอิสระ ผู้ร่วมพัฒนาศึกษาจากข้อกำหนดมาตรฐานเปิดและเอนจินที่ใช้งานแพร่หลายโดยไม่คัดลอกโค้ด กฎการมีส่วนร่วมทั้งหมดอยู่ใน [`CONTRIBUTING.md`](../../CONTRIBUTING.md), การรายงานด้านความปลอดภัยอยู่ใน [`SECURITY.md`](../../SECURITY.md) และรายละเอียดเครดิตคราตบุคคลที่สาม ฟอนต์ CMap และรายการไกล์ฟอยู่ใน [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md) พอร์ทัลเอกสารผู้ใช้และ API ฉบับสมบูรณ์ให้บริการที่ **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (ต้นฉบับใน [`docs/index.md`](../index.md))

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** และ **[fontique](https://github.com/linebender/parley)** สำหรับการจัดรูป OpenType, ถอดรหัสเส้นโครงร่าง และค้นหาฟอนต์บนเครื่องด้วย Pure Rust
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** และ **[comrak](https://github.com/kivikakk/comrak)** สำหรับการจัดเลย์เอาต์ HTML5, CSS Flexbox/Grid และ CommonMark
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** สำหรับ OCR โครงข่ายประสาทแบบออฟไลน์ด้วย Pure Rust และ **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** สำหรับการแสดงผล GPU เนทีฟและการช่วยการเข้าถึงผ่านโปรแกรมอ่านหน้าจอของระบบปฏิบัติการ
- **ฟอนต์ URW Base 35** (`AGPL-3.0-or-later` พร้อม Font Exception) และ **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD)

เผยแพร่ภายใต้สัญญาอนุญาต **GNU Affero General Public License v3.0 หรือใหม่กว่า (`AGPL-3.0-or-later`)** ดูข้อความฉบับเต็มได้ที่ [`LICENSE`](../../LICENSE)
