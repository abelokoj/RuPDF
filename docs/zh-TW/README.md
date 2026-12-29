<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>語言：</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 極速。安全。純 Rust。

一款獨立實作、100% 記憶體安全（`#![forbid(unsafe_code)]`）的多格式文件引擎，以純 Rust 從零打造，零 C/C++ 引擎相依性。它涵蓋 PDF、Office、電子書、EPS、SVG、OCR、條碼、內容遮蔽脫敏、數位簽章與 RAG，並提供模組化的 `rupdf` 與 `ruoffice` Crate。工作區內含 43 個子命令的 CLI、原生 GPU 桌面閱讀器、瀏覽器 WebViewer、沙箱化 MCP 伺服器以及六大原生語言繫結。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="線上文件"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">緣起</a> · <a href="#overview">概覽</a> · <a href="#independent-benchmarks">基準測試</a> · <a href="#download">下載安裝</a> · <a href="#the-tour">功能導覽</a> · <a href="#security-and-safety">安全性</a> · <a href="#cli-and-sdks">CLI 與 SDK</a> · <a href="#faq">常見問題</a> · <a href="#build-it-yourself">自行建置</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="下載 v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="閱讀文件"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 緣起

不受信任的 PDF、Office 套件文件、字型與內嵌影像是現代軟體中風險最高的解析攻擊面之一。然而，多數文件處理管線至今仍仰賴拼湊數十年歷史的 C/C++ 轉譯函式庫與獨立的 Office 轉檔和 OCR 執行時期。它們常採用脆弱的表面遮蓋式「去識別化」，並受限於與多核心伺服器及 WebAssembly 格格不入的執行緒上下文鎖定。

**RuPDF** 選擇從零開始的純淨架構。每一個解析器、影像編解碼器、ICC 色彩管線、OpenType 字形塑形引擎、軟體光柵化器、Office/電子書重排引擎、條碼編解碼器、OCR 執行時期與密碼學簽章模組，全都位於同一個強制 `#![forbid(unsafe_code)]` 的純 Rust 工作區內。引擎零 C/C++ 相依性，並提供 `Send + Sync` 的不可變文件快照。單一引擎同時驅動 43 個子命令的多合一 CLI、原生 GPU 桌面閱讀器、瀏覽器 WebViewer、沙箱化 MCP 伺服器、模組化 Rust Crate（`rupdf` 與 `ruoffice`）及六大原生語言繫結。

> **Beta 狀態（`v0.1.0-beta.2`）：** RuPDF 的轉譯器、毀損檔案復原、內容遮蔽脫敏引擎與簽章驗證器，已於 2026 年 12 月 28–29 日與 MuPDF、PDFium、Poppler、Xpdf、hayro、Ghostscript、pdf.js、PDFBox、PyMuPDF、qpdf 及 pyHanko 完成獨立稽核比較。公開 API 與 PDF/A 合規檢查仍在持續精進中，crates.io、PyPI（`pyrupdf`）、npm 與 NuGet 套件尚未正式發布。若需具法律效力的 PDF/A 歸檔認證，請同時搭配外部 [`veraPDF`](https://verapdf.org/) 進行驗證。

---

<a id="overview"></a>

## 🚀 概覽

RuPDF 將固定版面文件、流式電子書、現代與舊版 Office 套件、向量圖形與點陣影像統一於單一執行緒安全的純 Rust 管線之下。所有功能皆可完全離線執行，不需要 C/C++ 建置工具鏈，亦不會進行任何靜默網路呼叫。

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++ 等級的安全速度</h3><p>在 572 份 PDF 上的獨立視覺異常率僅 <b>0.21%</b>，與 PDFium 和 hayro 並列，且 5,000 份毀損檔案 <b>0 崩潰</b>。1,200 頁長書轉譯與 MuPDF 和 PDFium 打平（<code>27.7 s</code>，僅計純工作時間），8 執行緒下比 MuPDF CLI <b>快 ~2.5&times;</b>。</p></td>
<td width="33%" valign="top"><h3>🔐 安全防護與真正內容脫敏</h3><p>全工作區強制 <code>#![forbid(unsafe_code)]</code> 與零 C/C++ 引擎政策，提供直譯期 <code>Limits</code>/<code>--timeout</code> 資源上限，預設模式清除 <b>36/39</b> 處隱藏位置（<code>beta.2</code> 新增 <code>/AF</code> 清除與存檔後掃描），並攔截 <b>16/16</b> 項簽章竄改攻擊。</p></td>
<td width="33%" valign="top"><h3>🖥️ 一套引擎，橫跨所有平台</h3><p>支援 <b>29+</b> 種輸入格式轉 <b>35+</b> 種輸出格式（PDF、Office、EPS、電子書、OCR、21 種條碼），提供模組化 <code>rupdf</code> 與輕量 <code>ruoffice</code> Crate、43 個子命令 CLI、GPU 桌面閱讀器、瀏覽器 WebViewer、MCP 伺服器與 6 套原生 SDK。</p></td>
</tr>
</table>

### ✨ RuPDF 核心功能

| 領域 | 特色 |
| :--- | :--- |
| 🖼️ **轉譯與檢視** | 精確面積覆蓋軟體光柵化器、ICC v2/v4 色彩管理、CMYK 與特別色疊印、600+ DPI 分帶串流輸出（`rupdf raster`）、原生 `wgpu` + `winit` + `AccessKit` GPU 桌面閱讀器（`rupdf-viewer`）及開箱即用的瀏覽器 WebViewer（`apps/webviewer/`）。 |
| 🔄 **全格式通用轉換** | 支援 **29+ 種輸入格式**（PDF 1.0–2.0、EPS、DOCX/XLSX/PPTX、ODT/ODS/ODP、舊版 DOC/XLS/PPT、HWPX、EPUB、MOBI/AZW3、FB2、CHM、RTF、EML、HTML/XHTML、Markdown、XPS、SVG、DjVu、OFD、漫畫封存檔與 15+ 種影像編解碼）輸出為 **35+ 種格式**，並內建一鍵預設組（`--preset archive\|print\|web\|rag\|editable`）。 |
| ✍️ **編輯、簽章與脫敏** | 不可變快照 `Edit`/`History`、AcroForm 表單與 XFDF/FDF/`multifill` 批次填入、可移除印記與 Bates 編號、PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）與 Ed25519 簽章、Factur-X/ZUGFeRD 電子發票，以及支援 `--scrub-attachments` 的真正內容串流遮蔽脫敏。 |
| 🔍 **文字、表格與 RAG** | 支援閱讀順序與內容串流順序（`--order stream`）文字擷取、5 策略評分表格偵測、保留標題階層的 RAG 區塊切分（`rupdf chunks`，含 `tsv`、`hocr`、`alto`、`exact-html`）、三元組索引與 OCR 容錯模糊搜尋，以及 MathML/圖表/鍵值對擷取（`rupdf intel`）。 |
| 🏷️ **OCR 與 21 種條碼** | 純 Rust 離線神經（`ocrs`/`rten` 與 Safetensors）選擇性 OCR 產生可搜尋 `ocr.pdf` 圖層。純 Rust 編解碼全部 21 種 ISO/IEC 與 SMPTE 一維/二維條碼，並對傾斜與雜訊掃描提供自動校正與去噪回退。 |
| 🧩 **模組化 Crate 與 SDK** | `rupdf` 提供 7 個可疊加 Cargo 功能旗標 + 輕量 `ruoffice` Office Crate、43 個子命令多合一 CLI、11 工具沙箱化 MCP 伺服器（`rupdf-mcp`），以及 C11、C++20、.NET 8、Python（`pyrupdf` `abi3-py39`）、Java、Android 4-ABI AAR、Apple iOS/macOS XCFramework 與 `@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 獨立基準測試

獨立稽核於 2026 年 12 月 29 日量測了 `v0.1.0-beta.1` 發布執行檔（AMD Ryzen 7 6800H，Ubuntu 26.04/WSL，150 DPI 未壓縮輸出，3 次執行中位數，長篇書籍為 2 次執行）。下表同時呈現**純工作時間**（移除啟動耗時）與**每檔獨立啟動**兩組數據。這批檔案在 12 月 28 日首次測試時並未接觸過，其後的稽核發現指引了 `v0.1.0-beta.2` 的修正，因此後續版本將於保留的全新語料庫上進行評估。信賴區間、限制說明與 CI 閘門請參閱[基準測試與驗證](../benchmarks/index.md)。

| 基準項目 | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | 其他引擎 |
|---|---|---|---|---|
| **視覺準確度**（572 份 GovDocs1 + SafeDocs PDF，共 1,031 頁，獨立異常率，越低越好） | **`0.21%`**（2/952 頁，與 MuPDF 一致率 **98.9%**） | `0.41%`（4/965 頁） | `0.21%`（2/967 頁） | Xpdf `0.00%`、hayro `0.21%`、Poppler `1.54%`（15/973 頁） |
| **長篇書籍**（12 本 &times; 100 頁 = 1,200 頁，純工作時間） | `27.7 s`（平手） | `27.8 s` | `28.1 s` | hayro `39.8 s`、Poppler `50.3 s`、Xpdf `57.9 s` |
| **混合文件（純工作）**（40 份 &le;8 頁文件，移除啟動耗時） | `11.7 s`（MuPDF 的 `1.13x`，PDFium 的 `1.04x`） | `11.0 s` | **`10.7 s`** | hayro `13.3 s`、Xpdf `17.7 s`、Poppler `19.8 s` |
| **混合文件（每檔啟動）**（40 份 &le;8 頁文件，計入啟動耗時） | `12.0 s`（MuPDF 的 `1.13x`，PDFium 的 `0.82x`） | **`11.2 s`** | `13.4 s` | hayro `13.4 s`、Xpdf `19.2 s`、Poppler `21.7 s` |
| **啟動耗時**（空白頁 / 未嵌字型掃描） | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**、Poppler `21 ms` / `48 ms`、Xpdf `37 ms` / `38 ms` |
| **多執行緒轉譯**（8 執行緒，300 頁，3 次中位數，僅比較 CLI） | **`3.7 s`**（比 MuPDF CLI **快 ~2.5&times;**） | `9.0 s` | 單執行緒 | 單執行緒 `9.6 s` 對比 MuPDF CLI `13.0 s`（MuPDF 函式庫呼叫端可自行平行處理頁面） |
| **毀損 PDF**（5,000 份隨機毀損檔案） | **`0` 崩潰 / `0` 逾時卡死**（開啟 `4,330` 份，安全拒絕 `670` 份） | `0` 崩潰（開啟 `2,919` 份） | `0` 崩潰（開啟 `2,892` 份，`1` 份 &gt;15 s） | Poppler `1` 次崩潰（`2` 份 &gt;15 s），hayro `986` 次崩潰。260 份僅 RuPDF 開啟的檔案中 37% 繪製為空白並附帶警告 |
| **惡意 DoS 尖峰繪製記憶體**（16 份對抗樣本） | **`532 MB`** | — | `5.1 GB` | 40 份一般文件典型記憶體：RuPDF `31 MB` 對比 MuPDF/PDFium `24 MB`、Xpdf `20 MB` |
| **內容脫敏徹底度**（39 處藏匿位置，預設模式） | 已清除 **`36 / 39`** *（未加 `--scrub-attachments`）* | — | — | PyMuPDF 預設 `19 / 39`，額外清理 `25 / 39`。`beta.2` 修正 `/AF` 清除並新增存檔後驗證 |
| **簽章竄改偵測**（16 項偽造/竄改攻擊） | 全部攔截 **`16 / 16`** | — | — | 與 `pyHanko 0.38.2` 相同（`21/21` 合法 + 竄改） |

---

<a id="download"></a><a id="install"></a>

## 📥 下載與安裝

GitHub Actions 自動化建置（[`release.yml`](../../.github/workflows/release.yml)）於 **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** 發布 **`v0.1.0-beta.2`** 的已驗證產物與 `SHA256SUMS.txt`，並經由純淨 Debian 12、Node 22、JVM 17 與 Python 使用端冒煙測試把關：

| 平台 / 目標 | 套件格式（`v0.1.0-beta.2`） | 備註 |
|---|---|---|
| **Windows**（`x64`、`x86`、`arm64`） | CLI `.msi` 與 `.zip`、獨立 `RuPDF-Viewer-*.msi`/`.zip`、動態 `rupdf-c-sdk-*.zip` 與靜態 `rupdf-c-static-*.zip` | 多合一 `rupdf.exe` + `rupdf-raster.cmd` 轉接腳本 + `rupdf-mcp.exe`，內嵌 `VERSIONINFO` 與發布日期。附帶 Winget 與 Scoop 範本 |
| **macOS**（`arm64`、`x86_64`、`Universal2`） | CLI `.tar.gz`、`RuPDF-Viewer-*.dmg`、動態與靜態 C/C++ SDK `.tar.gz` | 原生 Apple Silicon、Intel 與 Universal2 建置。`packaging/homebrew/` 提供 Homebrew formula 與 cask 範本 |
| **Linux**（`x86_64`、`aarch64`、靜態 `musl`、`i686`、`armv7`） | CLI 與獨立 `rupdf-viewer` `.tar.gz`、`.deb`、`.rpm`、動態與靜態 C/C++ SDK `.tar.gz` | 桌面建置以 `glibc 2.35+`（Debian 12/13、Ubuntu 22.04+、RHEL 9/10）為目標，同時提供零相依靜態 `musl` 執行檔。附帶 AppImage 與 Flatpak 範本 |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM 套件（`Package.swift`、支援 iOS/Simulator/macOS 的 `RuPDF.xcframework`，`opt-level = "s"`）、Swift 封裝與 SwiftUI 範例 |
| **Android SDK**（API 24+） | `rupdf-v0.1.0-beta.2-android.aar` | 內含全部 4 個 ABI（`arm64-v8a`、`armeabi-v7a`、`x86_64`、`x86`，`opt-level = "s"`）+ 零拷貝 `AndroidDrawDevice` + Jetpack Compose 範例 |
| **語言套件** | Python `pyrupdf` `cp39-abi3` wheel 與純淨 sdist、`.NET 8` 多 RID `RuPDF.0.1.0.nupkg`、Java `rupdf-java-0.1.0.jar`（自動解壓內建原生程式庫）+ `-sources.jar`、`rupdf-wasm-*.tar.gz` | 跨 Linux/macOS/Windows 預先建置。所有下載均可透過 `SHA256SUMS.txt` 驗證雜湊 |

### Rust（Cargo，Edition 2024，MSRV 1.93）

Beta 週期內 Crate 尚未發布至 crates.io，目前請暫時相依於鎖定的 Git 發布標籤：

```toml
[dependencies]
# 完整引擎（預設啟用：pdf, ebooks, office, ocr, barcode, js, sevenz）
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# 精簡純 PDF 建置（可疊加功能旗標，僅啟用所需模組）：
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# 輕量純 Office 兄弟 Crate（不含 JS、OCR 與條碼相依性）：
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

跨平台編譯旗標、Android `cargo-ndk` 建置及 `packaging/` 套件管理器範本詳見完整[安裝指南](../getting-started/installation.md)。

---

<a id="the-tour"></a>

## 🧭 功能導覽

### 📄 轉譯、編輯與標準規格

- **以安全 Rust 達成 C/C++ 等級的轉譯效能。** 定點數 DDA 掃描線步進、無鎖 `OnceLock` 字型輪廓快取、2,048 格 L1 字形快取與整頁直接串流轉譯（`PdfDocument::interpret_into`）確保高速轉譯。管線支援 8 位元/16 位元 RGB、灰階、CMYK、ICC 軟校樣、疊印、軟遮罩與 OpenType SVG/COLR 彩色字形。
- **具快照歷史的不可變 PDF 編輯。** 透過不可變快照支援建立、合併、雙面掃描交錯合併、分割、裁切、海報拼貼、線性化最佳化（`clean -l`）、字型子集化與平面化（`bake`）。支援 AcroForm 表單編輯、CSV/JSON 批次填寫（`multifill`）、FDF/XFDF 交換，以及可移除的結構化印記、浮水印、頁首頁尾與 Bates 編號。
- **歸檔標準、電子發票與密碼學簽章。** 驗證並轉換至 PDF/A（`1b`–`4f`）、PDF/UA（`1`/`2`）與 PDF/X（`1a`/`3`/`4`），並嵌入 Factur-X、ZUGFeRD 或 XRechnung XML 發票與 `/Collection` 檔案集。支援簽署或驗證 SHA-256 PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）、Ed25519、RFC 3161 TSA、OCSP/CRL LTV、DocMDP 與 ISO/TS 32004 `/MAC` 簽章。

### 🔄 通用格式轉換、Office 與 EPS

- **29+ 種輸入格式轉 35+ 種輸出格式。** 透過統一的 `Document` API 開啟固定版面、流式排版、封存檔、影像與 Office 文件。可匯出 PDF、EPS、SVG、PNG、JPEG、JP2、多頁 TIFF、PSD、PWG/URF/PCL/PCLm/PostScript、Markdown、HTML/XHTML、CSV、DOCX/ODT、XLSX/ODS、PPTX 或 EPUB，亦可使用 `rupdf convert --preset <archive|print|web|rag|editable>` 一鍵套用工作流程預設組。
- **有界純 Rust EPS 讀取與寫入。** `DocumentFormat::Eps` 以具上限的 PostScript 圖形子集解析 ASCII `%!PS-Adobe-` EPSF 與二進位 DOS EPS 標頭（支援 `copy` 與受步數和深度上限保護的控制流程，並清楚列出任何未支援算子）。`OutputFormat::Eps` 輸出合規的 `%!PS-Adobe-3.0 EPSF-3.0`，並附精確的 `%%BoundingBox` 與 `%%HiResBoundingBox`。
- **輕量 `ruoffice` Crate、HTML `Story` 與 Mustache 範本。** 若僅需處理 DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX 或舊版 Office，可直接相依 `ruoffice` 而免除 JS、OCR 與條碼相依性。透過 `Story` 將 HTML5/CSS/Taffy 分頁輸出為 PDF，或透過 `rupdf template` 渲染 Mustache HTML 與 Word `.docx` 範本。

### 🔍 文字擷取、OCR 與條碼

- **可選排序模式的結構化文字擷取。** 擷取語意文字、樣式與精準字元邊界四邊形，支援 `ReadingOrder::Automatic`、`Layout`、`Tags` 或原始內容串流順序（`--order <auto|stream|layout|visual|tags>`）。`0.1.0-beta.2` 新增空白與點字形保留、字距追蹤、基線行銜接及逐頁純文字排序。
- **表格、RAG 區塊切分與文件智慧。** 支援 5 策略評分表格偵測（`Auto`、`Lattice`、`Stream`、`Grid`、`Hybrid`）與保留標題路徑的 RAG 切分（`rupdf chunks` 及 `tsv`、`hocr`、`alto`、`exact-html`）。同時整合持久化三元組索引與 OCR 容錯模糊搜尋（`rupdf grep`），以及版面、圖表轉表格、鍵值對與 MathML 擷取（`rupdf intel`）。
- **離線純 Rust OCR 與 21 種條碼制式。** 使用本機 `.rten`（`ocrs`/`rten`）或 Safetensors 神經權重（絕不自動下載），將掃描頁或純影像區域轉為可搜尋 `ocr.pdf`。純 Rust 編解碼全部 21 種 ISO/IEC 與 SMPTE 一維/二維條碼，並於傾斜或雜訊掃描時自動啟用去傾斜與去雜點回退。

### 🖥️ 桌面閱讀器、WebViewer 與 MCP

- **原生 GPU 桌面閱讀器（`rupdf-viewer`）。** 跨平台 `wgpu`、`winit` 與 `AccessKit` 多分頁閱讀器，具備有界 LRU 圖磚快取、保留照片色彩的深色模式、雙色調著色與夜間暖光。另支援 SyncTeX 正反向搜尋、漸進式 HTTPS 範圍載入、互動式列印選項（`PrintOptions`）、註解、AcroForm 表單與自訂 JSON 快速鍵配置。
- **零框架瀏覽器 WebViewer（`apps/webviewer/`）。** 基於 `@rupdf/wasm` 與 Web Worker `RenderPool` 的深/淺色瀏覽器檢視器，支援拖放開啟、縮圖、縮放、搜尋醒目提示、文字複製、PNG 匯出以及中繼資料/大綱側邊抽屜。
- **沙箱化 MCP 伺服器（`rupdf-mcp`）與多合一 CLI（`rupdf`）。** 透過 JSON-RPC 2.0 stdio 在嚴格規範化的 `AllowedRoot` 沙箱中提供 11 項文件工具。亦可以 43 個子命令的多合一 `rupdf` CLI（含 `rupdf raster` 與沙箱化 `rupdf run` JS 腳本）串接自動化流程。

<a id="security-and-safety"></a>

### 🔒 安全性與防禦設計

工作區的每一層都將未受信任的文件視為潛在敵意輸入。

- **編譯期記憶體安全與零 C/C++ 引擎政策。** 全部 20 個工作區 Crate 皆強制 `#![forbid(unsafe_code)]` 與 `#![forbid(unsafe_op_in_unsafe_fn)]`，並以 `cargo deny` 於核心引擎、CLI、MCP 與 WebAssembly 目標全面禁用 `cc`、`cmake` 與 `bindgen`。
- **硬性資源上限、逾時中斷與嚴格警告。** `Limits` 與 `CancelToken` 限制解碼串流、預配置影像尺寸與壓縮比、直譯期 Form XObject 展開、顯示事件、單頁字元數、遞迴深度及 JS 執行配額。CLI 加入全域 `--timeout <secs>` 看門狗取消與 `--strict-warnings`，避免空白毀損頁、空 `.xlsx` 輸出、過期簽章憑證或不支援的解碼器（如 AVIF）靜默通過。
- **真正內容脫敏與安全加密預設值。** `rupdf redact` 重寫內容串流、抹除點陣像素並正規化彎/直引號與破折號。工具會警告 `uninspected_attachments`（包含文件級與頁面級 `/AF` 檔案），並在啟用 `--scrub-attachments` 時清除附件連結與底層 `/EF` 串流。存檔後強制重新開啟掃描，若任何脫敏詞條殘留即刪除輸出檔並以結束碼 `3` 離開。`rupdf clean` 傳入 `-U` 或 `-O` 而未指定 `-E` 時自動預設採用 `aes-256`（`aes-256-gcm` 已明確標註為實驗性 ISO/TS 32003 擴充，第三方檢視器相容性有限）。
- **持續模糊測試、浸泡測試與漏洞回報。** `fuzz/fuzz_targets/` 下維護 13 個 libFuzzer 目標、CI 內建 2,500 輪 fuzz-smoke 與 1,000 份文件浸泡測試，並在 5,000 份隨機毀損 PDF 上達成 `0` 崩潰。詳見完整[安全與可靠性模型](../reference/security-and-safety.md)，或透過 [`SECURITY.md`](../../SECURITY.md) 私密回報安全漏洞。

<details>
<summary><b>20 個工作區 Crate 一覽</b></summary>

<br>

20 個 `#![forbid(unsafe_code)]` 純 Rust Crate（Edition 2024，MSRV 1.93）構成清晰、可稽核的統一工作區：

| Crate | 職責 |
|---|---|
| `crates/rupdf` | 統一 `Send + Sync` 多格式門面（`Document`、`Page`、`RenderConfig`、`ConversionPreset`、寫入器、比較、驗證、重排），提供 7 個可疊加 Cargo 功能 |
| `crates/ruoffice` | 輕量純 Rust Office 門面（`OfficeDocument`、`OfficePage`、範本、可選 `pdf-export`），不含 JS、OCR 或條碼相依性 |
| `crates/core` | 幾何型別（`Point`、`Rect`、`IntRect`、`Quad`、`Matrix`）、`Path`、`Limits`、`CancelToken`、`Diagnostics`、`DocumentFormat`（29+）、封存（`ZIP`/`TAR`/`RAR`/`7z`/`CFB`） |
| `crates/codec` | 串流過濾器（Flate/Zopfli、Brotli、LZW、ASCII85/Hex、RunLength、CCITT G3/G4、JBIG2、預測器）、15+ 種影像解碼器、純 Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 色彩設定檔管理、Device/Calibrated/Lab/Indexed/Separation/DeviceN 色彩空間、軟校樣、疊印 |
| `crates/font` | OpenType/TrueType/CFF/Type 1 解析、HarfRust 塑形、Adobe CJK CMap、字型子集化、彩色字形（`COLR`/`SVG`/`CBDT`）、`FontLibrary` |
| `crates/js` | 具步數、記憶體與遞迴配額的沙箱化 JavaScript 執行時期（`boa_engine`） |
| `crates/display` | 格式無關 `Device` 協定、`DisplayList` 錄製/重播、`PagedDocument`、`Layout`、`OutlineItem`、`Link`、`MetadataKey` |
| `crates/pdf` | 獨立 PDF 1.0–2.0 解析器、XRef 修復、不可變 `Edit`/`History`、直譯器、AcroForm、內容脫敏、PAdES 簽章、PDF/A、PDF/UA、PDF/X、`PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` 與 `Book` 分頁、電子書（EPUB/MOBI/FB2/CHM/RTF/MD/TXT）、Office 套件、固定格式（XPS/SVG/EPS/DjVu/OFD/CBZ/影像）、範本、XFA |
| `crates/render` | 精確面積覆蓋軟體光柵化器、`Pixmap`、分帶串流轉譯、密集字形/輪廓快取、圖磚切分 |
| `crates/stext` | 結構化文字擷取（`TextPage`）、閱讀順序重建、5 策略評分表格偵測、精確/正規/模糊搜尋、三元組 `SearchIndex`、MathML |
| `crates/output` | 34 種非 PDF 寫入器（點陣、多頁 TIFF、PWG/URF/PCL/PCLm/PS/EPS、SVG、HTML/XHTML、Markdown、CSV、JSON/XML、DOCX/ODT/XLSX/ODS/PPTX/EPUB）+ RAG/hOCR/ALTO/TSV |
| `crates/barcode` | 全部 21 種一維/二維條碼純 Rust 編解碼器，內建 Radon 去傾斜與中值去雜點回退 |
| `crates/ocr` | 純 Rust 選擇性 OCR（`ocrs`/`rten` + Safetensors）、去傾斜/二值化、`ocr.*` 輸出與版面/圖表/鍵值對文件智慧 |
| `crates/cli` | 43 個子命令多合一 `rupdf` CLI（含 `rupdf raster` 與 `rupdf run` JS 宿主）及獨立 `rupdf-raster` 執行檔 |
| `crates/viewer` | 跨平台 GPU 桌面閱讀器（`wgpu` + `winit` + `AccessKit`），支援多分頁、深色模式、SyncTeX、HTTPS 串流載入與列印對話框 |
| `crates/mcp` | Model Context Protocol（MCP）JSON-RPC 2.0 stdio 伺服器，開放 11 個 `AllowedRoot` 沙箱化工具 |
| `crates/parity` | 差分一致性測試、1,017 份真實語料庫執行器、`verapdf-accuracy`、`qpdf --check-linearization`、fuzz-smoke、浸泡測試與 CI 基準 |
| `crates/xtask` | 工作區驗證、外部語料庫抓取與自動化任務 |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI 與 SDK

### CLI（`rupdf` 與 `rupdf raster`）

```bash
# 檢視中繼資料，並以 150 DPI 轉譯第 1-3 頁
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# 使用一鍵預設組（archive | print | web | rag | editable）或轉換 EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# 伺服器安全文字擷取（內容串流順序），啟用協作式逾時與嚴格警告
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# 永久脫敏 PII 並清除內嵌附件（無符合或殘留未檢檔案時回傳結束碼 3）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# 透過多合一 `rupdf raster` 進行 600 DPI 分帶列印光柵化
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust（`rupdf` 與 `ruoffice`）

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

### Python（`pyrupdf`）

RuPDF 的官方 Python 套件名稱為 **`pyrupdf`**（而非 PyPI 上屬於無關專案的 `rupdf`）。請自 GitHub Releases 安裝發布 wheel（PyPI 正式發布後即可執行 `pip install pyrupdf`）：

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
<summary><b>全部 6 大語言繫結與 WebViewer 速查表</b></summary>

<br>

| 生態系 | 路徑與套件 | 快速建置 / 安裝 | 文件指南 |
|---|---|---|---|
| **Python 3.9+** | `bindings/python`（`pyrupdf`，釋放 GIL 的 `abi3-py39`） | `pip install pyrupdf-*.whl` 或 `cd bindings/python && maturin develop --release` | [Python 參考](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm`（`@rupdf/wasm`，Web Worker `RenderPool`） | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM 與 TS 參考](../reference/wasm-typescript.md) |
| **瀏覽器 WebViewer** | `apps/webviewer/`（零框架入門檢視器） | `cd apps/webviewer && npm install && npm start` | [WASM 與 TS 參考](../reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios`（`RuPDF.xcframework`，SwiftPM + SwiftUI 範例） | 將解壓後的 `rupdf-*-apple-xcframework` 加入為 Swift Package 相依套件 | [Java、Android 與 iOS](../reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java`（`org.rupdf`、`org.rupdf.android` 4-ABI AAR） | 將 `rupdf-*-android.aar` 放入 `app/libs/` 或執行 `cd bindings/java && ./gradlew test` | [Java、Android 與 iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp`（`RuPDF.csproj`，Native AOT） | `dotnet add package RuPDF --source ./local-nupkgs` | [C、C++ 與 C# 參考](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp`（`rupdf.h`，純標頭檔 `rupdf.hpp`） | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C、C++ 與 C# 參考](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ 常見問題

<details>
<summary><b>RuPDF 是否連結任何 C 或 C++ 函式庫？</b></summary>
<br>
核心引擎、CLI、MCP 伺服器與 WebAssembly 建置皆未編譯或連結任何 C/C++ 函式庫。CI 於每次推送透過 <code>cargo deny</code> 強制把關（<code>deny.toml</code> 在桌面與 <code>wasm32-unknown-unknown</code> 目標上全面禁止 <code>cmake</code>、<code>bindgen</code> 與 <code>cc</code>，僅於 Linux 桌面 <code>rupdf-viewer</code> 的 Wayland 視窗後端保留單一受限例外）。
</details>

<details>
<summary><b>可以透過 Cargo 功能旗標或 <code>ruoffice</code> 精簡相依性嗎？</b></summary>
<br>
可以。頂層 <code>rupdf</code> Crate 提供七個可疊加的功能旗標（<code>pdf</code>、<code>ebooks</code>、<code>office</code>、<code>ocr</code>、<code>barcode</code>、<code>js</code>、<code>sevenz</code>），預設全開並於 CI 持續驗證 <code>--no-default-features</code>。若只需處理 Office 文件與範本而不需要 JS、OCR 或條碼，可直接採用輕量的 <code>ruoffice</code> Crate（可選 <code>pdf-export</code>）。它涵蓋 DOCX、XLSX、PPTX、ODT、ODS、ODP、HWPX 與舊版 DOC/XLS/PPT。
</details>

<details>
<summary><b>RuPDF 與 MuPDF、PDFium、Poppler 的比較表現如何？</b></summary>
<br>
在 572 份 GovDocs1 與 SafeDocs 網頁 PDF（1,031 頁）上，RuPDF 達到 <code>0.21%</code> 的獨立視覺異常率與 <code>98.9%</code> 的 MuPDF 一致率。此結果與 PDFium、hayro 並列，優於 MuPDF 1.28.7（<code>0.41%</code>）與 Poppler（<code>1.54%</code>）。在 12 本 &times; 100 頁長書（純工作時間）上，RuPDF 與 MuPDF 及 PDFium 打平（<code>27.7 s</code> 對比 <code>27.8 s</code> 與 <code>28.1 s</code>）。在 40 份混合文件上，純工作時間由 MuPDF 與 PDFium 小幅領先（<code>11.0 s</code> 與 <code>10.7 s</code> 對比 RuPDF <code>11.7 s</code>），計入每檔啟動後 RuPDF 領先 PDFium（<code>12.0 s</code> 對比 <code>13.4 s</code>）。8 執行緒下比 MuPDF CLI 快 ~2.5&times;（<code>3.7 s</code> 對比 <code>9.0 s</code>，僅比較 CLI），且 5,000 份毀損 PDF 達成 <code>0</code> 崩潰。完整數據與說明請見 <a href="../benchmarks/index.md">基準測試與驗證</a>。
</details>

<details>
<summary><b>RuPDF 的 PDF/A 驗證器足以作為具法律效力的歸檔認證嗎？</b></summary>
<br>
目前尚不足以單獨取代正式認證。RuPDF 驗證器涵蓋結構語法與 PDF/A（<code>1b</code>、<code>1a</code>、<code>2b</code>、<code>2u</code>、<code>2a</code>、<code>3b</code>、<code>4</code>、<code>4e</code>、<code>4f</code>）及 PDF/UA 規則，包含 XMP 屬性值型別與 RDF 容器種類。CI 持續針對完整公開 <code>veraPDF</code> 語料庫追蹤準確度。通過時會回報<i>「RuPDF 內建檢查未發現問題」</i>。針對具法律效力的歸檔合規需求，請同時搭配外部 <a href="https://verapdf.org/"><code>veraPDF</code></a> 執行驗證。
</details>

<details>
<summary><b>RuPDF 如何防範惡意 PDF 與不完全脫敏？</b></summary>
<br>
全部 20 個工作區 Crate 均禁止 <code>unsafe</code> 程式碼，並落實 <code>Limits</code> 與協作式 <code>CancelToken</code> 配額。這些配額控管預配置影像像素與壓縮比、直譯期 Form XObject、顯示事件與單頁字元數，並結合 CLI <code>--timeout &lt;secs&gt;</code> 與 <code>--strict-warnings</code>。在 16 份惡意 DoS 檔案上，RuPDF 繪製尖峰記憶體為 <code>532 MB</code>，相較之下 PDFium 達 <code>5.1 GB</code>。隱私脫敏方面，<code>rupdf redact</code> 於預設模式清除 <code>36/39</code> 處隱藏位置，搭配 <code>--scrub-attachments</code> 可剝除 <code>/AF</code> 與 <code>/EF</code> 附件，並於存檔後強制重新開啟掃描。若任何脫敏詞條殘留、零符合或仍有未檢附件，指令會回傳結束碼 <code>3</code>。
</details>

<details>
<summary><b>哪些平台與語言繫結提供預編譯套件？</b></summary>
<br>
每次 GitHub Release 皆提供 Windows（<code>x64</code>、<code>x86</code>、<code>arm64</code>）、macOS（<code>arm64</code>、<code>x86_64</code>、<code>Universal2</code>）與 Linux（<code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> 支援 <code>glibc 2.35+</code> 及靜態 <code>musl</code>）的 CLI、MCP 與 Viewer 壓縮檔與安裝程式。發佈內容同時包含 C/C++ 動態與靜態 SDK、Python <code>pyrupdf</code> <code>cp39-abi3</code> wheel、4-ABI Android AAR 與 Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package。多 RID .NET 8 NuGet 套件、可自動解壓內建 JNI 原生程式庫的 Java JAR，以及 <code>@rupdf/wasm</code> web/bundler/Node 套件補齊了完整發佈矩陣。
</details>

<details>
<summary><b>RuPDF 採用何種授權條款？</b></summary>
<br>
RuPDF 採用 <b>GNU Affero General Public License v3.0 or later（<code>AGPL-3.0-or-later</code>）</b>，與內附的 URW Base 35 字型一致（包含標準 PostScript/PDF 嵌入例外條款）。所有第三方 Rust 相依套件均經 <code>deny.toml</code> 中的明確 SPDX 授權白名單檢核，完整資訊載於 <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>。
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ 自行建置

需要 Rust `1.93+`（[`rust-toolchain.toml`](../../rust-toolchain.toml) 鎖定 `stable` 通道，Edition 2024）。建置 Rust 函式庫、CLI、MCP 伺服器或 WebAssembly 皆不需任何 C/C++ 編譯器。於 Linux 桌面編譯 `rupdf-viewer` 時，請安裝系統視窗標頭檔（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）。

```bash
# 安裝多合一 CLI、GPU 桌面閱讀器或沙箱化 MCP 伺服器
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# 完整工作區驗證：格式、clippy (-D warnings)、測試、授權/政策稽核與文件建置
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>專案目錄結構</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo 組態與別名
├── .github/
│   └── workflows/              # CI、GitHub Pages 文件、1,017 份真實語料庫、模糊測試與發布流程
├── apps/
│   └── webviewer/              # 零框架互動式瀏覽器 WebViewer（@rupdf/wasm + RenderPool）
├── assets/                     # Folded-Forge R 品牌向量標誌與識別稿
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + 純標頭檔 C++20 RAII 封裝 (`rupdf.hpp`)
│   ├── csharp/                 # 支援 Native AOT 的 .NET 8 C# 繫結 (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM 套件 (`Package.swift`)、Swift 封裝與 SwiftUI 範例
│   ├── java/                   # JVM 17+ JNI 繫結、4-ABI Android AAR 與 Jetpack Compose 範例
│   ├── python/                 # 純 Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) 與 Web Worker `RenderPool`
├── crates/                     # 20 個 `#![forbid(unsafe_code)]` 純 Rust 工作區 Crate
│   ├── barcode/                # 21 種純 Rust 一維/二維條碼編解碼 + 去傾斜/去雜點
│   ├── cli/                    # 43 個子命令多合一 `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # 串流過濾器、15+ 影像編解碼、純 Rust 密碼學
│   ├── color/                  # ICC v2/v4 色彩管理、CMYK/特別色分色、疊印
│   ├── core/                   # 幾何、資源上限、取消令牌、封存、29+ 格式偵測
│   ├── display/                # 格式無關 `Device`、`DisplayList`、`PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1、HarfRust 塑形、Adobe CMap、子集化
│   ├── js/                     # 具配額控制的沙箱化 JavaScript 引擎 (`boa_engine`)
│   ├── mcp/                    # 沙箱化 Model Context Protocol JSON-RPC 2.0 伺服器（11 工具）
│   ├── ocr/                    # 純 Rust `ocrs`/`rten` 與 Safetensors OCR + 版面/圖表/鍵值對智慧
│   ├── output/                 # 34 種非 PDF 寫入器（點陣、TIFF、列印、EPS、SVG、Office、RAG）
│   ├── parity/                 # 差分一致性、真實語料庫、veraPDF 與線性化閘門
│   ├── pdf/                    # 獨立 PDF 1.0-2.0 引擎、編輯器、脫敏、簽章、PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`、電子書、Office、XPS/SVG/EPS/DjVu/OFD、XFA
│   ├── render/                 # 精確覆蓋軟體光柵化器、`Pixmap`、分帶與圖磚
│   ├── ruoffice/               # 輕量純 Rust Office 門面 (`OfficeDocument`、範本、PDF 匯出)
│   ├── rupdf/                  # 統一 `Send + Sync` 總門面，具 7 個模組化 Cargo 功能
│   ├── stext/                  # 結構化文字、閱讀順序、5 策略表格、三元組/模糊搜尋
│   ├── viewer/                 # 跨平台 `wgpu` + `winit` + `AccessKit` 桌面閱讀器
│   └── xtask/                  # 工作區驗證與外部語料庫自動化
├── docs/
│   ├── images/                 # 自適應深/淺色 Folded-Forge SVG 首頁橫幅
│   └── ...                     # 25 頁 GitHub Pages / Material for MkDocs 文件入口與多語系 README
├── fuzz/                       # 13 個獨立 libFuzzer 模糊測試目標
├── packaging/                  # Windows WiX MSI、macOS Info.plist、Linux RPM/AppImage/Flatpak、Homebrew、Winget、Scoop
├── parity/                     # 鎖定 SHA-256 的外部一致性語料清單與測試檔
├── tools/                      # 差分驗證輔助工具
├── .readthedocs.yaml           # 可選 Read the Docs v2 鏡像設定
├── Cargo.toml                  # 20-Crate 工作區清單與 forbid(unsafe_code) 規則
├── CONTRIBUTING.md             # 獨立實作貢獻規範與 PR 檢查清單
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── SECURITY.md                 # 安全漏洞回報政策與支援版本
├── THIRD_PARTY_NOTICES.md      # 完整第三方套件、字型、CMap 與字形表聲明
├── deny.toml                   # 零 C/C++ 建置政策與 SPDX 授權白名單
├── mkdocs.yml                  # Material for MkDocs 組態（https://abelokoj.github.io/RuPDF/）
└── rust-toolchain.toml         # 鎖定穩定版 Rust 工具鏈與 rustfmt/clippy 元件
```

</details>

---

<a id="credits"></a>

## 📜 致謝與授權條款

RuPDF 為獨立實作。貢獻者研讀公開規格與成熟引擎，但不複製任何程式碼。完整貢獻指南載於 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)，安全漏洞回報政策載於 [`SECURITY.md`](../../SECURITY.md)，第三方 Crate、字型、CMap 與字形表歸屬載於 [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)。完整使用手冊與 API 文件託管於 **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**（原始檔位於 [`docs/index.md`](../index.md)）。

- **[HarfRust](https://github.com/harfbuzz/harfrust)**、**[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** 與 **[fontique](https://github.com/linebender/parley)** 提供純 Rust OpenType 塑形、輪廓解碼與系統字型探索。
- **[html5ever](https://github.com/servo/html5ever)**、**[Taffy](https://github.com/DioxusLabs/taffy)** 與 **[comrak](https://github.com/kivikakk/comrak)** 提供 HTML5、CSS Flexbox/Grid 與 CommonMark 排版引擎。
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** 提供純 Rust 離線神經 OCR。**[wgpu](https://github.com/gfx-rs/wgpu)**、**[winit](https://github.com/rust-windowing/winit)** 與 **[AccessKit](https://github.com/AccessKit/accesskit)** 提供原生 GPU 檢視與系統螢幕報讀無障礙支援。
- **URW Base 35 Fonts**（`AGPL-3.0-or-later` 附字型嵌入例外）與 **Adobe CMap Resources &amp; Glyph List**（3-Clause BSD）。

本專案採用 **GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** 授權。全文請見 [`LICENSE`](../../LICENSE)。
