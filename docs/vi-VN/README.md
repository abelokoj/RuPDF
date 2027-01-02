<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Ngôn ngữ:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Nhanh. An toàn. Thuần Rust.

**RuPDF đọc, dựng hình, sửa, ký số và xóa ẩn tệp PDF.** Công cụ cũng chuyển Office, sách điện tử, đồ họa vector và ảnh sang hơn 35 định dạng. Mọi tính năng chạy ngoại tuyến bằng Rust thuần không cần C/C++, gồm CLI, trình xem desktop, WebViewer, MCP và sáu bộ binding.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Tài liệu"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">Tải xuống</a> · <a href="#quickstart">Bắt đầu nhanh</a> · <a href="#features">Tính năng</a> · <a href="#independent-benchmarks">Hiệu năng</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">Bảo mật</a> · <a href="#build-it-yourself">Biên dịch</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="Tải v0.1.0-beta.6"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Đọc tài liệu"></a>

</div>

---

> **Trạng thái Beta (`v0.1.0-beta.6`):** Sẵn sàng thử nghiệm, dựng PDF, trích xuất văn bản, xóa ẩn có kiểm chứng và chuyển đổi tài liệu. Ghi PDF/A và PDF/UA vẫn đang trong giai đoạn beta, nên hãy kiểm tra tệp quan trọng bằng [`veraPDF`](https://verapdf.org/) (cùng trình đọc màn hình hoặc PAC cho PDF/UA). Xem [Giới hạn đã biết](../reference/known-limits.md), [Khắc phục sự cố](../guides/troubleshooting.md) và [`CHANGELOG.md`](../../CHANGELOG.md). Tài liệu tại **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (bản gương tại [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)). Các hướng dẫn tài liệu chi tiết được liên kết đều bằng tiếng Anh.

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Xem trước trình xem desktop GPU RuPDF hiển thị tài liệu PDF khoa học có biểu đồ phân tán vector" width="900"></a>
</p>
<p align="center"><em><strong>Trình xem desktop GPU RuPDF (<code>rupdf-viewer</code>).</strong> Dựng đa thẻ, tìm kiếm tức thì, quản lý màu ICC, chú thích, biểu mẫu AcroForm và xóa ẩn (<a href="../guides/viewer.md">Hướng dẫn trình xem</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Tôi nên tải tệp nào?

Tải gói **`v0.1.0-beta.6`** đã kiểm chứng và `SHA256SUMS.txt` tại **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)** (crates.io, PyPI, npm, NuGet và Maven Central chưa mở trong giai đoạn beta):

| Mục tiêu của bạn | Chọn tệp này (`v0.1.0-beta.6`) | Bước tiếp theo |
|---|---|---|
| **Trình xem Windows** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | Chạy bộ cài (cũng có `x86` và `arm64`) |
| **Dòng lệnh Windows** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | Cài đặt rồi mở terminal chạy `rupdf --version` |
| **Trình xem macOS** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | Mở `.dmg` và kéo `RuPDF Viewer` vào Applications |
| **Dòng lệnh macOS** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | Giải nén và thêm `rupdf` vào `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | Chạy `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` (có cả `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | Chạy `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` (có cả `aarch64`) |
| **Linux cũ / Alpine / container** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | Giải nén và chạy ngay (không cần thư viện động) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b6-cp39-abi3-*.whl` đúng hệ điều hành | Chạy `pip install --find-links . pyrupdf --pre` (**không** cài `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | Chạy `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | Thêm vào classpath (tự giải nén và lưu đệm JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | Đặt vào `app/libs/` (đóng gói đủ 4 ABI) |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | Giải nén và thêm làm gói Swift Package cục bộ |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | Giải nén rồi chạy `npm install` với tarball đi kèm |

Nâng cấp gói `.deb` từ `v0.1.0-beta.2` cần chạy một lần `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb`. Siêu dữ liệu gói dùng `0.1.0~beta.6` để bản chính thức `0.1.0` nâng cấp trơn tru. Xem [Hướng dẫn cài đặt](../getting-started/installation.md) cho SDK C/C++, feature Cargo và mẫu trình quản lý gói.

<a id="quickstart"></a>

## ⚡ Bắt đầu nhanh với 3 lệnh

```bash
# Dựng trang thành PNG ở 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Trích xuất văn bản theo thứ tự đọc (thêm --keep-hyphens để giữ dấu nối cuối dòng)
rupdf draw -F txt -o report.txt report.pdf

# Xóa ẩn PII và toàn bộ tệp đính kèm vĩnh viễn (tự quét lại đầu ra trước khi thoát 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Những gì RuPDF cung cấp

| Nhóm | Điểm nổi bật |
|---|---|
| 🖼️ **Dựng hình & Trình xem** | Trình raster thuần Rust, quản lý màu ICC v2/v4, in đè CMYK, truyền dải 600+ DPI (`rupdf raster`), trình xem GPU (`rupdf-viewer`) và WebViewer không framework (`apps/webviewer/`). |
| 🔄 **29+ Đầu vào sang 35+ Đầu ra** | Mở PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT cũ, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, chưa hỗ trợ `JB2`), OFD, truyện tranh và 15+ codec ảnh. Xuất PDF, EPS, SVG, ảnh, in ấn, Markdown, Office hoặc EPUB với `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Sửa, Biểu mẫu & Ký số** | Sửa bất biến theo snapshot, `merge`/`split`/`resize` giữ thẻ, AcroForm, `multifill`, XFDF/FDF, dấu và số Bates, kiểm tra và ghi beta PDF/A (`1b`–`4f`) & PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD và ký SHA-256 PAdES / Ed25519. |
| 🔍 **Văn bản, Bảng, OCR & RAG** | Trích xuất thứ tự đọc theo trang (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), bảng 5 chiến lược, phân đoạn RAG (`rupdf chunks`), tìm trigram và tìm mờ, OCR ngoại tuyến (`ocrs`/`rten`) và 21 mã vạch. |
| 🔐 **Xóa ẩn thật & An toàn** | Xóa luồng nội dung, điểm ảnh, đích liên kết, biểu mẫu luồng, tên OCG, nhãn trang, siêu dữ liệu JPEG và toàn bộ tệp đính kèm, rồi bắt buộc kiểm tra chuỗi, tên PDF không chuẩn và luồng sau khi lưu. Áp dụng `#![forbid(unsafe_code)]`, `--timeout` và `--strict-warnings`. |
| 🧩 **Crate mô-đun, MCP & SDK** | Crate `rupdf` (7 feature Cargo), crate Office `ruoffice`, CLI 44 lệnh con (`rupdf`, gồm `pdfua` & `raster`), máy chủ MCP 11 công cụ (`rupdf-mcp`), cùng C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift và `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Hiệu năng độc lập (`v0.1.0-beta.5`, 01/01/2027)

Một đợt kiểm toán độc lập đã đo các bản nhị phân **`v0.1.0-beta.5`** phát hành ngày 01/01/2027 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, đơn luồng khi vẽ trừ khi ghi chú khác). Xem [Hiệu năng và xác minh](../benchmarks/index.md) để đọc bảng đầy đủ cùng các bản sửa `v0.1.0-beta.6`, và [Giới hạn đã biết](../reference/known-limits.md) để biết lưu ý.

| Hạng mục | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | Ghi chú và cập nhật `v0.1.0-beta.6` |
|---|---|---|---|---|
| **Tệp hỗn hợp** (40 mới / 40 cũ, 1 lần chạy/tệp) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | Hạng 1 ở cả 8 cột tốc độ. Chỉ tính xử lý `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **Tài liệu dài** (10 mới / 12 cũ, 1 lần chạy/tệp) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | Chỉ tính xử lý `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **Đa luồng** (300 trang, 8 luồng, CLI) | **`2.6 s`** | `9.8 s` | Đơn luồng | 1 luồng `8.3 s` so với MuPDF `14.5 s`. RAM trên 40 tệp mới giảm còn **`27 MB`** trung bình / **`49 MB`** đỉnh |
| **Tốc độ văn bản** (40 mới / 40 cũ) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | Mặc định đa luồng. Đơn luồng `-T 1` `1.31 s` so với MuPDF `1.42 s` |
| **Độ chính xác hình ảnh** (241 mới / 2,136 cũ) | **`0 / 430`** / `0` hồi quy | `4 / 442` | `0 / 435` | `0` sai lệch trên GovDocs1 mới (Poppler `17 / 453`) và `0` hồi quy trên 2,136 trang cũ |
| **Độ chính xác văn bản** (254 web / 15 bài báo, từ và thứ tự) | `97.66%` / `94.13%` và `95.46%` / `96.55%` | `97.11%` / `97.93%` và `94.13%` / `98.17%` | `97.85%` / **`98.22%`** và `94.28%` / `98.06%` | `--keep-hyphens` nâng từ web lên **`97.98%`** (thứ tự `94.16%`). Thứ tự web tăng từ `93.57%` lên `94.13%` |
| **PDF bị hỏng** (5,800 tệp hỏng mới) | **`0` sập / `0` treo** (`5,025` mở được) | `0` sập (`4` &gt;15 s) | `0` sập (`4` &gt;15 s) | Mở được `87%` (hayro `1,115` sập, Poppler `7` &gt;15 s). `45%` tệp chỉ RuPDF mở được hiện trang trắng kèm cảnh báo |
| **Che mờ và chữ ký** (63 vị trí / 18 chữ ký) | **`0` rò rỉ** (`54` sạch, `9` từ chối), `17/18` chữ ký | — | — | Không rò rỉ ở 63 vị trí. `clean -S` CFF khớp từng điểm ảnh trên MuPDF và Poppler. `1` chữ ký có byte nối thêm được chấp nhận kèm ghi chú phạm vi (giống `pyHanko`) |
| **Màu in ấn** (500 mẫu CMYK, CIE76) | TB **`1.6`** (`beta.4` `4.0`) | TB **`0.2`** | TB `0.7` | Sai lệch giảm từ `4.0` xuống **`1.6`** (Poppler `5.0`). CI `beta.6` giữ mức `1.418` (`1.210` ở `K=100%`) |
| **PDF/A và PDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 và **`76/84`** UA-2 (`0` FP), `1,168/1,333` PDF/A | — | — | Trang nhỏ `36/37` và `55/62`, tài liệu thực `13/158` (`57/158` với `-O`). `beta.6` sửa `W-01`–`W-14` (chờ kiểm toán lại) |
---

<a id="cli-and-sdks"></a>

## 💻 Ví dụ mã nhanh

### Rust (`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93)

Trong giai đoạn beta các crate chưa lên crates.io, nên hãy dùng thẻ phát hành Git cố định:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
# Bản tối giản chỉ PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
# Crate gọn nhẹ chỉ Office (không cần JS, OCR hay mã vạch):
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

Gói chính thức là **`pyrupdf`** (không phải `rupdf` của dự án khác trên PyPI). Cài wheel đã tải bằng `pip install --find-links . pyrupdf --pre`:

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

### Toàn bộ Binding & Hướng dẫn Chuyển đổi

| Hệ sinh thái | Bắt đầu nhanh | Tài liệu |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Tài liệu Python](../reference/python.md) · [Từ PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS & WebViewer** | `cd apps/webviewer && npm install && npm start` | [Tài liệu WASM & TS](../reference/wasm-typescript.md) |
| **C11 & C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Tài liệu C, C++ & C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Tài liệu C, C++ & C#](../reference/c-cpp-csharp.md) |
| **Java, Android & iOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java, Android & iOS](../reference/java-android.md) |
| **Chuyển từ công cụ khác** | Bảng đối chiếu CLI và API song song | [Từ MuPDF](../migration/from-mupdf.md) · [Từ PDFium, Poppler & qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Bảo mật & An toàn

- **Bộ máy 100% Rust an toàn.** Cả 20 crate bắt buộc `#![forbid(unsafe_code)]`, còn `cargo deny` cấm `cc`, `cmake` và `bindgen` trên lõi, CLI, MCP và WebAssembly.
- **Tài nguyên có trần và cảnh báo nghiêm ngặt.** Giới hạn `Limits`, trần Form XObject phẳng và lồng nhau (`1,000,000`) cùng chốt đệ quy lũy thừa `4,096`, `--timeout <secs>`, `--max-form-expansions` cùng `--strict-warnings` bảo vệ máy chủ.
- **Xóa ẩn được kiểm chứng và báo cáo riêng tư.** `rupdf redact` xóa luồng nội dung, điểm ảnh, đích liên kết, biểu mẫu luồng và tên OCG. Lệnh cũng xóa nhãn trang, siêu dữ liệu JPEG và toàn bộ tệp đính kèm với `--scrub-attachments`. Trước khi thoát `0`, lệnh mở lại để kiểm tra chuỗi, tên PDF không chuẩn và luồng. Báo lỗi bảo mật qua [`SECURITY.md`](../../SECURITY.md) và xem [Mô hình Bảo mật](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Biên dịch từ mã nguồn

Cần Rust `1.93+` (kênh `stable` trong [`rust-toolchain.toml`](../../rust-toolchain.toml), Edition 2024), không cần trình biên dịch C/C++ cho thư viện lõi, CLI, MCP hay WebAssembly. Khi dựng `rupdf-viewer` trên Linux desktop, hãy cài header cửa sổ (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # CLI đa lệnh rupdf + rupdf-raster
cargo install --path crates/viewer  # Trình xem desktop GPU
cargo install --path crates/mcp     # Máy chủ MCP sandbox
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Tài liệu, Ghi công & Giấy phép

- **Tài liệu:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (gương Read the Docs tại **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, mã nguồn ở [`docs/index.md`](../index.md)).
- **Quản trị dự án:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) và [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Thư viện nguồn mở chính:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts & skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs & rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) và [AccessKit](https://github.com/AccessKit/accesskit). Phông tích hợp gồm URW Base 35 Fonts (`AGPL-3.0-or-later` kèm ngoại lệ phông) và Adobe CMap Resources & Glyph List (3-Clause BSD).

Cấp phép theo **GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)**. Xem toàn văn tại [`LICENSE`](../../LICENSE).
