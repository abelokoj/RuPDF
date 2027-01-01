<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>語言：</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 極速。安全。純 Rust。

**RuPDF 用於讀取、轉譯、編輯、簽署與遮蔽脫敏 PDF 檔案。** 它也能將 Office 套件、電子書、向量圖形與影像轉換為 35+ 種輸出格式。全部功能於單一純 Rust 引擎內離線執行，零 C/C++ 相依性，涵蓋 CLI、桌面閱讀器、瀏覽器 WebViewer、MCP 伺服器及六大語言繫結。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.5-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.5"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="線上文件"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">下載安裝</a> · <a href="#quickstart">快速上手</a> · <a href="#features">核心功能</a> · <a href="#independent-benchmarks">基準測試</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">安全性</a> · <a href="#build-it-yourself">自行建置</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.5-168349?style=for-the-badge&logo=github&logoColor=white" alt="下載 v0.1.0-beta.5"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="閱讀文件"></a>

</div>

---

> **Beta 狀態（`v0.1.0-beta.5`）：** 適合評估試用、PDF 轉譯、文字擷取、驗證式脫敏與文件轉檔。PDF/A 與 PDF/UA 寫入仍處於 Beta 開發階段，重要歸檔或無障礙檔案請以外部 [`veraPDF`](https://verapdf.org/)（以及螢幕報讀軟體或 PAC）複核。請參閱[已知限制](../reference/known-limits.md)、[疑難排解](../guides/troubleshooting.md)與 [`CHANGELOG.md`](../../CHANGELOG.md)。線上文件託管於 **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)**（鏡像位於 [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)）。

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="RuPDF 原生 GPU 桌面閱讀器預覽，呈現含向量散佈圖的學術 PDF 頁面" width="900"></a>
</p>
<p align="center"><em><strong>RuPDF 原生 GPU 桌面閱讀器（<code>rupdf-viewer</code>）。</strong> 多分頁轉譯、即時搜尋、ICC 色彩管理、註解、AcroForm 表單與脫敏（<a href="../guides/viewer.md">閱讀器指南</a>）。</em></p>

<a id="download"></a><a id="install"></a>

## 📥 應該下載哪個檔案？

請從 **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5)** 取得已驗證的 **`v0.1.0-beta.5`** 執行檔與 `SHA256SUMS.txt`（Beta 期間 crates.io、PyPI、npm、NuGet 與 Maven Central 尚未正式上架）：

| 使用需求 | 選擇此檔案（`v0.1.0-beta.5`） | 後續步驟 |
|---|---|---|
| **Windows 桌面閱讀器** | `RuPDF-Viewer-v0.1.0-beta.5-windows-x64.msi` | 執行安裝程式（另提供 `x86` 與 `arm64`） |
| **Windows 命令列** | `rupdf-v0.1.0-beta.5-windows-x64.msi` | 執行安裝程式後於終端機執行 `rupdf --version` |
| **macOS 桌面閱讀器** | `RuPDF-Viewer-v0.1.0-beta.5-macos-universal.dmg` | 開啟 `.dmg` 並將 `RuPDF Viewer` 拖曳至應用程式 |
| **macOS 命令列** | `rupdf-v0.1.0-beta.5-macos-universal.tar.gz` | 解壓縮並將 `rupdf` 加入 `PATH` |
| **Linux（Debian / Ubuntu）** | `rupdf_0.1.0.beta.5_amd64.deb` | 執行 `sudo apt install ./rupdf_0.1.0.beta.5_amd64.deb`（亦提供 `arm64`） |
| **Linux（Fedora / RHEL 9+）** | `rupdf-0.1.0.beta.5-1.x86_64.rpm` | 執行 `sudo dnf install ./rupdf-0.1.0.beta.5-1.x86_64.rpm`（亦提供 `aarch64`） |
| **舊版 Linux / Alpine / 容器** | `rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` | 解壓縮即可直接執行（零動態函式庫相依） |
| **Python 3.9+（`pyrupdf`）** | 符合系統的 `pyrupdf-0.1.0b5-cp39-abi3-*.whl` | 在該目錄執行 `pip install --find-links . pyrupdf --pre`（請**勿**安裝 `rupdf`） |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.5.nupkg` | 執行 `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.5.jar` | 加入 classpath（自動解壓並快取內建 JNI 函式庫） |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.5-android.aar` | 放入 `app/libs/`（內建全部 4 個 ABI） |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.5-apple-xcframework.zip` | 解壓縮並加入為本地 Swift Package 相依套件 |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.5.tar.gz` | 解壓縮並對內附 tarball 執行 `npm install` |

從 `v0.1.0-beta.2` 升級 Debian `.deb` 需執行一次 `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb`。套件中繼資料使用 `0.1.0~beta.5`，確保正式版 `0.1.0` 可順利升級。C/C++ SDK、Cargo 功能旗標與套件管理器範本詳見完整[安裝指南](../getting-started/installation.md)。

<a id="quickstart"></a>

## ⚡ 三道指令快速上手

```bash
# 以 150 DPI 將頁面轉譯為 PNG
rupdf draw -r 150 -o page-%d.png report.pdf

# 依閱讀順序擷取純文字（加上 --keep-hyphens 保留行尾連字號）
rupdf draw -F txt -o report.txt report.pdf

# 永久脫敏 PII 並移除全部內嵌附件（結束碼 0 前自動重開掃描驗證）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF 核心功能

| 領域 | 特色 |
|---|---|
| 🖼️ **轉譯與檢視** | 純 Rust 軟體光柵化器、ICC v2/v4 色彩管理、CMYK 疊印、600+ DPI 分帶串流輸出（`rupdf raster`）、原生 GPU 桌面閱讀器（`rupdf-viewer`）與零框架瀏覽器 WebViewer（`apps/webviewer/`）。 |
| 🔄 **29+ 輸入轉 35+ 輸出** | 支援 PDF 1.0–2.0、EPS、DOCX/XLSX/PPTX、ODT/ODS/ODP、舊版 DOC/XLS/PPT、HWPX、EPUB、MOBI/AZW3、FB2、CHM、RTF、EML、HTML、Markdown、XPS、SVG、DjVu（`IW44`/`TXTz`/`DIRM`，不支援 `JB2`）、OFD、漫畫與 15+ 影像編解碼。透過 `--preset <archive\|print\|web\|rag\|editable>` 匯出 PDF、EPS、SVG、影像、列印串流、Markdown、Office 或 EPUB。 |
| ✍️ **編輯、表單與簽章** | 不可變快照編輯、保留標籤的 `merge`/`split`/`resize`、AcroForm 表單、`multifill`、XFDF/FDF、印記與 Bates 編號、PDF/A（`1b`–`4f`）與 PDF/UA（`1`/`2`）驗證及 Beta 寫入（`rupdf pdfua`）、PDF/X、Factur-X/ZUGFeRD 與 SHA-256 PAdES / Ed25519 簽章。 |
| 🔍 **文字、表格、OCR 與 RAG** | 逐頁閱讀順序擷取（`--order <auto\|stream\|layout\|visual\|tags>`、`--keep-hyphens`）、5 策略表格偵測、標題感知 RAG 切分（`rupdf chunks`）、三元組與模糊搜尋、離線純 Rust OCR（`ocrs`/`rten`）及 21 種條碼制式。 |
| 🔐 **真正脫敏與安全防護** | 清除內容串流、點陣像素、連結目標、串流表單、OCG 圖層名、頁碼標籤、JPEG 中繼資料與全部附件，並強制進行涵蓋字串、非標準 PDF 名稱與串流的存檔後驗證。全工作區 `#![forbid(unsafe_code)]`、`--timeout` 與 `--strict-warnings`。 |
| 🧩 **模組化 Crate、MCP 與 SDK** | 統一 `rupdf` Crate（7 個可疊加 Cargo 功能）、輕量 `ruoffice` Office Crate、44 子命令 CLI（`rupdf`，含 `pdfua` 與 `raster`）、11 工具沙箱化 MCP 伺服器（`rupdf-mcp`），以及 C11、C++20、.NET 8、Python（`pyrupdf`）、Java/Android、iOS/Swift 與 `@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 獨立基準測試（`v0.1.0-beta.4`，2026 年 12 月 31 日）

獨立稽核於 2026 年 12 月 31 日量測了已發布的 **`v0.1.0-beta.4`** 執行檔（AMD Ryzen 7 6800H，Ubuntu 26.04/WSL，150 DPI，繪圖均為單執行緒）。完整表格、轉檔與 `v0.1.0-beta.5` 修正請見[基準測試與驗證](../benchmarks/index.md)，限制說明請見[已知限制](../reference/known-limits.md)。

| 基準項目 | RuPDF `beta.4` | MuPDF `1.28.7` | PDFium `162.0` | 說明與 `v0.1.0-beta.5` 更新 |
|---|---|---|---|---|
| **混合文件**（40 新 / 40 已知，每檔啟動） | **`8.6 s`** / **`10.7 s`** | `11.6 s` / `12.0 s` | `13.4 s` / `14.0 s` | 全部 8 欄速度總時間第一。純工作總時間 `8.4 s` / `10.5 s`（hayro `13.3 s` / `13.8 s`） |
| **長篇文件**（10 新 / 12 已知，每檔啟動） | **`22.0 s`** / **`25.0 s`** | `25.5 s` / `31.7 s` | `46.2 s` / `33.0 s` | 純工作總時間 `21.9 s` / `24.9 s`（hayro `33.1 s` / `40.4 s`）。掃描件較 `beta.3` 快約 2 倍 |
| **多執行緒**（300 頁，8 執行緒，CLI） | **`2.7 s`** | `12.8 s` | 單執行緒 | 單執行緒 `8.3 s` 對比 MuPDF `13.5 s`。40 新檔峰值記憶體由 `156 MB` 降至 **`92 MB`**（典型 `28 MB`） |
| **文字速度**（40 新 / 40 已知檔） | **`0.89 s`** / **`0.90 s`** | `1.61 s` / `1.95 s` | `3.39 s` / `3.74 s` | 預設多執行緒。單執行緒 `-T 1` 為 `1.50 s` 對比 MuPDF `1.51 s`（`beta.3` 為 `2.16 s`） |
| **視覺準確度**（233 未見 / 1,283 既有檔） | **`0 / 404`** / `1 / 1,902` | `1 / 407` / `25 / 1,955` | `0 / 416` / `3 / 1,939` | 未見 GovDocs1 零異常。既有集唯一差異為準確繪粗 `Arial Black` |
| **文字準確度**（254 網頁 / 15 論文，詞數與順序） | `97.67%` / `93.57%` 與 `95.47%` / `96.51%` | `97.11%` / `97.93%` 與 `94.13%` / `98.17%` | `97.85%` / **`98.22%`** 與 `94.28%` / `98.06%` | 論文順序由 `93.75%` 升至 `96.51%`。`beta.5` 新增 `--keep-hyphens`（`V-19`）與標籤感知排序（`U-10`） |
| **毀損 PDF**（3,800 份新毀損檔案） | **`0` 崩潰 / `0` 卡死**（開啟 `3,339`） | `0` 崩潰（`2` 份 &gt;15 s） | `0` 崩潰（`1` 份 &gt;15 s） | 開啟率 `88%`（hayro `708` 次崩潰，Poppler `1` 次崩潰）。僅 RuPDF 開啟的檔案中 `42%` 呈空白並附警告 |
| **脫敏與簽章**（63 處隱藏位 / 18 份簽章） | **`0` 外洩**（`54` 清除，`9` 拒絕），**`18/18`** 簽章 | — | — | 涵蓋 45 舊 + 18 新測試零外洩。`beta.5` CI 於 `mutool` 與 `pdftoppm` 驗證 `clean -S` CFF 像素差異 `0.0000%`（`V-17`） |
| **印刷色彩**（500 塊 CMYK 色塊，CIE76） | 平均 `4.0`（`beta.3` `2.8`） | 平均 **`0.2`** | 平均 `0.7` | `beta.4` 高黑墨回退（`V-18`）。`beta.5` CI 相對 `mutool` 與 `pdfium` 實測平均 **`1.418`**（`K=100%` 為 `1.210`） |
| **PDF/A & PDF/UA**（完整 `veraPDF` 語料） | **`1,162/1,333`** PDF/A（`87%`），`140/240` PDF/UA | — | — | `beta.5` CI 達 **`89.27%`**（`1,348 TP / 37 FP`，PDF/UA 零誤報）、UA-1 **`37/37`** 與 UA-2 **`37/37`** 寫入通過，且 `DjVuLibre` MAE 為 **`0.00`** |

---

<a id="cli-and-sdks"></a>

## 💻 快速程式碼範例

### Rust（`rupdf` 與 `ruoffice`，Edition 2024，MSRV 1.93）

Beta 週期內 Crate 尚未上架 crates.io，請暫以固定 Git 發布標籤宣告相依性：

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
# 精簡純 PDF 建置：
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5", default-features = false, features = ["pdf"] }
# 輕量純 Office Crate（不含 JS、OCR 與條碼相依性）：
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
```

```rust
use rupdf::{Document, RenderConfig, TextOptions};

let doc = Document::open("report.pdf")?;
let page = doc.page(0)?;
let pix = page.render(&RenderConfig::for_dpi(150.0))?;
let text = page.text(&TextOptions::semantic())?;
println!("{}x{} px, {} lines", pix.width(), pix.height(), text.lines().len());
```

### Python（`pyrupdf`）

官方套件名為 **`pyrupdf`**（而非 PyPI 上無關專案的 `rupdf`）。在 wheel 所在目錄執行 `pip install --find-links . pyrupdf --pre` 安裝：

```python
import pyrupdf

with pyrupdf.open("report.pdf") as doc:
    page = doc[0]
    page.render(dpi=150.0).save("page-1.png")
    print(page.get_text("markdown"))
```

### TypeScript / WebAssembly（`@rupdf/wasm`）

```ts
import { ColorSpace, Document, Matrix, initRuPdf } from "@rupdf/wasm";

await initRuPdf();
using doc = Document.openDocument(pdfBytes, "report.pdf");
using page = doc.loadPage(0);
using pix = page.toPixmap(Matrix.scale(150 / 72), ColorSpace.DeviceRGB, true);
const pngBytes = pix.asPNG();
```

### 全部語言繫結與遷移指南

| 生態系 | 快速開始 | 文件 |
|---|---|---|
| **Python 3.9+**（`pyrupdf`） | `pip install --find-links . pyrupdf --pre` | [Python 參考](../reference/python.md) · [從 PyMuPDF 遷移](../migration/from-pymupdf.md) |
| **WASM / TS 與 WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM 與 TS 參考](../reference/wasm-typescript.md) |
| **C11 與 C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C、C++ 與 C# 參考](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C、C++ 與 C# 參考](../reference/c-cpp-csharp.md) |
| **Java、Android 與 iOS** | `rupdf-java-0.1.0-beta.5.jar`、`rupdf-v0.1.0-beta.5-android.aar`、`RuPDF.xcframework` | [Java、Android 與 iOS](../reference/java-android.md) |
| **從其他工具遷移** | 並排 CLI 與 API 對照表 | [從 MuPDF 遷移](../migration/from-mupdf.md) · [從 PDFium / Poppler / qpdf 遷移](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 安全性與可靠性

- **100% 安全 Rust 引擎。** 全部 20 個工作區 Crate 強制 `#![forbid(unsafe_code)]`，並由 `cargo deny` 於核心引擎、CLI、MCP 與 WebAssembly 目標禁用 `cc`、`cmake` 與 `bindgen`。
- **有界資源與嚴格警告。** 硬性 `Limits`、平面與巢狀（`1,000,000`）Form XObject 上限及 `4,096` 指數遞迴防護、`--timeout <secs>`、`--max-form-expansions` 與 `--strict-warnings` 共同防護敵意輸入。
- **驗證式脫敏與私密回報。** `rupdf redact` 清除內容串流、像素、連結目標、串流表單值、OCG 名稱、頁碼標籤、JPEG 中繼資料與 `--scrub-attachments` 下的全部附件。結束碼 `0` 前會重開並核驗字串、非標準 PDF 名稱與串流。安全漏洞請私密回報至 [`SECURITY.md`](../../SECURITY.md)，並參閱[安全與可靠性模型](../reference/security-and-safety.md)。

---

<a id="build-it-yourself"></a>

## ⚙️ 從原始碼建置

需要 Rust `1.93+`（[`rust-toolchain.toml`](../../rust-toolchain.toml) 鎖定 `stable` 通道，Edition 2024），核心函式庫、CLI、MCP 與 WebAssembly 皆無須 C/C++ 編譯器。於 Linux 桌面編譯 `rupdf-viewer` 時請安裝系統視窗標頭檔（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）。

```bash
cargo install --path crates/cli     # 多合一 rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU 桌面閱讀器
cargo install --path crates/mcp     # 沙箱化 MCP 伺服器
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 文件、致謝與授權條款

- **線上文件：** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**（Read the Docs 鏡像位於 **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**，原始檔在 [`docs/index.md`](../index.md)）。
- **專案治理：** [`CHANGELOG.md`](../../CHANGELOG.md)、[`CONTRIBUTING.md`](../../CONTRIBUTING.md)、[`SECURITY.md`](../../SECURITY.md) 與 [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)。
- **核心開源相依套件：** [HarfRust](https://github.com/harfbuzz/harfrust)、[read-fonts & skrifa](https://github.com/googlefonts/fontations)、[fontique](https://github.com/linebender/parley)、[html5ever](https://github.com/servo/html5ever)、[Taffy](https://github.com/DioxusLabs/taffy)、[comrak](https://github.com/kivikakk/comrak)、[ocrs & rten](https://github.com/robertknight/ocrs)、[wgpu](https://github.com/gfx-rs/wgpu)、[winit](https://github.com/rust-windowing/winit)、[AccessKit](https://github.com/AccessKit/accesskit)、URW Base 35 Fonts（`AGPL-3.0-or-later` 附字型例外）與 Adobe CMap Resources & Glyph List（3-Clause BSD）。

採用 **GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** 授權。全文請見 [`LICENSE`](../../LICENSE)。
