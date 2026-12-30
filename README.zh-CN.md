<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="docs/images/banner-light.svg">
  <img alt="RuPDF" src="docs/images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>语言：</strong> <a href="README.md">English</a> | <a href="docs/ar/README.md">العربية</a> | <a href="docs/pt-BR/README.md">Português (Brasil)</a> | <a href="README.zh-CN.md">简体中文</a> | <a href="docs/zh-TW/README.md">繁體中文</a> | <a href="docs/ja-JP/README.md">日本語</a> | <a href="docs/ko-KR/README.md">한국어</a> | <a href="docs/tr/README.md">Türkçe</a> | <a href="docs/ru/README.md">Русский</a> | <a href="docs/vi-VN/README.md">Tiếng Việt</a> | <a href="docs/th/README.md">ไทย</a> | <a href="docs/de-DE/README.md">Deutsch</a> | <a href="docs/es/README.md">Español</a> | <a href="docs/uk-UA/README.md">Українська</a> | <a href="docs/pl/README.md">Polski</a> | <a href="docs/bn/README.md">বাংলা</a> | <a href="docs/it-IT/README.md">Italiano</a> | <a href="docs/fr-FR/README.md">Français</a></p>

### 极速。安全。纯 Rust。

**RuPDF 用于读取、渲染、编辑、签名与脱敏 PDF 文件。** 它也能将 Office 套件、电子书、矢量图形和图像转换为 35+ 种输出格式。全部功能在单一纯 Rust 引擎内离线运行，零 C/C++ 依赖，覆盖 CLI、桌面阅读器、浏览器 WebViewer、MCP 服务器及六大语言绑定。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="docs/getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="在线文档"></a>
<a href="LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">下载安装</a> · <a href="#quickstart">快速上手</a> · <a href="#features">核心功能</a> · <a href="#independent-benchmarks">基准测试</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">安全性</a> · <a href="#build-it-yourself">自行构建</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="下载 v0.1.0-beta.3"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="阅读文档"></a>

</div>

---

> **Beta 状态（`v0.1.0-beta.3`）：** 适用于评估试用、页面渲染、格式转换、文本提取及可校验流水线。对于具法律效力的 PDF/A 归档认证，请同时运行外部 [`veraPDF`](https://verapdf.org/)。详情请参阅[已知限制](docs/reference/known-limits.md)、[故障排查](docs/guides/troubleshooting.md)与 [`CHANGELOG.md`](CHANGELOG.md)。在线文档托管于 **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)**（镜像位于 [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)）。

<a id="download"></a><a id="install"></a>

## 📥 应该下载哪个文件？

请从 **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** 获取经校验的 **`v0.1.0-beta.3`** 二进制文件与 `SHA256SUMS.txt`（Beta 阶段 crates.io、PyPI、npm、NuGet 与 Maven Central 尚未正式上线）：

| 使用目标 | 选择此文件（`v0.1.0-beta.3`） | 后续步骤 |
|---|---|---|
| **Windows 桌面阅读器** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | 运行安装包（同样提供 `x86` 与 `arm64`） |
| **Windows 命令行** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | 运行安装包，打开终端执行 `rupdf --version` |
| **macOS 桌面阅读器** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | 打开 `.dmg`，将 `RuPDF Viewer` 拖入应用程序 |
| **macOS 命令行** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | 解压并将 `rupdf` 加入 `PATH` |
| **Linux（Debian / Ubuntu）** | `rupdf_0.1.0~beta.3_amd64.deb` | 运行 `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` |
| **Linux（Fedora / RHEL 9+）** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | 运行 `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` |
| **旧版 Linux / Alpine / 容器** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | 解压即可直接运行（零动态库依赖） |
| **Python 3.9+（`pyrupdf`）** | 对应系统的 `pyrupdf-0.1.0b3-cp39-abi3-*.whl` | 在该目录运行 `pip install --find-links . pyrupdf --pre`（请**勿**安装 `rupdf`） |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | 运行 `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | 加入 classpath（自动解包并缓存内置 JNI 库） |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | 放入 `app/libs/`（内置全部 4 个 ABI） |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | 解压并作为本地 Swift Package 依赖引入 |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | 解压并对内置 tarball 运行 `npm install` |

C/C++ SDK、Cargo 特性裁剪与包管理器清单模板详见完整[安装指南](docs/getting-started/installation.md)。

<a id="quickstart"></a>

## ⚡ 三条命令快速上手

```bash
# 以 150 DPI 将页面渲染为 PNG
rupdf draw -r 150 -o page-%d.png report.pdf

# 按阅读顺序提取纯文本或 Markdown
rupdf draw -F txt -o report.txt report.pdf

# 永久脱敏 PII 并清除内嵌附件（退出码 0 前自动二次扫描验证）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF 核心能力

| 领域 | 亮点 |
|---|---|
| 🖼️ **渲染与阅读** | 纯 Rust 软件光栅化器、ICC v2/v4 色彩管理、CMYK 叠印、600+ DPI 分带流式输出（`rupdf raster`）、原生 GPU 桌面阅读器（`rupdf-viewer`）及零框架浏览器 WebViewer（`apps/webviewer/`）。 |
| 🔄 **29+ 输入转 35+ 输出** | 支持 PDF 1.0–2.0、EPS、DOCX/XLSX/PPTX、ODT/ODS/ODP、旧版 DOC/XLS/PPT、HWPX、EPUB、MOBI/AZW3、FB2、CHM、RTF、EML、HTML、Markdown、XPS、SVG、DjVu、OFD、漫画及 15+ 图像编解码。一键预设 `--preset <archive\|print\|web\|rag\|editable>` 导出 PDF、EPS、SVG、图像、打印流、Markdown、Office 或 EPUB。 |
| ✍️ **编辑、表单与签名** | 不可变快照编辑、AcroForm 表单、CSV/JSON `multifill` 批量填充、XFDF/FDF、可移除印章与 Bates 编号、PDF/A（`1b`–`4f`）、PDF/UA、PDF/X、Factur-X/ZUGFeRD 发票及 SHA-256 PAdES / Ed25519 签名。 |
| 🔍 **文本、表格、OCR 与 RAG** | 按页阅读顺序提取（`--order <auto\|stream\|layout\|visual\|tags>`）、5 策略表格识别、标题感知 RAG 分块（`rupdf chunks`）、三元组与模糊搜索、离线纯 Rust OCR（`ocrs`/`rten`）及 21 种条码制式。 |
| 🔐 **真正脱敏与安全加固** | 清除内容流、光栅像素、链接目标、流式表单、OCG 图层名、页码标签与 JPEG 元数据，并强制执行保存后重开验证。全工作区 `#![forbid(unsafe_code)]`、`--timeout` 与 `--strict-warnings`。 |
| 🧩 **模块化 Crate、MCP 与 SDK** | 统一 `rupdf` Crate（7 个可叠加 Cargo 特性）、轻量 `ruoffice` Office Crate、43 子命令 CLI、11 工具沙箱化 MCP 服务器（`rupdf-mcp`），及 C11、C++20、.NET 8、Python（`pyrupdf`）、Java/Android、iOS/Swift 与 `@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 独立基准测试（`v0.1.0-beta.2`，2026 年 12 月 30 日）

独立审计于 2026 年 12 月 30 日评测了已发布的 **`v0.1.0-beta.2`** 二进制文件（AMD Ryzen 7 6800H，Ubuntu 26.04/WSL，150 DPI 未压缩输出，未注明处均为单线程）。置信区间、准确度表与 CI 门禁见[基准测试与验证](docs/benchmarks/index.md)，完整边界说明见[已知限制](docs/reference/known-limits.md)。

| 基准项目 | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | 说明与 `v0.1.0-beta.3` 更新 |
|---|---|---|---|---|
| **12 本长书**（1,200 页，仅正文） | **`19.8 s`** | `23.4 s` | `23.2 s` | 总耗时最快（`beta.1` `22.4 s`，hayro `34.4 s`）。逐本耗时与 MuPDF 基本持平（比值 `0.98`） |
| **40 份混合文件（仅正文）**（&le;8 页，常驻） | `9.65 s` | `10.17 s` | **`9.08 s`** | 比 `beta.1`（`10.94 s`）快 `12%`。前三名在统计上基本持平 |
| **40 份混合文件（每文件启动）**（CLI 脚本） | **`9.90 s`** | `10.36 s` | `11.49 s` | 单文件比值相对 PDFium 为 `0.77`，相对 MuPDF 为 `1.05` |
| **多线程**（300 页，8 线程，仅比 CLI） | **`2.69 s`** | `8.51 s` | 单线程 | 单线程 `7.29 s` 对比 MuPDF `10.2 s`。MuPDF C 库调用方可自行按页并行 |
| **启动耗时**（空白页 / 标准 PDF 字体） | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3` 消除其他缺失系统字体的冷启动全盘扫描卡顿（`T-06`） |
| **网页文本召回**（254 份，词数 / 含顺序） | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | 10 款工具中词召回最高（该集曾指导 `beta.2` 修复）。`beta.3` 优化阅读顺序（`T-11`） |
| **损坏 PDF**（5,200 份新损坏文件） | **`0` 崩溃 / `0` 卡死**（打开 `4,521`） | `0` 崩溃（`2` 份 &gt;15 s） | `0` 崩溃（`4` 份 &gt;15 s） | Poppler `3` 次崩溃，hayro `1,001` 次崩溃。仅 RuPDF 打开的文件中有 `36%` 呈空白并附警告 |
| **视觉准确度**（711 新文件 / 572 已知文件） | `1.59%` / `0.42%` *（CMYK 退化）* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | `beta.2` 新文件全部 15 处异常均源于浅色 CMYK 色阶（`beta.1` 为 `0`）。已在 `beta.3` 修复（`T-02`） |
| **PDF/A & PDF/UA**（完整 `veraPDF` 语料） | `965/1,333` PDF/A（`72%`），`79/240` PDF/UA | — | — | PDF/A 误报率 `8%`。`beta.3` 新增转换自检、`/AP` 字体检查与高频规则（`T-04`、`T-05`） |
| **签名与脱敏** | **`21/21`** 签名，旧用例清除 `34/39` | — | — | 与 `pyHanko 0.38.2` 一致。`beta.3` 关闭 3 处新测静默泄漏（`T-03`）并将平面绘图上限提至 100 万（`T-01`） |

---

<a id="cli-and-sdks"></a>

## 💻 快速代码示例

### Rust（`rupdf` 与 `ruoffice`，Edition 2024，MSRV 1.93）

Beta 期间 Crate 尚未发布至 crates.io，请通过固定 Git 标签引入依赖：

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# 精简纯 PDF 构建：
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# 轻量纯 Office Crate（不含 JS、OCR 与条码依赖）：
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

### Python（`pyrupdf`）

官方包名为 **`pyrupdf`**（不是 PyPI 上无关项目的 `rupdf`）。在下载 wheel 所在目录运行 `pip install --find-links . pyrupdf --pre` 安装：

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

### 全部语言绑定与迁移指南

| 生态 | 快速开始 | 文档 |
|---|---|---|
| **Python 3.9+**（`pyrupdf`） | `pip install --find-links . pyrupdf --pre` | [Python 参考](docs/reference/python.md) · [从 PyMuPDF 迁移](docs/migration/from-pymupdf.md) |
| **WASM / TS 与 WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM 与 TS 参考](docs/reference/wasm-typescript.md) |
| **C11 与 C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C、C++ 与 C# 参考](docs/reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C、C++ 与 C# 参考](docs/reference/c-cpp-csharp.md) |
| **Java、Android 与 iOS** | `rupdf-java-0.1.0-beta.3.jar`、`rupdf-v0.1.0-beta.3-android.aar`、`RuPDF.xcframework` | [Java、Android 与 iOS](docs/reference/java-android.md) |
| **从其他工具迁移** | 并排 CLI 与 API 对照表 | [从 MuPDF 迁移](docs/migration/from-mupdf.md) · [从 PDFium / Poppler / qpdf 迁移](docs/migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 安全性与可靠性

- **100% 安全 Rust 引擎。** 全部 20 个工作区 Crate 强制 `#![forbid(unsafe_code)]`，并通过 `cargo deny` 在核心引擎、CLI、MCP 及 WebAssembly 目标中禁用 `cc`、`cmake` 与 `bindgen`。
- **有界资源与严格警告。** 硬性 `Limits`、平面（`1,000,000`）与嵌套（`4,096`）Form XObject 上限、`--timeout <secs>`、`--max-form-expansions` 与 `--strict-warnings` 共同防护恶意文档。
- **验证式脱敏与私密漏洞报告。** `rupdf redact` 清除内容流、像素、链接目标、流式表单值、OCG 名称、页码标签、JPEG 注释及可选 `--scrub-attachments`，并在退出码 `0` 前重新打开扫描输出文件。请通过 [`SECURITY.md`](SECURITY.md) 私密上报安全漏洞，并参阅[安全与可靠性模型](docs/reference/security-and-safety.md)。

---

<a id="build-it-yourself"></a>

## ⚙️ 从源码构建

需要 Rust `1.93+`（固定在 [`rust-toolchain.toml`](rust-toolchain.toml) 中的 `stable` 通道，Edition 2024），核心库、CLI、MCP 与 WebAssembly 均无需 C/C++ 编译器。在 Linux 桌面上编译 `rupdf-viewer` 时请安装系统窗口头文件（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）。

```bash
cargo install --path crates/cli     # 多合一 rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU 桌面阅读器
cargo install --path crates/mcp     # 沙箱化 MCP 服务器
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 文档、致谢与许可证

- **在线文档：** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**（Read the Docs 镜像位于 **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**，源文件在 [`docs/index.md`](docs/index.md)）。
- **项目治理：** [`CHANGELOG.md`](CHANGELOG.md)、[`CONTRIBUTING.md`](CONTRIBUTING.md)、[`SECURITY.md`](SECURITY.md) 与 [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)。
- **核心开源依赖：** [HarfRust](https://github.com/harfbuzz/harfrust)、[read-fonts & skrifa](https://github.com/googlefonts/fontations)、[fontique](https://github.com/linebender/parley)、[html5ever](https://github.com/servo/html5ever)、[Taffy](https://github.com/DioxusLabs/taffy)、[comrak](https://github.com/kivikakk/comrak)、[ocrs & rten](https://github.com/robertknight/ocrs)、[wgpu](https://github.com/gfx-rs/wgpu)、[winit](https://github.com/rust-windowing/winit)、[AccessKit](https://github.com/AccessKit/accesskit)、URW Base 35 Fonts（`AGPL-3.0-or-later` 附字体例外）与 Adobe CMap Resources & Glyph List（3-Clause BSD）。

基于 **GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** 许可发布。全文见 [`LICENSE`](LICENSE)。
