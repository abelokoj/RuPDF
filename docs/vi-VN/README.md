<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Ngôn ngữ:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Nhanh. An toàn. Thuần Rust.

Một bộ máy xử lý tài liệu đa định dạng độc lập, an toàn bộ nhớ 100% (`#![forbid(unsafe_code)]`), được xây dựng từ đầu bằng Rust thuần với không phụ thuộc C/C++. Bộ máy bao phủ PDF, Office, sách điện tử, EPS, SVG, OCR, mã vạch, xóa ẩn dữ liệu nhạy cảm (redaction), ký số và RAG thông qua các crate mô-đun `rupdf` và `ruoffice`. Workspace đi kèm CLI 43 lệnh con, trình xem desktop GPU gốc, WebViewer trên trình duyệt, máy chủ MCP chạy trong sandbox và sáu bộ binding ngôn ngữ gốc.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Lý do ra đời</a> · <a href="#overview">Tổng quan</a> · <a href="#independent-benchmarks">Đánh giá hiệu năng</a> · <a href="#download">Tải xuống</a> · <a href="#the-tour">Khám phá tính năng</a> · <a href="#security-and-safety">Bảo mật</a> · <a href="#cli-and-sdks">CLI &amp; SDK</a> · <a href="#faq">Câu hỏi thường gặp</a> · <a href="#build-it-yourself">Tự biên dịch</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="Tải v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="Đọc tài liệu"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Lý do ra đời

Các tệp PDF, tài liệu Office, phông chữ và hình ảnh nhúng không đáng tin cậy là một trong những bề mặt tấn công trình phân tích cú pháp (parser) rủi ro nhất trong phần mềm hiện đại. Tuy vậy, phần lớn hệ thống xử lý tài liệu vẫn phải chắp vá các thư viện dựng hình C/C++ hàng chục năm tuổi cùng những runtime riêng lẻ cho chuyển đổi Office và OCR. Chúng cũng phụ thuộc vào lớp che phủ đen dễ bị lộ văn bản gốc và các khóa ngữ cảnh theo luồng không thân thiện với máy chủ đa nhân hay WebAssembly.

**RuPDF** chọn hướng tiếp cận xây dựng lại hoàn toàn từ đầu. Mọi bộ phân tích, codec ảnh, đường ống màu ICC, bộ định hình chữ OpenType, trình raster hóa phần mềm, bộ dàn trang Office/sách điện tử, codec mã vạch, runtime OCR và bộ ký số mật mã đều nằm trong một workspace thuần Rust duy nhất áp dụng `#![forbid(unsafe_code)]`. Bộ máy không có phụ thuộc C/C++ ở lõi và cung cấp snapshot tài liệu bất biến `Send + Sync`. Một bộ máy duy nhất vận hành CLI đa lệnh 43 lệnh con, trình xem desktop GPU gốc, WebViewer trên trình duyệt, máy chủ MCP chạy trong sandbox, các crate Rust mô-đun (`rupdf` và `ruoffice`) cùng sáu bộ binding ngôn ngữ gốc.

> **Trạng thái Beta (`v0.1.0-beta.1`):** Bộ dựng hình, khả năng phục hồi tệp hỏng, công cụ xóa ẩn dữ liệu và bộ xác minh chữ ký số của RuPDF đã được đo đạc độc lập đối chiếu với MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf và pyHanko. Các API công khai và kiểm tra chuẩn PDF/A vẫn đang tiếp tục hoàn thiện. Với nhu cầu chứng nhận lưu trữ PDF/A có giá trị pháp lý, hãy chạy thêm công cụ [`veraPDF`](https://verapdf.org/) bên ngoài song song với RuPDF.

---

<a id="overview"></a>

## 🚀 Tổng quan

RuPDF hợp nhất tài liệu bố cục cố định, sách điện tử tự co giãn, bộ tài liệu Office hiện đại và đời cũ, đồ họa vector cùng ảnh raster vào cùng một pipeline thuần Rust an toàn đa luồng. Mọi tính năng đều chạy hoàn toàn ngoại tuyến, không cần chuỗi công cụ C/C++ và không thực hiện bất kỳ kết nối mạng ngầm nào.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Tốc độ ngang C/C++ mà an toàn</h3><p>Tỷ lệ sai lệch hình ảnh đơn lẻ chỉ <b>0.21%</b> trên 572 tệp PDF chưa từng thấy, ngang PDFium &amp; hayro, với <b>0 lỗi crash</b> trên 3,000 tệp hỏng. Đứng <b>#1</b> trên 1,200 trang sách (<code>21.2 s</code>, đã trừ thời gian khởi động) và <b>nhanh hơn 2.55&times;</b> MuPDF CLI ở 8 luồng.</p></td>
<td width="33%" valign="top"><h3>🔐 Bảo mật &amp; Xóa ẩn thực sự</h3><p>Áp dụng <code>#![forbid(unsafe_code)]</code> toàn workspace và chính sách không lõi C/C++, giới hạn <code>Limits</code>/<code>--timeout</code> nghiêm ngặt, xóa sạch <b>36/39</b> vị trí ẩn giấu (có <code>--scrub-attachments</code>) và phát hiện <b>16/16</b> cuộc tấn công giả mạo chữ ký.</p></td>
<td width="33%" valign="top"><h3>🖥️ Một bộ máy cho mọi nơi</h3><p><b>29+</b> định dạng đầu vào sang <b>35+</b> đầu ra (PDF, Office, EPS, e-book, OCR, 21 loại mã vạch), crate mô-đun <code>rupdf</code> &amp; crate gọn nhẹ <code>ruoffice</code>, CLI 43 lệnh con, trình xem GPU, WebViewer, MCP và 6 SDK gốc.</p></td>
</tr>
</table>

### ✨ Những gì RuPDF cung cấp

| Nhóm tính năng | Điểm nổi bật |
| :--- | :--- |
| 🖼️ **Dựng hình &amp; Trình xem** | Trình raster hóa phủ diện tích chính xác, quản lý màu ICC v2/v4, in đè CMYK &amp; màu pha (spot), dựng hình dải 600+ DPI (`rupdf raster`), trình xem desktop GPU gốc `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) và WebViewer trình duyệt sẵn chạy (`apps/webviewer/`). |
| 🔄 **Chuyển đổi đa định dạng** | **29+ định dạng đầu vào** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT cũ, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, truyện tranh nén, 15+ codec ảnh) sang **35+ đầu ra** kèm preset một cờ (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Chỉnh sửa, Ký số &amp; Xóa ẩn** | Chỉnh sửa bất biến `Edit`/`History`, AcroForm &amp; XFDF/FDF/`multifill` hàng loạt, đóng dấu &amp; đánh số Bates tháo gỡ được, ký PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) &amp; Ed25519, hóa đơn điện tử Factur-X/ZUGFeRD, và xóa ẩn luồng nội dung thực sự kèm `--scrub-attachments`. |
| 🔍 **Văn bản, Bảng biểu &amp; RAG** | Trích xuất theo thứ tự đọc và thứ tự luồng nội dung (`--order stream`), nhận diện bảng chấm điểm 5 chiến lược, tách đoạn RAG giữ ngữ cảnh tiêu đề (`rupdf chunks` cùng `tsv`, `hocr`, `alto`, `exact-html`), tìm kiếm trigram &amp; mờ có nhận biết OCR, trích xuất MathML/biểu đồ/cặp khóa-giá trị (`rupdf intel`). |
| 🏷️ **OCR &amp; 21 loại mã vạch** | OCR mạng nơ-ron thuần Rust chạy ngoại tuyến (`ocrs`/`rten` &amp; Safetensors) có chọn lọc tạo lớp `ocr.pdf` tìm kiếm được, cùng mã hóa/giải mã thuần Rust cho đủ 21 chuẩn mã vạch 1D/2D ISO/IEC &amp; SMPTE có tự động xoay nghiêng và khử nhiễu. |
| 🧩 **Crate mô-đun &amp; SDK** | 7 feature Cargo cộng thêm trên `rupdf` + crate Office gọn nhẹ `ruoffice`, CLI đa lệnh 43 lệnh con, máy chủ MCP sandbox 11 công cụ (`rupdf-mcp`), cùng C11, C++20, .NET 8, Python (`abi3-py39`), Java, Android AAR 4-ABI, Apple iOS/macOS XCFramework và `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Đánh giá hiệu năng độc lập

Tất cả bài đo đều chạy trên **các tệp PDF thực tế chưa từng xuất hiện** trong quá trình phát triển RuPDF (28/12/2026, AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI không nén). **Thời gian khởi động tiến trình đã được trừ đi** để so sánh công bằng thông lượng thư viện ở trạng thái ổn định. Xem [Benchmarks &amp; Verification](../benchmarks/index.md) để biết đầy đủ phương pháp, khoảng tin cậy, giới hạn và các bộ kiểm tra hồi quy CI.

| Hạng mục đo | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | Các bộ máy khác |
|---|---|---|---|---|
| **Độ chính xác hình ảnh** (572 tệp PDF GovDocs1 + SafeDocs chưa từng thấy, 1,031 trang, tỷ lệ sai lệch đơn lẻ, càng thấp càng tốt) | **`0.21%`** (2 trang, đồng thuận **98.9%** với MuPDF) | `0.42%` (4 trang) | `0.21%` (2 trang) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.55%` (15 trang) |
| **Sách dài** (12 cuốn &times; 100 trang = 1,200 trang, đã trừ khởi động) | **`21.2 s` (#1)** | `21.5 s` | `23.8 s` | hayro `33.7 s`, Poppler `44.3 s`, Xpdf `51.1 s` |
| **Tệp hỗn hợp** (40 tệp &le;8 trang, đã trừ khởi động) | `12.4 s` (`1.11x` MuPDF, `1.09x` PDFium) | `11.6 s` | **`10.2 s`** | hayro `13.5 s`, Xpdf `19.8 s`, Poppler `21.3 s`. Nhanh hơn 3&ndash;7&times; Ghostscript/pdf.js/PDFBox |
| **Đa luồng** (8 luồng, 300 trang, tính cả khởi động) | **`3.1 s`** (**nhanh hơn 2.55&times;** MuPDF CLI) | `7.9 s` | Đơn luồng | RuPDF 1 luồng `9.3 s` so với MuPDF 1 luồng `11.8 s` |
| **PDF bị hỏng** (3,000 tệp lỗi ngẫu nhiên) | **`0` crash / `0` treo** (mở `2,585`, từ chối an toàn `415`) | `0` crash (mở `1,748`) | `0` crash (mở `1,746`) | Poppler `1` crash, hayro `612` crash |
| **RAM đỉnh khi vẽ DoS độc hại** (16 tệp đối kháng) | **`532 MB`** | — | `5.1 GB` | RAM thông thường trên 40 tệp: RuPDF `32 MB` so với PDFBox `247 MB`, pdf.js `514 MB` |
| **Độ triệt để khi xóa ẩn** (39 vị trí ẩn dữ liệu) | Đã xóa sạch **`36 / 39`** | — | — | PyMuPDF mặc định `19 / 39`, dọn bổ sung `25 / 39` |
| **Phát hiện giả mạo chữ ký** (16 kiểu tấn công sửa đổi) | Phát hiện **`16 / 16`** | — | — | Ngang `pyHanko 0.38.2` (`16/16`) |

---

<a id="download"></a><a id="install"></a>

## 📥 Tải xuống &amp; Cài đặt

Quy trình dựng tự động GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) phát hành 74 tệp đã kiểm chứng (73 gói + `SHA256SUMS.txt`) cho **`v0.1.0-beta.1`** tại **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)**:

| Nền tảng / Mục tiêu | Định dạng gói (`v0.1.0-beta.1`) | Ghi chú |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` &amp; `.zip`, bản riêng `RuPDF-Viewer-*.msi`/`.zip`, SDK động `rupdf-c-sdk-*.zip` &amp; tĩnh `rupdf-c-static-*.zip` | `rupdf.exe` đa lệnh + shim `rupdf-raster.cmd` + `rupdf-mcp.exe`. Kèm mẫu Winget (`packaging/winget/`) &amp; Scoop (`packaging/scoop/`) |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, SDK C/C++ động &amp; tĩnh `.tar.gz` | Bản dựng gốc Apple Silicon, Intel và Universal2. Mẫu Homebrew formula &amp; cask nằm trong `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, `musl` tĩnh, `i686`, `armv7`) | CLI &amp; `rupdf-viewer` riêng `.tar.gz`, `.deb`, `.rpm`, SDK C/C++ động &amp; tĩnh `.tar.gz` | Bản musl tĩnh không cần thư viện runtime. Mẫu AppImage &amp; Flatpak nằm trong `packaging/linux/` |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | Gói SwiftPM (`Package.swift`, `RuPDF.xcframework` cho iOS, Simulator, macOS với `opt-level = "s"`), wrapper Swift và ứng dụng mẫu SwiftUI |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.1-android.aar` | Đóng gói đủ 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + `AndroidDrawDevice` zero-copy + mẫu Jetpack Compose |
| **Gói cho các ngôn ngữ** | Python wheel `cp39-abi3` + sdist, `.NET 8` đa RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` + `-sources.jar` sạch + gói JNI, `rupdf-wasm-*.tar.gz` | Biên dịch sẵn cho Linux/macOS/Windows. Kiểm tra toàn vẹn mọi tệp tải về bằng `SHA256SUMS.txt` |

### Rust (Cargo, Edition 2024, MSRV 1.93)

```toml
[dependencies]
# Toàn bộ bộ máy (feature mặc định: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = "0.1"

# Bản tối giản chỉ PDF (feature cộng thêm, bỏ qua các phần không cần):
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# Crate anh em gọn nhẹ chuyên Office (không kéo theo JS, OCR hay mã vạch):
# ruoffice = "0.1"
```

Xem [Hướng dẫn cài đặt](../getting-started/installation.md) để biết chi tiết cờ biên dịch chéo, build Android với `cargo-ndk` và các mẫu trình quản lý gói trong `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Khám phá tính năng

### 📄 Dựng hình, Chỉnh sửa và Tiêu chuẩn

- **Dựng hình tốc độ ngang C/C++ bằng Rust an toàn.** Thuật toán bước dòng quét DDA dấu phẩy tĩnh, bộ đệm đường viền phông chữ không khóa `OnceLock`, bộ đệm glyph L1 2,048 khe và dựng luồng trực tiếp nguyên trang (`PdfDocument::interpret_into`) giữ tốc độ dựng hình cao. Đường ống hỗ trợ 8-bit/16-bit RGB, xám, CMYK, giả lập in ICC, in đè, mặt nạ mềm và glyph màu OpenType SVG/COLR.
- **Chỉnh sửa PDF bất biến kèm lịch sử snapshot.** Tạo mới, ghép tệp, xen kẽ trang quét hai mặt, tách trang, cắt lề, chia poster, tuyến tính hóa (`clean -l`), cắt tập con phông chữ và làm phẳng (`bake`) thông qua các snapshot bất biến. Chỉnh sửa biểu mẫu AcroForm, điền hàng loạt từ CSV/JSON (`multifill`), trao đổi FDF/XFDF và đóng dấu, thủy ấn, đầu/chân trang, số Bates có thẻ để gỡ bỏ sạch sẽ.
- **Tiêu chuẩn lưu trữ, hóa đơn điện tử và ký số mật mã.** Kiểm tra và chuyển đổi theo hướng PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) và PDF/X (`1a`/`3`/`4`), đồng thời nhúng hóa đơn XML Factur-X, ZUGFeRD hoặc XRechnung cùng danh mục `/Collection`. Ký hoặc xác minh SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP và ISO/TS 32004 `/MAC`.

### 🔄 Chuyển đổi đa định dạng, Office và EPS

- **29+ định dạng đầu vào sang 35+ đầu ra.** Mở tài liệu cố định, tự co giãn, kho nén, ảnh và Office qua cùng một API `Document`. Xuất ra PDF, EPS, SVG, PNG, JPEG, JP2, TIFF nhiều trang, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX hoặc EPUB, hoặc chọn nhanh theo mục đích với `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Đọc và ghi EPS gốc.** `DocumentFormat::Eps` giải mã header ASCII `%!PS-Adobe-` EPSF và DOS EPS nhị phân bằng bộ đọc tập con đồ họa PostScript thuần Rust có giới hạn tài nguyên, trong khi `OutputFormat::Eps` xuất chuẩn `%!PS-Adobe-3.0 EPSF-3.0` kèm `%%BoundingBox` và `%%HiResBoundingBox` chính xác.
- **Crate `ruoffice` gọn nhẹ, HTML `Story` và mẫu Mustache.** Dùng `ruoffice` khi chỉ cần xử lý DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX hoặc Office cũ mà không cần JS, OCR hay mã vạch. Dàn trang PDF từ HTML5/CSS/Taffy với `Story` hoặc điền mẫu Mustache HTML và Word `.docx` với `rupdf template`.

### 🔍 Trích xuất văn bản, OCR và Mã vạch

- **Trích xuất văn bản có cấu trúc với tùy chọn thứ tự.** Trích xuất văn bản ngữ nghĩa, kiểu dáng và khung tứ giác ký tự chính xác với `ReadingOrder::Automatic`, `Layout`, `Tags` hoặc thứ tự luồng nội dung gốc (`--order <auto|stream|layout|visual|tags>`). Mặc định hàng dấu chấm mục lục và số trang được giữ nguyên trừ khi yêu cầu bỏ đầu/chân trang.
- **Bảng biểu, phân đoạn RAG và phân tích tài liệu.** Nhận diện bảng chấm điểm 5 chiến lược (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) cùng phân đoạn RAG theo ngữ cảnh tiêu đề (`rupdf chunks` và `tsv`, `hocr`, `alto`, `exact-html`). Bổ sung tìm kiếm trigram lưu trữ hoặc tìm mờ nhận biết OCR (`rupdf grep`) và trích xuất bố cục, biểu đồ thành bảng, cặp khóa-giá trị cùng MathML (`rupdf intel`).
- **OCR thuần Rust ngoại tuyến và 21 chuẩn mã vạch.** Chuyển trang quét hoặc vùng chỉ có ảnh thành `ocr.pdf` tìm kiếm được bằng trọng số `.rten` (`ocrs`/`rten`) hoặc Safetensors cục bộ mà không bao giờ tự tải qua mạng. Mã hóa hoặc giải mã toàn bộ 21 chuẩn mã vạch 1D/2D ISO/IEC &amp; SMPTE có tự động cân nghiêng và lọc nhiễu cho bản quét lệch hoặc nhiễu.

### 🖥️ Trình xem Desktop, WebViewer và MCP

- **Trình xem desktop GPU gốc (`rupdf-viewer`).** Trình xem đa tab đa nền tảng dùng `wgpu`, `winit` và `AccessKit` với bộ đệm tile LRU có giới hạn, chế độ tối giữ nguyên màu ảnh, chế độ nhuộm hai tông và ánh sáng ấm ban đêm. Công cụ còn hỗ trợ tìm kiếm hai chiều SyncTeX, tải tuần tự HTTPS theo dải byte, tùy chọn in tương tác (`PrintOptions`), chú thích, biểu mẫu AcroForm và phím tắt JSON tùy biến.
- **Browser WebViewer không phụ thuộc framework (`apps/webviewer/`).** Trình xem trình duyệt giao diện sáng/tối chạy trên `@rupdf/wasm` và `RenderPool` Web Worker, hỗ trợ kéo-thả, ảnh thu nhỏ, thu phóng, tô sáng tìm kiếm, sao chép văn bản, xuất PNG và ngăn siêu dữ liệu/mục lục.
- **Máy chủ MCP sandbox (`rupdf-mcp`) và CLI đa lệnh (`rupdf`).** Cung cấp 11 công cụ tài liệu qua JSON-RPC 2.0 stdio trong sandbox `AllowedRoot` chuẩn hóa nghiêm ngặt. Tự động hóa pipeline với tệp thực thi đa lệnh 43 lệnh con `rupdf`, gồm `rupdf raster` và kịch bản JS `rupdf run` trong sandbox.

<a id="security-and-safety"></a>

### 🔒 Bảo mật và An toàn

Tài liệu không đáng tin cậy được xem như đầu vào đối kháng ở mọi tầng của workspace.

- **An toàn bộ nhớ lúc biên dịch và chính sách không lõi C/C++.** Toàn bộ 20 crate trong workspace bắt buộc `#![forbid(unsafe_code)]` và `#![forbid(unsafe_op_in_unsafe_fn)]`, còn `cargo deny` chặn `cc`, `cmake` và `bindgen` trên lõi, CLI, MCP và WebAssembly.
- **Giới hạn tài nguyên cứng, timeout và cảnh báo nghiêm ngặt.** `Limits` và `CancelToken` giới hạn luồng giải mã, kích thước và tỷ lệ nén ảnh trước khi cấp phát, độ sâu mở rộng Form XObject lồng nhau, số ký tự mỗi trang, độ sâu đệ quy và ngân sách JS. CLI bổ sung cờ toàn cục `--timeout <secs>` và `--strict-warnings` để trang hỏng trống hoặc bộ giải mã chưa hỗ trợ (như AVIF) không lọt qua âm thầm.
- **Xóa ẩn thực sự và mặc định mã hóa an toàn.** `rupdf redact` viết lại luồng nội dung, xóa điểm ảnh raster và chuẩn hóa dấu nháy thẳng/cong cùng gạch ngang. Lệnh cảnh báo `uninspected_attachments`, hỗ trợ `--scrub-attachments` và trả về mã thoát `3` khi không có kết quả khớp hoặc còn tệp đính kèm chưa kiểm tra. Truyền `-U` hoặc `-O` cho `rupdf clean` mà không có `-E` sẽ tự động mặc định dùng `aes-256` (`aes-256-gcm` được ghi rõ là phần mở rộng thử nghiệm ISO/TS 32003 có độ tương thích hạn chế với trình xem bên thứ ba).
- **Fuzzing liên tục và kiểm thử chịu tải đối kháng.** Gồm 13 mục tiêu libFuzzer trong `fuzz/fuzz_targets/`, cổng fuzz-smoke 2,500 lượt trên CI, cổng kiểm thử bền 1,000 tài liệu và `0` lỗi crash trên 3,000 PDF hỏng ngẫu nhiên. Xem chi tiết tại [Mô hình Bảo mật &amp; An toàn](../reference/security-and-safety.md).

<details>
<summary><b>Danh sách chi tiết 20 crate trong workspace</b></summary>

<br>

20 crate thuần Rust áp dụng `#![forbid(unsafe_code)]` (Edition 2024, MSRV 1.93) tạo nên một workspace gọn gàng, dễ kiểm toán:

| Crate | Vai trò |
|---|---|
| `crates/rupdf` | Facade đa định dạng `Send + Sync` hợp nhất (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, bộ ghi, so sánh, xác thực, dàn lại) kèm 7 feature Cargo cộng thêm |
| `crates/ruoffice` | Facade Office thuần Rust gọn nhẹ (`OfficeDocument`, `OfficePage`, mẫu tài liệu, tùy chọn `pdf-export`) không kéo theo JS, OCR hay mã vạch |
| `crates/core` | Hình học (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), lưu trữ nén (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Bộ lọc luồng (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, bộ dự đoán), 15+ bộ giải mã ảnh, mật mã thuần Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Quản lý cấu hình màu ICC v2/v4, không gian màu Device/Calibrated/Lab/Indexed/Separation/DeviceN, giả lập in, in đè |
| `crates/font` | Phân tích OpenType/TrueType/CFF/Type 1, định hình HarfRust, Adobe CJK CMap, cắt tập con phông, glyph màu (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Runtime JavaScript sandbox có giới hạn bước, bộ nhớ và đệ quy (`boa_engine`) |
| `crates/display` | Giao thức `Device` độc lập định dạng, ghi/phát lại `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Bộ phân tích PDF 1.0–2.0 độc lập, sửa XRef, `Edit`/`History` bất biến, trình thông dịch, AcroForm, xóa ẩn, ký PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Dàn trang HTML5/CSS/Taffy `Story` &amp; `Book`, e-book (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office, định dạng cố định (XPS/SVG/EPS/DjVu/OFD/CBZ/ảnh), mẫu tài liệu, XFA |
| `crates/render` | Trình raster hóa phần mềm phủ diện tích chính xác, `Pixmap`, truyền dải, bộ đệm glyph/đường viền mật độ cao, chia tile |
| `crates/stext` | Trích xuất văn bản có cấu trúc (`TextPage`), tái dựng thứ tự đọc, bảng chấm điểm 5 chiến lược, tìm chính xác/regex/mờ, `SearchIndex` trigram, MathML |
| `crates/output` | 34 bộ ghi phi-PDF (raster, TIFF nhiều trang, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Bộ mã hóa &amp; giải mã thuần Rust cho đủ 21 chuẩn mã vạch 1D/2D kèm cân nghiêng Radon &amp; lọc nhiễu trung vị |
| `crates/ocr` | OCR chọn lọc thuần Rust (`ocrs`/`rten` + Safetensors), cân nghiêng/nhị phân hóa, đầu ra `ocr.*`, và phân tích bố cục/biểu đồ/KV |
| `crates/cli` | CLI đa lệnh 43 lệnh con `rupdf` (gồm `rupdf raster` và môi trường JS `rupdf run`) cùng bản nhị phân độc lập `rupdf-raster` |
| `crates/viewer` | Trình xem desktop GPU đa nền tảng (`wgpu` + `winit` + `AccessKit`) với tab, chế độ tối, SyncTeX, tải luồng HTTPS và hộp thoại in |
| `crates/mcp` | Máy chủ Model Context Protocol (MCP) JSON-RPC 2.0 qua stdio cung cấp 11 công cụ sandbox `AllowedRoot` |
| `crates/parity` | Bộ kiểm thử tương đương đối chiếu, trình chạy 1,017 PDF thực tế, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak và benchmark CI |
| `crates/xtask` | Xác minh workspace, tải kho mẫu ngoài và tác vụ tự động hóa |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI và SDK

### CLI (`rupdf` &amp; `rupdf raster`)

```bash
# Kiểm tra siêu dữ liệu và dựng trang 1-3 ở 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Chuyển đổi bằng preset một cờ (archive | print | web | rag | editable) hoặc sang/từ EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Trích xuất văn bản an toàn cho máy chủ theo thứ tự luồng với timeout và cảnh báo nghiêm ngặt
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Xóa ẩn PII vĩnh viễn + loại bỏ tệp đính kèm (thoát mã 3 nếu 0 kết quả khớp hoặc còn tệp chưa kiểm tra)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Raster hóa in dải 600 DPI qua lệnh đa năng `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` &amp; `ruoffice`)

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
<summary><b>Tra cứu nhanh 6 bộ binding ngôn ngữ &amp; WebViewer</b></summary>

<br>

| Hệ sinh thái | Đường dẫn &amp; Gói | Cài đặt / Biên dịch nhanh | Tài liệu |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`rupdf`, `abi3-py39` nhả GIL) | `pip install rupdf-*.whl` hoặc `cd bindings/python && maturin develop --release` | [Tài liệu Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, `RenderPool` Web Worker) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Tài liệu WASM &amp; TS](../reference/wasm-typescript.md) |
| **Browser WebViewer** | `apps/webviewer/` (trình xem khởi đầu không framework) | `cd apps/webviewer && npm install && npm start` | [Tài liệu WASM &amp; TS](../reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + mẫu SwiftUI) | Thêm thư mục giải nén `rupdf-*-apple-xcframework` làm gói phụ thuộc Swift Package | [Java, Android &amp; iOS](../reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` AAR 4-ABI) | Đặt `rupdf-*-android.aar` vào `app/libs/` hoặc `cd bindings/java && ./gradlew test` | [Java, Android &amp; iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Tài liệu C, C++ &amp; C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, header-only `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Tài liệu C, C++ &amp; C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Câu hỏi thường gặp

<details>
<summary><b>RuPDF có liên kết thư viện C hay C++ nào không?</b></summary>
<br>
Không có thư viện C hay C++ nào được biên dịch hoặc liên kết trong lõi bộ máy, CLI, máy chủ MCP hay bản dựng WebAssembly. CI kiểm tra điều này trên mọi lần đẩy mã bằng <code>cargo deny</code> (<code>deny.toml</code> cấm <code>cmake</code>, <code>bindgen</code> và <code>cc</code> trên desktop và <code>wasm32-unknown-unknown</code>, chỉ giữ một ngoại lệ hẹp cho cửa sổ Wayland trên Linux trong <code>rupdf-viewer</code>).
</details>

<details>
<summary><b>Tôi có thể cắt giảm phụ thuộc bằng feature Cargo hoặc <code>ruoffice</code> không?</b></summary>
<br>
Có. Crate <code>rupdf</code> ở tầng cao nhất cung cấp bảy cờ feature cộng thêm (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), tất cả đều bật sẵn mặc định và được kiểm chứng biên dịch <code>--no-default-features</code> trên CI. Hãy phụ thuộc trực tiếp vào crate gọn nhẹ <code>ruoffice</code> (có tùy chọn <code>pdf-export</code>) nếu bạn chỉ cần tài liệu Office và mẫu tài liệu mà không cần JS, OCR hay mã vạch. Crate này hỗ trợ DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX và DOC/XLS/PPT cũ.
</details>

<details>
<summary><b>RuPDF so với MuPDF, PDFium và Poppler như thế nào?</b></summary>
<br>
Trên 572 tệp PDF GovDocs1 và SafeDocs chưa từng thấy (1,031 trang), RuPDF đạt tỷ lệ sai lệch hình ảnh đơn lẻ <code>0.21%</code> và độ đồng thuận <code>98.9%</code> cùng MuPDF. Kết quả này ngang PDFium và hayro, đồng thời vượt MuPDF 1.28.7 (<code>0.42%</code>) và Poppler (<code>1.55%</code>). Sau khi trừ thời gian khởi động tiến trình, RuPDF xếp hạng #1 trên 12 cuốn sách &times; 100 trang (<code>21.2 s</code> so với MuPDF <code>21.5 s</code> và PDFium <code>23.8 s</code>). Trên 40 tệp hỗn hợp, bộ máy hoàn tất trong <code>12.4 s</code>, nằm trong khoảng ~10% so với MuPDF và PDFium. Ở 8 luồng, RuPDF nhanh hơn 2.55&times; MuPDF CLI (<code>3.1 s</code> so với <code>7.9 s</code>) và đạt <code>0</code> crash trên 3,000 PDF hỏng. Xem đầy đủ dữ liệu và lưu ý tại <a href="../benchmarks/index.md">Benchmarks &amp; Verification</a>.
</details>

<details>
<summary><b>Bộ kiểm tra PDF/A của RuPDF có đủ để chứng nhận lưu trữ có giá trị pháp lý không?</b></summary>
<br>
Hiện tại chưa đủ nếu dùng đơn lẻ. Bộ kiểm tra của RuPDF xác minh cú pháp cấu trúc cùng các quy tắc ISO 19005/14289 quan trọng, bao gồm lược đồ và thuộc tính XMP, <code>pdfaid</code>, <code>Interpolate</code>, chú thích <code>/F</code> và <code>/AP</code>, <code>/CIDSet</code>, hàm truyền, độ trong suốt và mã hóa lại LZW sang Flate. Khi hợp lệ, bộ kiểm tra báo cáo <i>"không phát hiện vấn đề nào qua các kiểm tra tích hợp của RuPDF"</i>. Với yêu cầu chứng nhận lưu trữ có giá trị pháp lý, hãy chạy thêm <a href="https://verapdf.org/"><code>veraPDF</code></a> bên ngoài song song với RuPDF.
</details>

<details>
<summary><b>RuPDF bảo vệ máy chủ trước PDF độc hại và xóa ẩn chưa triệt để như thế nào?</b></summary>
<br>
Toàn bộ 20 crate workspace cấm mã <code>unsafe</code> và áp dụng ngân sách <code>Limits</code> cùng <code>CancelToken</code> hợp tác. Các giới hạn này kiểm soát điểm ảnh và tỷ lệ nén ảnh trước khi cấp phát, Form XObject lồng nhau và ký tự mỗi trang, đi kèm cờ CLI <code>--timeout &lt;secs&gt;</code> và <code>--strict-warnings</code>. Trên 16 tệp DoS độc hại, RuPDF chỉ chạm đỉnh <code>532 MB</code> bộ nhớ vẽ so với <code>5.1 GB</code> của PDFium. Ở quy trình bảo mật dữ liệu riêng tư, <code>rupdf redact</code> dọn sạch <code>36/39</code> vị trí ẩn, hỗ trợ <code>--scrub-attachments</code> và chuẩn hóa dấu nháy cùng gạch ngang. Lệnh cũng trả về mã thoát <code>3</code> nếu không khớp mục nào hoặc còn tệp đính kèm chưa kiểm tra.
</details>

<details>
<summary><b>Những nền tảng và bộ binding nào có tệp nhị phân biên dịch sẵn?</b></summary>
<br>
Mỗi bản phát hành GitHub Release đều cung cấp gói nén và bộ cài CLI, MCP và Viewer cho Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) và Linux (<code>x86_64</code>, <code>aarch64</code>, <code>musl</code> tĩnh, <code>i686</code>, <code>armv7</code>). Các bản phát hành còn đi kèm SDK C/C++ động và tĩnh, Python wheel <code>cp39-abi3</code>, Android AAR 4-ABI và gói Swift Apple iOS/macOS <code>RuPDF.xcframework</code>. Gói NuGet .NET 8 đa RID, Java JAR kèm thư viện JNI đa nền tảng và gói <code>@rupdf/wasm</code> cho web/bundler/Node hoàn thiện toàn bộ danh mục.
</details>

<details>
<summary><b>RuPDF sử dụng giấy phép nào?</b></summary>
<br>
RuPDF được cấp phép theo <b>GNU Affero General Public License v3.0 or later (<code>AGPL-3.0-or-later</code>)</b>, tương thích với bộ phông URW Base 35 đi kèm (có điều khoản ngoại lệ nhúng PostScript/PDF tiêu chuẩn). Toàn bộ thư viện Rust bên thứ ba đều được kiểm tra theo danh sách cho phép SPDX trong <code>deny.toml</code> và liệt kê đầy đủ tại <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Tự biên dịch

Yêu cầu Rust `1.93+` (kênh `stable` cố định trong [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024). Không cần bất kỳ trình biên dịch C hay C++ nào để dựng thư viện Rust, CLI, máy chủ MCP hay WebAssembly. Trên Linux desktop khi biên dịch `rupdf-viewer`, hãy cài các tệp header cửa sổ hệ thống (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Cài đặt CLI đa lệnh, trình xem desktop GPU hoặc máy chủ MCP sandbox
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Kiểm tra toàn bộ workspace: định dạng, clippy (-D warnings), kiểm thử, chính sách giấy phép và tài liệu
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Cấu trúc dự án</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cấu hình & bí danh Cargo
├── .github/
│   └── workflows/              # CI, kho 1,017 PDF thực tế, fuzzing và pipeline phát hành 27 job
├── apps/
│   └── webviewer/              # Trình xem WebViewer tương tác không framework (@rupdf/wasm + RenderPool)
├── assets/                     # Biểu tượng thương hiệu Folded-Forge R SVG & bảng nhận diện
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + wrapper C++20 RAII header-only (`rupdf.hpp`)
│   ├── csharp/                 # Binding .NET 8 C# sẵn sàng Native AOT (`RuPDF.csproj`)
│   ├── ios/                    # Gói SwiftPM (`Package.swift`), wrapper Swift và mẫu SwiftUI
│   ├── java/                   # Binding JNI JVM 17+, Android AAR 4-ABI và mẫu Jetpack Compose
│   ├── python/                 # Wheel PyO3 thuần Rust `abi3-py39` (`rupdf`)
│   └── wasm/                   # SDK WebAssembly + TypeScript (`@rupdf/wasm`) & Web Worker `RenderPool`
├── crates/                     # 20 crate workspace thuần Rust áp dụng `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 codec mã vạch 1D/2D thuần Rust + cân nghiêng/lọc nhiễu
│   ├── cli/                    # CLI đa lệnh 43 lệnh con `rupdf` + `rupdf-raster`
│   ├── codec/                  # Bộ lọc luồng, 15+ codec ảnh, mật mã thuần Rust
│   ├── color/                  # Quản lý màu ICC v2/v4, tách màu CMYK/spot, in đè
│   ├── core/                   # Hình học, giới hạn, hủy tác vụ, nén, nhận diện 29+ định dạng
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` độc lập định dạng
│   ├── font/                   # OpenType/CFF/Type 1, định hình HarfRust, Adobe CMap, cắt tập con
│   ├── js/                     # Động cơ JavaScript sandbox có giới hạn (`boa_engine`)
│   ├── mcp/                    # Máy chủ Model Context Protocol JSON-RPC 2.0 sandbox (11 công cụ)
│   ├── ocr/                    # OCR thuần Rust `ocrs`/`rten` & Safetensors + phân tích bố cục/biểu đồ/KV
│   ├── output/                 # 34 bộ ghi phi-PDF (raster, TIFF, in ấn, EPS, SVG, Office, RAG)
│   ├── parity/                 # Đối chiếu tương đương, kho PDF thực tế, cổng veraPDF & tuyến tính hóa
│   ├── pdf/                    # Bộ máy PDF 1.0-2.0 độc lập, chỉnh sửa, xóa ẩn, ký số, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, e-book, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Trình raster hóa phủ chính xác, `Pixmap`, dải & tile
│   ├── ruoffice/               # Facade Office thuần Rust gọn nhẹ (`OfficeDocument`, mẫu, xuất PDF)
│   ├── rupdf/                  # Facade hợp nhất `Send + Sync` với 7 feature Cargo mô-đun
│   ├── stext/                  # Văn bản có cấu trúc, thứ tự đọc, bảng 5 chiến lược, tìm trigram/mờ
│   ├── viewer/                 # Trình xem desktop đa nền tảng `wgpu` + `winit` + `AccessKit`
│   └── xtask/                  # Xác minh workspace và tự động hóa kho mẫu ngoài
├── docs/
│   ├── images/                 # Banner trang chủ SVG Folded-Forge tự thích ứng sáng/tối
│   └── ...                     # Cổng tài liệu 25 trang Read the Docs / Material for MkDocs & README đa ngôn ngữ
├── fuzz/                       # 13 mục tiêu libFuzzer độc lập
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Bảng kê kho mẫu đối chiếu ngoài cố định SHA-256 & tệp mẫu
├── tools/                      # Công cụ hỗ trợ đối chiếu oracle
├── .readthedocs.yaml           # Cấu hình Read the Docs v2
├── Cargo.toml                  # Tệp khai báo workspace 20 crate & quy tắc forbid(unsafe_code)
├── CONTRIBUTING.md             # Quy tắc triển khai độc lập & danh sách kiểm tra PR
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── THIRD_PARTY_NOTICES.md      # Thông báo đầy đủ về thư viện phụ thuộc, phông chữ, CMap và danh sách glyph
├── deny.toml                   # Chính sách không dựng C/C++ & danh sách giấy phép SPDX cho phép
├── mkdocs.yml                  # Cấu hình Material for MkDocs (https://rupdf.readthedocs.io/)
└── rust-toolchain.toml         # Chuỗi công cụ Rust stable cố định + thành phần rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Ghi công &amp; Giấy phép

RuPDF là một triển khai độc lập. Người đóng góp nghiên cứu đặc tả mở và các bộ máy sẵn có mà không sao chép mã nguồn. Toàn bộ quy tắc đóng góp nằm tại [`CONTRIBUTING.md`](../../CONTRIBUTING.md), và thông tin ghi công crate bên thứ ba, phông chữ, CMap cùng danh sách glyph nằm tại [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Cổng tài liệu người dùng &amp; API đầy đủ được lưu trữ tại **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)** (mã nguồn tại [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** và **[fontique](https://github.com/linebender/parley)** cho định hình OpenType, giải mã đường viền và tìm kiếm phông hệ thống thuần Rust.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** và **[comrak](https://github.com/kivikakk/comrak)** cho bố cục HTML5, CSS Flexbox/Grid và CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** cho OCR mạng nơ-ron ngoại tuyến thuần Rust, và **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** cho hiển thị GPU gốc cùng khả năng hỗ trợ trình đọc màn hình hệ điều hành.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` kèm Ngoại lệ Phông chữ) và **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

Được cấp phép theo **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. Xem toàn văn tại [`LICENSE`](../../LICENSE).
