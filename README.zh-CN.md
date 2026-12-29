<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="RuPDF" src="docs/images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>语言：</strong> <a href="README.md">English</a> | <a href="docs/ar/README.md">العربية</a> | <a href="docs/pt-BR/README.md">Português (Brasil)</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="docs/zh-TW/README.md">繁體中文</a> | <a href="docs/ja-JP/README.md">日本語</a> | <a href="docs/ko-KR/README.md">한국어</a> | <a href="docs/tr/README.md">Türkçe</a> | <a href="docs/ru/README.md">Русский</a> | <a href="docs/vi-VN/README.md">Tiếng Việt</a> | <a href="docs/th/README.md">ไทย</a> | <a href="docs/de-DE/README.md">Deutsch</a> | <a href="docs/es/README.md">Español</a> | <a href="docs/uk-UA/README.md">Українська</a> | <a href="docs/pl/README.md">Polski</a> | <a href="docs/bn/README.md">বাংলা</a> | <a href="docs/it-IT/README.md">Italiano</a> | <a href="docs/fr-FR/README.md">Français</a></p>

### 极速。安全。纯 Rust。

一款独立实现、100% 内存安全（`#![forbid(unsafe_code)]`）的多格式文档引擎，采用纯 Rust 从零构建，零 C/C++ 引擎依赖。它覆盖 PDF、Office、电子书、EPS、SVG、OCR、条码、内容脱敏、数字签名与 RAG，提供模块化的 `rupdf` 与 `ruoffice` Crate。工作区包含 43 条子命令的 CLI、原生 GPU 桌面阅读器、浏览器 WebViewer、沙箱化 MCP 服务器以及六大原生语言绑定。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.1-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.1"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="docs/getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Docs-rupdf.readthedocs.io-DC2626?style=flat-square&logo=readthedocs&logoColor=white" alt="Read the Docs"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">缘起</a> · <a href="#overview">概览</a> · <a href="#independent-benchmarks">基准测试</a> · <a href="#download">下载安装</a> · <a href="#the-tour">功能导览</a> · <a href="#security-and-safety">安全性</a> · <a href="#cli-and-sdks">CLI 与 SDK</a> · <a href="#faq">常见问题</a> · <a href="#build-it-yourself">自行构建</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.1-168349?style=for-the-badge&logo=github&logoColor=white" alt="下载 v0.1.0-beta.1"></a>
<a href="https://rupdf.readthedocs.io/"><img src="https://img.shields.io/badge/Read_Docs-rupdf.readthedocs.io-1E293B?style=for-the-badge&logo=readthedocs&logoColor=white" alt="阅读文档"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 缘起

不受信任的 PDF、Office 套件文档、字体与内嵌图像是现代软件中风险最高的解析攻击面之一。然而，大多数文档处理流水线仍然在拼接数十年历史的 C/C++ 渲染库与独立的 Office 转换和 OCR 运行时。它们往往依赖脆弱的表面黑框遮盖式“脱敏”，并受限于与多核服务器和 WebAssembly 格格不入的线程上下文锁。

**RuPDF** 选择了一条从零构建的道路。每一个解析器、图像编解码器、ICC 色彩管线、OpenType 排版引擎、软件光栅化器、Office/电子书重排布局引擎、条码编解码器、OCR 运行时与密码学签名模块，都统一位于同一个启用 `#![forbid(unsafe_code)]` 的纯 Rust 工作区中。引擎零 C/C++ 依赖，并提供 `Send + Sync` 的不可变文档快照。同一套引擎同时驱动 43 条子命令的多合一 CLI、原生 GPU 桌面阅读器、浏览器 WebViewer、沙箱化 MCP 服务器、模块化 Rust Crate（`rupdf` 与 `ruoffice`）以及六大原生语言绑定。

> **Beta 状态（`v0.1.0-beta.1`）：** RuPDF 的渲染器、损坏文件恢复能力、内容脱敏引擎与签名验证器已与 MuPDF、PDFium、Poppler、Xpdf、hayro、Ghostscript、pdf.js、PDFBox、PyMuPDF、qpdf 及 pyHanko 完成了独立基准对比。公共 API 与 PDF/A 合规检查仍在持续完善中。对于具有法律效力的 PDF/A 归档认证，请同时运行外部 [`veraPDF`](https://verapdf.org/) 进行校验。

---

<a id="overview"></a>

## 🚀 概览

RuPDF 将固定版式文档、流式电子书、现代与旧版 Office 套件、矢量图形以及位图图像统一到同一条线程安全的纯 Rust 流水线中。所有功能均完全离线运行，无需 C/C++ 构建工具链，也绝不发起静默网络请求。

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++ 级安全性能</h3><p>在 572 份未见过 PDF 上的独立视觉异常率仅 <b>0.21%</b>，与 PDFium 和 hayro 持平，且 3,000 份损坏文件 <b>0 崩溃</b>。1,200 页长书渲染排名<b>第一</b>（<code>21.2 s</code>，已剔除启动耗时），8 线程下比 MuPDF CLI <b>快 2.55&times;</b>。</p></td>
<td width="33%" valign="top"><h3>🔐 安全与真正的内容脱敏</h3><p>全工作区强制 <code>#![forbid(unsafe_code)]</code> 与零 C/C++ 引擎策略，严格的 <code>Limits</code>/<code>--timeout</code> 资源上限，成功清除 <b>36/39</b> 处隐藏敏感信息（支持 <code>--scrub-attachments</code>），并拦截 <b>16/16</b> 项签名篡改攻击。</p></td>
<td width="33%" valign="top"><h3>🖥️ 一套引擎，全平台覆盖</h3><p>支持 <b>29+</b> 种输入格式转 <b>35+</b> 种输出格式（PDF、Office、EPS、电子书、OCR、21 种条码），提供模块化 <code>rupdf</code> 与轻量 <code>ruoffice</code> Crate、43 条子命令 CLI、GPU 桌面阅读器、浏览器 WebViewer、MCP 服务器及 6 套原生 SDK。</p></td>
</tr>
</table>

### ✨ RuPDF 核心能力

| 领域 | 亮点 |
| :--- | :--- |
| 🖼️ **渲染与阅读** | 精确面积覆盖软件光栅化器、ICC v2/v4 色彩管理、CMYK 与专色叠印、600+ DPI 分带流式输出（`rupdf raster`）、原生 `wgpu` + `winit` + `AccessKit` GPU 桌面阅读器（`rupdf-viewer`）以及开箱即用的浏览器 WebViewer（`apps/webviewer/`）。 |
| 🔄 **全格式通用转换** | 支持 **29+ 种输入格式**（PDF 1.0–2.0、EPS、DOCX/XLSX/PPTX、ODT/ODS/ODP、旧版 DOC/XLS/PPT、HWPX、EPUB、MOBI/AZW3、FB2、CHM、RTF、EML、HTML/XHTML、Markdown、XPS、SVG、DjVu、OFD、漫画归档及 15+ 种图像编解码）输出至 **35+ 种格式**，并提供一键工作流预设（`--preset archive\|print\|web\|rag\|editable`）。 |
| ✍️ **编辑、签名与脱敏** | 不可变快照 `Edit`/`History`、AcroForm 表单与 XFDF/FDF/`multifill` 批量填充、可移除印章与 Bates 编号、PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）与 Ed25519 签名、Factur-X/ZUGFeRD 电子发票，以及支持 `--scrub-attachments` 的真正内容流脱敏。 |
| 🔍 **文本、表格与 RAG** | 支持阅读顺序与内容流顺序（`--order stream`）文本提取、5 策略评分表格识别、保留标题层级的 RAG 分块（`rupdf chunks`，含 `tsv`、`hocr`、`alto`、`exact-html`）、三元组索引与 OCR 容错模糊搜索，以及 MathML/图表/键值对提取（`rupdf intel`）。 |
| 🏷️ **OCR 与 21 种条码** | 纯 Rust 离线神经（`ocrs`/`rten` 与 Safetensors）选择性 OCR，生成可搜索的 `ocr.pdf` 图层。纯 Rust 实现全部 21 种 ISO/IEC 与 SMPTE 一维/二维条码编解码，内置倾斜校正与去噪回退机制。 |
| 🧩 **模块化 Crate 与 SDK** | `rupdf` 提供 7 个可叠加 Cargo 特性 + 轻量级 `ruoffice` Office Crate、43 条子命令多合一 CLI、11 工具沙箱化 MCP 服务器（`rupdf-mcp`），以及 C11、C++20、.NET 8、Python（`abi3-py39`）、Java、Android 4-ABI AAR、Apple iOS/macOS XCFramework 与 `@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 独立基准测试

所有基准测试均运行在 RuPDF 开发过程中从未接触过的**未见真实世界 PDF** 上（2026 年 12 月 28 日，AMD Ryzen 7 6800H，Ubuntu 26.04/WSL，150 DPI 未压缩输出）。**单次进程启动耗时已剔除**，以便公平对比稳态库吞吐量。完整方法论、置信区间、局限说明及 CI 回归套件请参阅[基准测试与验证](docs/benchmarks/index.md)。

| 基准项目 | RuPDF `0.1.0` | MuPDF `1.28.7` | PDFium `162.0` | 其他引擎 |
|---|---|---|---|---|
| **视觉准确度**（572 份未见 GovDocs1 + SafeDocs PDF，共 1,031 页，独立异常率，越低越好） | **`0.21%`**（2 页，与 MuPDF 一致率 **98.9%**） | `0.42%`（4 页） | `0.21%`（2 页） | Xpdf `0.00%`、hayro `0.21%`、Poppler `1.55%`（15 页） |
| **长篇书籍**（12 本 &times; 100 页 = 1,200 页，已剔除启动耗时） | **`21.2 s`（第一）** | `21.5 s` | `23.8 s` | hayro `33.7 s`、Poppler `44.3 s`、Xpdf `51.1 s` |
| **混合文档**（40 份 &le;8 页文档，已剔除启动耗时） | `12.4 s`（MuPDF 的 `1.11x`，PDFium 的 `1.09x`） | `11.6 s` | **`10.2 s`** | hayro `13.5 s`、Xpdf `19.8 s`、Poppler `21.3 s`。比 Ghostscript/pdf.js/PDFBox 快 3&ndash;7&times; |
| **多线程渲染**（8 线程，300 页，含启动耗时） | **`3.1 s`**（比 MuPDF CLI **快 2.55&times;**） | `7.9 s` | 单线程 | RuPDF 单线程 `9.3 s` 对比 MuPDF 单线程 `11.8 s` |
| **损坏 PDF**（3,000 份随机损坏文件） | **`0` 崩溃 / `0` 卡死**（打开 `2,585` 份，安全拒绝 `415` 份） | `0` 崩溃（打开 `1,748` 份） | `0` 崩溃（打开 `1,746` 份） | Poppler `1` 次崩溃，hayro `612` 次崩溃 |
| **恶意 DoS 峰值渲染内存**（16 份对抗样本） | **`532 MB`** | — | `5.1 GB` | 40 份常规文档典型内存：RuPDF `32 MB` 对比 PDFBox `247 MB`、pdf.js `514 MB` |
| **内容脱敏彻底度**（39 处敏感信息藏匿位置） | 已清除 **`36 / 39`** | — | — | PyMuPDF 默认 `19 / 39`，额外清理 `25 / 39` |
| **签名篡改检测**（16 项伪造/篡改攻击） | 全部拦截 **`16 / 16`** | — | — | 与 `pyHanko 0.38.2` 持平（`16/16`） |

---

<a id="download"></a><a id="install"></a>

## 📥 下载与安装

GitHub Actions 自动化构建（[`release.yml`](.github/workflows/release.yml)）在 **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.1)** 上发布了 **`v0.1.0-beta.1`** 的 74 份已校验产物（73 个发布包 + `SHA256SUMS.txt`）：

| 平台 / 目标 | 发布包格式（`v0.1.0-beta.1`） | 说明 |
|---|---|---|
| **Windows**（`x64`、`x86`、`arm64`） | CLI `.msi` 与 `.zip`、独立 `RuPDF-Viewer-*.msi`/`.zip`、动态 `rupdf-c-sdk-*.zip` 与静态 `rupdf-c-static-*.zip` | 多合一 `rupdf.exe` + `rupdf-raster.cmd` 垫片 + `rupdf-mcp.exe`。附带 Winget（`packaging/winget/`）与 Scoop（`packaging/scoop/`）清单模板 |
| **macOS**（`arm64`、`x86_64`、`Universal2`） | CLI `.tar.gz`、`RuPDF-Viewer-*.dmg`、动态与静态 C/C++ SDK `.tar.gz` | 原生 Apple Silicon、Intel 及 Universal2 构建。`packaging/homebrew/` 提供 Homebrew formula 与 cask 模板 |
| **Linux**（`x86_64`、`aarch64`、静态 `musl`、`i686`、`armv7`） | CLI 与独立 `rupdf-viewer` `.tar.gz`、`.deb`、`.rpm`、动态与静态 C/C++ SDK `.tar.gz` | 静态 musl 二进制零运行时依赖。`packaging/linux/` 提供 AppImage 与 Flatpak 模板 |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.1-apple-xcframework.zip` | SwiftPM 包（`Package.swift`，面向 iOS、Simulator 与 macOS 的 `RuPDF.xcframework`，`opt-level = "s"`）、Swift 封装及 SwiftUI 示例 |
| **Android SDK**（API 24+） | `rupdf-v0.1.0-beta.1-android.aar` | 内置全部 4 个 ABI（`arm64-v8a`、`armeabi-v7a`、`x86_64`、`x86`，`opt-level = "s"`）+ 零拷贝 `AndroidDrawDevice` + Jetpack Compose 示例 |
| **语言绑定包** | Python `cp39-abi3` wheel 与 sdist、`.NET 8` 多 RID `RuPDF.0.1.0.nupkg`、Java `rupdf-java-0.1.0.jar` + 纯净 `-sources.jar` + JNI 包、`rupdf-wasm-*.tar.gz` | 覆盖 Linux/macOS/Windows 预编译产物。所有下载均可通过 `SHA256SUMS.txt` 校验 |

### Rust（Cargo，Edition 2024，MSRV 1.93）

```toml
[dependencies]
# 完整引擎（默认启用：pdf, ebooks, office, ocr, barcode, js, sevenz）
rupdf = "0.1"

# 精简纯 PDF 构建（可叠加特性，按需裁剪）：
# rupdf = { version = "0.1", default-features = false, features = ["pdf"] }

# 轻量纯 Office 兄弟 Crate（不含 JS、OCR 与条码依赖）：
# ruoffice = "0.1"
```

跨平台交叉编译选项、Android `cargo-ndk` 构建以及 `packaging/` 下的包管理器模板详见完整[安装指南](docs/getting-started/installation.md)。

---

<a id="the-tour"></a>

## 🧭 功能导览

### 📄 渲染、编辑与行业标准

- **安全 Rust 实现 C/C++ 级渲染速度。** 定点数 DDA 扫描线步进、无锁 `OnceLock` 字体轮廓缓存、2,048 槽 L1 字形缓存以及整页直接流式渲染（`PdfDocument::interpret_into`）保证了高速渲染。管线支持 8 位/16 位 RGB、灰度、CMYK、ICC 软打样、叠印、软蒙版与 OpenType SVG/COLR 彩色字形。
- **带快照历史的不可变 PDF 编辑。** 通过不可变快照支持创建、合并、双面扫描自动穿插合并、拆分、裁切、海报分块、线性化优化（`clean -l`）、字体子集化与扁平化（`bake`）。支持 AcroForm 表单编辑、CSV/JSON 批量套打（`multifill`）、FDF/XFDF 交换，以及可移除的结构化印章、水印、页眉页脚与 Bates 编号。
- **归档标准、电子发票与密码学签名。** 支持面向 PDF/A（`1b`–`4f`）、PDF/UA（`1`/`2`）与 PDF/X（`1a`/`3`/`4`）的检查与转换，并嵌入 Factur-X、ZUGFeRD 或 XRechnung XML 发票与 `/Collection` 文件包。支持 SHA-256 PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）、Ed25519、RFC 3161 TSA、OCSP/CRL LTV、DocMDP 与 ISO/TS 32004 `/MAC` 签名的签发与验证。

### 🔄 全格式转换、Office 与 EPS

- **29+ 种输入格式转 35+ 种输出格式。** 通过统一的 `Document` API 打开固定版式、流式排版、归档、图像与 Office 文档。可导出为 PDF、EPS、SVG、PNG、JPEG、JP2、多页 TIFF、PSD、PWG/URF/PCL/PCLm/PostScript、Markdown、HTML/XHTML、CSV、DOCX/ODT、XLSX/ODS、PPTX 或 EPUB，也可使用 `rupdf convert --preset <archive|print|web|rag|editable>` 一键应用目标场景预设。
- **原生 EPS 读写。** `DocumentFormat::Eps` 通过受限的纯 Rust PostScript 图形子集读取器解析 ASCII `%!PS-Adobe-` EPSF 与二进制 DOS EPS 头。`OutputFormat::Eps` 输出规范的 `%!PS-Adobe-3.0 EPSF-3.0`，精确写入 `%%BoundingBox` 与 `%%HiResBoundingBox`。
- **轻量 `ruoffice` Crate、HTML `Story` 与 Mustache 模板。** 当项目仅需处理 DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX 或旧版 Office 时，可直接引入 `ruoffice` 以剥离 JS、OCR 和条码依赖。通过 `Story` 将 HTML5/CSS/Taffy 直接分页生成 PDF，或通过 `rupdf template` 渲染 Mustache HTML 与 Word `.docx` 模板。

### 🔍 文本提取、OCR 与条码

- **可选排序模式的结构化文本提取。** 提取带语义样式与紧凑字形边界框的文本，支持 `ReadingOrder::Automatic`、`Layout`、`Tags` 以及原始内容流顺序（`--order <auto|stream|layout|visual|tags>`）。默认完整保留目录点线（dot leaders）和页码，除非显式启用页眉页脚剥离。
- **表格、RAG 分块与文档智能。** 内置 5 策略评分表格检测（`Auto`、`Lattice`、`Stream`、`Grid`、`Hybrid`）与保留标题路径的 RAG 分块（`rupdf chunks` 及 `tsv`、`hocr`、`alto`、`exact-html`）。同时提供持久化三元组索引与 OCR 容错模糊搜索（`rupdf grep`），以及版面、图表转表格、键值对与 MathML 提取（`rupdf intel`）。
- **离线纯 Rust OCR 与 21 种条码制式。** 使用本地 `.rten`（`ocrs`/`rten`）或 Safetensors 神经权重（绝不自动联网下载），将扫描页或仅含图像的区域转换为可搜索的 `ocr.pdf`。纯 Rust 编解码全部 21 种 ISO/IEC 与 SMPTE 一维/二维条码，并对倾斜与噪点扫描自动启用纠偏与中值去噪回退。

### 🖥️ 桌面阅读器、WebViewer 与 MCP

- **原生 GPU 桌面阅读器（`rupdf-viewer`）。** 基于 `wgpu`、`winit` 与 `AccessKit` 的跨平台多标签阅读器，提供有界 LRU 瓦片缓存、保照片色彩的深色模式、双色调着色与护眼暖光。同时支持 SyncTeX 正反向定位、渐进式 HTTPS 范围加载、交互式打印选项（`PrintOptions`）、批注、AcroForm 表单与自定义 JSON 快捷键映射。
- **零框架浏览器 WebViewer（`apps/webviewer/`）。** 基于 `@rupdf/wasm` 与 Web Worker `RenderPool` 的深/浅色浏览器阅读器，支持拖拽打开、缩略图、缩放、搜索高亮、文本复制、PNG 导出及元数据/大纲抽屉。
- **沙箱化 MCP 服务器（`rupdf-mcp`）与多合一 CLI（`rupdf`）。** 通过 JSON-RPC 2.0 stdio 在严格规范化的 `AllowedRoot` 沙箱内开放 11 个文档工具。可使用 43 条子命令的多合一 `rupdf` CLI（含 `rupdf raster` 与沙箱化 `rupdf run` JS 脚本）构建自动化流水线。

<a id="security-and-safety"></a>

### 🔒 安全性与可靠性

工作区的每一层都将不受信任的文档视为潜在恶意输入加以防护。

- **编译期内存安全与零 C/C++ 引擎策略。** 全部 20 个工作区 Crate 强制开启 `#![forbid(unsafe_code)]` 与 `#![forbid(unsafe_op_in_unsafe_fn)]`，并通过 `cargo deny` 在核心引擎、CLI、MCP 及 WebAssembly 目标中禁用 `cc`、`cmake` 与 `bindgen`。
- **严格资源上限、超时中断与严格警告模式。** `Limits` 与 `CancelToken` 约束解码流大小、预分配图像像素与压缩比、嵌套 Form XObject 展开次数、单页字符数、递归深度与 JS 执行配额。CLI 提供全局 `--timeout <secs>` 看门狗取消和 `--strict-warnings`，确保空白损坏页或不支持的解码器（如 AVIF）不会静默通过。
- **真正的内容脱敏与安全加密默认值。** `rupdf redact` 重写内容流、擦除光栅像素并归一化弯/直引号与破折号。它会明确警告 `uninspected_attachments`，支持 `--scrub-attachments`，并在零匹配或残留未检附件时返回退出码 `3`。向 `rupdf clean` 传入 `-U` 或 `-O` 而未指定 `-E` 时自动默认使用 `aes-256`（`aes-256-gcm` 已注明为实验性 ISO/TS 32003 扩展，第三方阅读器兼容性有限）。
- **持续模糊测试与对抗压力测试。** `fuzz/fuzz_targets/` 下维护 13 个 libFuzzer 目标，每次 CI 运行 2,500 轮 fuzz-smoke 与 1,000 份混合文档浸泡测试，并在 3,000 份随机损坏 PDF 上实现 `0` 崩溃。详情请参阅[安全与可靠性模型](docs/reference/security-and-safety.md)。

<details>
<summary><b>20 个工作区 Crate 详细清单</b></summary>

<br>

20 个启用 `#![forbid(unsafe_code)]` 的纯 Rust Crate（Edition 2024，MSRV 1.93）共同构成清晰、可审计的统一工作区：

| Crate | 职责 |
|---|---|
| `crates/rupdf` | 统一 `Send + Sync` 多格式门面（`Document`、`Page`、`RenderConfig`、`ConversionPreset`、写入器、对比、校验、重排），提供 7 个可叠加 Cargo 特性 |
| `crates/ruoffice` | 轻量纯 Rust Office 门面（`OfficeDocument`、`OfficePage`、模板、可选 `pdf-export`），不含 JS、OCR 与条码依赖 |
| `crates/core` | 几何类型（`Point`、`Rect`、`IntRect`、`Quad`、`Matrix`）、`Path`、`Limits`、`CancelToken`、`Diagnostics`、`DocumentFormat`（29+）、归档（`ZIP`/`TAR`/`RAR`/`7z`/`CFB`） |
| `crates/codec` | 流过滤器（Flate/Zopfli、Brotli、LZW、ASCII85/Hex、RunLength、CCITT G3/G4、JBIG2、预测器）、15+ 种图像解码器、纯 Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 色彩配置文件管理、Device/Calibrated/Lab/Indexed/Separation/DeviceN 色彩空间、软打样、叠印 |
| `crates/font` | OpenType/TrueType/CFF/Type 1 解析、HarfRust 塑形、Adobe CJK CMap、字体子集化、彩色字形（`COLR`/`SVG`/`CBDT`）、`FontLibrary` |
| `crates/js` | 带步数、内存与递归配额的沙箱化 JavaScript 运行时（`boa_engine`） |
| `crates/display` | 格式无关的 `Device` 协议、`DisplayList` 录制/回放、`PagedDocument`、`Layout`、`OutlineItem`、`Link`、`MetadataKey` |
| `crates/pdf` | 独立 PDF 1.0–2.0 解析器、XRef 修复、不可变 `Edit`/`History`、解释器、AcroForm、内容脱敏、PAdES 签名、PDF/A、PDF/UA、PDF/X、`PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` 与 `Book` 分页、电子书（EPUB/MOBI/FB2/CHM/RTF/MD/TXT）、Office 套件、固定格式（XPS/SVG/EPS/DjVu/OFD/CBZ/图像）、模板、XFA |
| `crates/render` | 精确面积覆盖软件光栅化器、`Pixmap`、分带流式渲染、密集字形/轮廓缓存、瓦片拆分 |
| `crates/stext` | 结构化文本提取（`TextPage`）、阅读顺序重建、5 策略评分表格检测、精确/正则/模糊搜索、三元组 `SearchIndex`、MathML |
| `crates/output` | 34 种非 PDF 写入器（位图、多页 TIFF、PWG/URF/PCL/PCLm/PS/EPS、SVG、HTML/XHTML、Markdown、CSV、JSON/XML、DOCX/ODT/XLSX/ODS/PPTX/EPUB）+ RAG/hOCR/ALTO/TSV |
| `crates/barcode` | 全部 21 种一维/二维条码的纯 Rust 编解码器，内置 Radon 纠偏与中值去噪回退 |
| `crates/ocr` | 纯 Rust 选择性 OCR（`ocrs`/`rten` + Safetensors）、纠偏/二值化、`ocr.*` 输出，以及版面/图表/键值对文档智能 |
| `crates/cli` | 43 条子命令多合一 `rupdf` CLI（含 `rupdf raster` 与 `rupdf run` JS 宿主）及独立 `rupdf-raster` 二进制 |
| `crates/viewer` | 跨平台 GPU 桌面阅读器（`wgpu` + `winit` + `AccessKit`），支持多标签、深色模式、SyncTeX、HTTPS 流式加载与打印对话框 |
| `crates/mcp` | Model Context Protocol（MCP）JSON-RPC 2.0 stdio 服务器，提供 11 个 `AllowedRoot` 沙箱化工具 |
| `crates/parity` | 差分一致性测试框架、1,017 份真实语料库运行器、`verapdf-accuracy`、`qpdf --check-linearization`、fuzz-smoke、浸泡测试与 CI 基准 |
| `crates/xtask` | 工作区验证、外部测试语料拉取与自动化任务 |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI 与 SDK

### CLI（`rupdf` 与 `rupdf raster`）

```bash
# 查看元数据，并以 150 DPI 渲染第 1-3 页
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# 使用一键预设（archive | print | web | rag | editable）或转换 EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# 面向服务器的流顺序文本提取，启用协作式超时与严格警告模式
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# 永久脱敏 PII 并清除内嵌附件（无匹配或残留未检附件时返回退出码 3）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# 通过多合一 `rupdf raster` 进行 600 DPI 分带打印光栅化
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust（`rupdf` 与 `ruoffice`）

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
<summary><b>全部 6 大语言绑定与 WebViewer 速查表</b></summary>

<br>

| 生态 | 路径与包名 | 快速构建 / 安装 | 文档指南 |
|---|---|---|---|
| **Python 3.9+** | `bindings/python`（`rupdf`，释放 GIL 的 `abi3-py39`） | `pip install rupdf-*.whl` 或 `cd bindings/python && maturin develop --release` | [Python 参考](docs/reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm`（`@rupdf/wasm`，Web Worker `RenderPool`） | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM 与 TS 参考](docs/reference/wasm-typescript.md) |
| **浏览器 WebViewer** | `apps/webviewer/`（零框架入门阅读器） | `cd apps/webviewer && npm install && npm start` | [WASM 与 TS 参考](docs/reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios`（`RuPDF.xcframework`，SwiftPM + SwiftUI 示例） | 将解压后的 `rupdf-*-apple-xcframework` 添加为本地 Swift Package 依赖 | [Java、Android 与 iOS](docs/reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java`（`org.rupdf`、`org.rupdf.android` 4-ABI AAR） | 将 `rupdf-*-android.aar` 放入 `app/libs/` 或运行 `cd bindings/java && ./gradlew test` | [Java、Android 与 iOS](docs/reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp`（`RuPDF.csproj`，支持 Native AOT） | `dotnet add package RuPDF --source ./local-nupkgs` | [C、C++ 与 C# 参考](docs/reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp`（`rupdf.h`、纯头文件 `rupdf.hpp`） | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C、C++ 与 C# 参考](docs/reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ 常见问题

<details>
<summary><b>RuPDF 会链接任何 C 或 C++ 库吗？</b></summary>
<br>
核心引擎、CLI、MCP 服务器与 WebAssembly 构建均不编译也不链接任何 C 或 C++ 库。每次 CI 推送都会通过 <code>cargo deny</code> 强制校验（<code>deny.toml</code> 在桌面和 <code>wasm32-unknown-unknown</code> 目标上禁止 <code>cmake</code>、<code>bindgen</code> 和 <code>cc</code>，仅在 Linux 桌面版 <code>rupdf-viewer</code> 的 Wayland 窗口后端保留一处受限例外）。
</details>

<details>
<summary><b>能否通过 Cargo 特性或 <code>ruoffice</code> 精简依赖？</b></summary>
<br>
可以。顶层 <code>rupdf</code> Crate 提供七个可叠加特性（<code>pdf</code>、<code>ebooks</code>、<code>office</code>、<code>ocr</code>、<code>barcode</code>、<code>js</code>、<code>sevenz</code>），默认全部启用，并在 CI 中持续验证 <code>--no-default-features</code> 编译。若只需处理 Office 文档和模板而不需要 JS、OCR 或条码，可直接依赖轻量级 <code>ruoffice</code> Crate（可选 <code>pdf-export</code>）。它支持 DOCX、XLSX、PPTX、ODT、ODS、ODP、HWPX 及旧版 DOC/XLS/PPT。
</details>

<details>
<summary><b>RuPDF 与 MuPDF、PDFium 和 Poppler 相比表现如何？</b></summary>
<br>
在 572 份未见 GovDocs1 与 SafeDocs 网页 PDF（共 1,031 页）上，RuPDF 实现了 <code>0.21%</code> 的独立视觉异常率与 <code>98.9%</code> 的 MuPDF 一致率。这一表现与 PDFium 和 hayro 持平，优于 MuPDF 1.28.7（<code>0.42%</code>）和 Poppler（<code>1.55%</code>）。剔除进程启动时间后，RuPDF 在 12 本 &times; 100 页长书上排名第一（<code>21.2 s</code>，对比 MuPDF <code>21.5 s</code> 与 PDFium <code>23.8 s</code>）。在 40 份混合文档上耗时 <code>12.4 s</code>，与 MuPDF 和 PDFium 相差在 ~10% 以内。8 线程下比 MuPDF CLI 快 2.55&times;（<code>3.1 s</code> 对比 <code>7.9 s</code>），并在 3,000 份损坏 PDF 上取得 <code>0</code> 崩溃。完整数据与局限说明请见 <a href="docs/benchmarks/index.md">基准测试与验证</a>。
</details>

<details>
<summary><b>RuPDF 内置的 PDF/A 校验器足以用于具有法律效力的归档认证吗？</b></summary>
<br>
目前尚不能单独作为法律认证依据。RuPDF 校验器覆盖基础语法与核心 ISO 19005/14289 规则，包括 XMP 模式与属性、<code>pdfaid</code>、<code>Interpolate</code>、批注 <code>/F</code> 与 <code>/AP</code>、<code>/CIDSet</code>、传递函数、透明度以及 LZW 转 Flate 重编码。通过时仅报告<i>“RuPDF 内置检查未发现问题”</i>。对于具有法律效力的归档合规场景，请同时配合外部 <a href="https://verapdf.org/"><code>veraPDF</code></a> 校验。
</details>

<details>
<summary><b>RuPDF 如何保护服务器免受恶意 PDF 与不彻底脱敏的风险？</b></summary>
<br>
全部 20 个工作区 Crate 禁止 <code>unsafe</code> 代码，并强制执行 <code>Limits</code> 与协作式 <code>CancelToken</code> 配额。这些配额限制预分配图像像素与压缩比、嵌套 Form XObject 以及单页字符数，同时配合 CLI <code>--timeout &lt;secs&gt;</code> 和 <code>--strict-warnings</code>。在 16 份恶意 DoS 样本上，RuPDF 渲染峰值内存为 <code>532 MB</code>，而 PDFium 高达 <code>5.1 GB</code>。隐私脱敏方面，<code>rupdf redact</code> 清除了 <code>36/39</code> 处隐藏位置，支持 <code>--scrub-attachments</code>，并归一化弯/直引号与破折号。若零匹配或存在未检查附件，命令会返回退出码 <code>3</code>。
</details>

<details>
<summary><b>哪些平台和语言绑定提供预编译二进制文件？</b></summary>
<br>
每个 GitHub Release 均提供 Windows（<code>x64</code>、<code>x86</code>、<code>arm64</code>）、macOS（<code>arm64</code>、<code>x86_64</code>、<code>Universal2</code>）和 Linux（<code>x86_64</code>、<code>aarch64</code>、静态 <code>musl</code>、<code>i686</code>、<code>armv7</code>）的 CLI、MCP 与 Viewer 归档和安装包。发布包还包含 C/C++ 动态与静态 SDK、Python <code>cp39-abi3</code> wheel、4-ABI Android AAR 以及 Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package。多 RID .NET 8 NuGet 包、Java JAR 及多平台 JNI 原生库，以及面向 web/bundler/Node 的 <code>@rupdf/wasm</code> 归档构成了完整发布矩阵。
</details>

<details>
<summary><b>RuPDF 采用什么开源许可证？</b></summary>
<br>
RuPDF 采用 <b>GNU Affero General Public License v3.0 or later（<code>AGPL-3.0-or-later</code>）</b>，与其内置的 URW Base 35 字体保持一致（附带标准的 PostScript/PDF 嵌入例外）。所有第三方 Rust 依赖均通过 <code>deny.toml</code> 中的显式 SPDX 许可白名单审核，并完整记录在 <a href="THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a> 中。
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ 自行构建

需要 Rust `1.93+`（固定在 [`rust-toolchain.toml`](rust-toolchain.toml) 中的 `stable` 通道，Edition 2024）。构建 Rust 库、CLI、MCP 服务器或 WebAssembly 均无需任何 C/C++ 编译器。在 Linux 桌面上编译 `rupdf-viewer` 时，请先安装系统窗口头文件（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）。

```bash
# 安装多合一 CLI、GPU 桌面阅读器或沙箱化 MCP 服务器
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# 完整工作区验证：格式检查、clippy (-D warnings)、单元测试、许可/策略审计与文档生成
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>项目目录结构</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo 配置与别名
├── .github/
│   └── workflows/              # CI、1,017 份真实语料库、模糊测试与 27 任务发布流水线
├── apps/
│   └── webviewer/              # 零框架交互式浏览器 WebViewer（@rupdf/wasm + RenderPool）
├── assets/                     # Folded-Forge R 品牌矢量标志与品牌规范图
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + 纯头文件 C++20 RAII 封装 (`rupdf.hpp`)
│   ├── csharp/                 # 支持 Native AOT 的 .NET 8 C# 绑定 (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM 包 (`Package.swift`)、Swift 封装与 SwiftUI 示例
│   ├── java/                   # JVM 17+ JNI 绑定、4-ABI Android AAR 与 Jetpack Compose 示例
│   ├── python/                 # 纯 Rust `abi3-py39` PyO3 wheel (`rupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) 与 Web Worker `RenderPool`
├── crates/                     # 20 个 `#![forbid(unsafe_code)]` 纯 Rust 工作区 Crate
│   ├── barcode/                # 21 种纯 Rust 一维/二维条码编解码器 + 纠偏/去噪
│   ├── cli/                    # 43 条子命令多合一 `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # 流过滤器、15+ 种图像编解码、纯 Rust 密码学
│   ├── color/                  # ICC v2/v4 色彩管理、CMYK/专色分色、叠印
│   ├── core/                   # 几何、资源限制、取消令牌、归档、29+ 格式检测
│   ├── display/                # 格式无关 `Device`、`DisplayList`、`PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1、HarfRust 塑形、Adobe CMap、子集化
│   ├── js/                     # 带配额限制的沙箱化 JavaScript 引擎 (`boa_engine`)
│   ├── mcp/                    # 沙箱化 Model Context Protocol JSON-RPC 2.0 服务器（11 工具）
│   ├── ocr/                    # 纯 Rust `ocrs`/`rten` 与 Safetensors OCR + 版面/图表/键值对智能
│   ├── output/                 # 34 种非 PDF 写入器（位图、TIFF、打印、EPS、SVG、Office、RAG）
│   ├── parity/                 # 差分一致性、真实语料库、veraPDF 与线性化门禁
│   ├── pdf/                    # 独立 PDF 1.0-2.0 引擎、编辑器、脱敏、签名、PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`、电子书、Office、XPS/SVG/EPS/DjVu/OFD、XFA
│   ├── render/                 # 精确覆盖软件光栅化器、`Pixmap`、分带与瓦片
│   ├── ruoffice/               # 轻量纯 Rust Office 门面 (`OfficeDocument`、模板、PDF 导出)
│   ├── rupdf/                  # 统一 `Send + Sync` 总门面，支持 7 个模块化 Cargo 特性
│   ├── stext/                  # 结构化文本、阅读顺序、5 策略表格、三元组/模糊搜索
│   ├── viewer/                 # 跨平台 `wgpu` + `winit` + `AccessKit` 桌面阅读器
│   └── xtask/                  # 工作区验证与外部语料库自动化
├── docs/
│   ├── images/                 # 自适应深/浅色 Folded-Forge SVG 主页横幅
│   └── ...                     # 25 页 Read the Docs / Material for MkDocs 文档站与多语言 README
├── fuzz/                       # 13 个独立的 libFuzzer 模糊测试目标
├── packaging/                  # Windows WiX MSI、macOS Info.plist、Linux RPM/AppImage/Flatpak、Homebrew、Winget、Scoop
├── parity/                     # 固定 SHA-256 校验的外部一致性语料清单与样本
├── tools/                      # 差分对比辅助工具
├── .readthedocs.yaml           # Read the Docs v2 配置文件
├── Cargo.toml                  # 20-Crate 工作区清单与 forbid(unsafe_code) 规则
├── CONTRIBUTING.md             # 独立实现贡献规范与 PR 检查清单
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── THIRD_PARTY_NOTICES.md      # 完整第三方依赖、字体、CMap 与字形表声明
├── deny.toml                   # 零 C/C++ 构建策略与 SPDX 许可白名单
├── mkdocs.yml                  # Material for MkDocs 配置（https://rupdf.readthedocs.io/）
└── rust-toolchain.toml         # 固定稳定版 Rust 工具链与 rustfmt/clippy 组件
```

</details>

---

<a id="credits"></a>

## 📜 致谢与许可证

RuPDF 是一款独立实现。贡献者研读公开规范与成熟引擎，但不抄袭任何代码。完整贡献规范见 [`CONTRIBUTING.md`](CONTRIBUTING.md)，第三方 Crate、字体、CMap 与字形表归属声明见 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。完整用户与 API 文档托管于 **[https://rupdf.readthedocs.io/](https://rupdf.readthedocs.io/)**（源文件位于 [`docs/index.md`](docs/index.md)）。

- **[HarfRust](https://github.com/harfbuzz/harfrust)**、**[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** 与 **[fontique](https://github.com/linebender/parley)** 提供纯 Rust OpenType 塑形、字形轮廓解码与系统字体发现。
- **[html5ever](https://github.com/servo/html5ever)**、**[Taffy](https://github.com/DioxusLabs/taffy)** 与 **[comrak](https://github.com/kivikakk/comrak)** 提供 HTML5、CSS Flexbox/Grid 与 CommonMark 排版支持。
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** 提供纯 Rust 离线神经 OCR。**[wgpu](https://github.com/gfx-rs/wgpu)**、**[winit](https://github.com/rust-windowing/winit)** 与 **[AccessKit](https://github.com/AccessKit/accesskit)** 提供原生 GPU 视图与系统级无障碍读屏支持。
- **URW Base 35 Fonts**（`AGPL-3.0-or-later` 附带字体嵌入例外）以及 **Adobe CMap Resources &amp; Glyph List**（3-Clause BSD）。

本项目基于 **GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** 许可发布。全文请参阅 [`LICENSE`](LICENSE)。
