<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>言語：</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 高速。安全。純 Rust。

**RuPDF は PDF の閲覧・描画・編集・電子署名・墨消しを行う文書エンジンです。** Office 文書、電子書籍、ベクター図版、画像も 35+ 出力形式へ変換できます。C/C++ 依存ゼロの単一純 Rust エンジンでオフライン動作し、CLI、デスクトップビューア、ブラウザ WebViewer、MCP サーバー、6 言語バインディングを提供します。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="ドキュメント"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">ダウンロード</a> · <a href="#quickstart">クイックスタート</a> · <a href="#features">機能</a> · <a href="#independent-benchmarks">ベンチマーク</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">セキュリティ</a> · <a href="#build-it-yourself">ビルド</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.3 をダウンロード"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="ドキュメントを読む"></a>

</div>

---

> **ベータ版ステータス（`v0.1.0-beta.3`）：** 評価・描画・変換・テキスト抽出・検証可能なパイプラインに利用できます。法的効力のある PDF/A アーカイブ認証には外部の [`veraPDF`](https://verapdf.org/) を併用してください。[既知の制限](../reference/known-limits.md)、[トラブルシューティング](../guides/troubleshooting.md)、[`CHANGELOG.md`](../../CHANGELOG.md) も参照してください。ドキュメントは **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)**（ミラーは [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)）で公開しています。

<a id="download"></a><a id="install"></a>

## 📥 どのファイルをダウンロードすべきか？

検証済み **`v0.1.0-beta.3`** バイナリと `SHA256SUMS.txt` を **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** から入手してください（ベータ期間中は crates.io・PyPI・npm・NuGet・Maven Central 未公開）：

| 用途 | 選ぶファイル（`v0.1.0-beta.3`） | 次の手順 |
|---|---|---|
| **Windows デスクトップビューア** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | インストーラーを実行（`x86`・`arm64` も提供） |
| **Windows コマンドライン** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | インストール後、端末で `rupdf --version` を実行 |
| **macOS デスクトップビューア** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | `.dmg` を開き `RuPDF Viewer` を Applications へ配置 |
| **macOS コマンドライン** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | 展開して `rupdf` を `PATH` に配置 |
| **Linux（Debian / Ubuntu）** | `rupdf_0.1.0~beta.3_amd64.deb` | `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` を実行 |
| **Linux（Fedora / RHEL 9+）** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` を実行 |
| **旧 Linux / Alpine / コンテナ** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | 展開してそのまま実行（動的ライブラリ依存ゼロ） |
| **Python 3.9+（`pyrupdf`）** | OS 向け `pyrupdf-0.1.0b3-cp39-abi3-*.whl` | フォルダ内で `pip install --find-links . pyrupdf --pre`（`rupdf` は**不可**） |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | クラスパスへ追加（同梱 JNI を自動展開・キャッシュ） |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | `app/libs/` へ配置（4 ABI すべて同梱） |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | 展開してローカル Swift Package 依存に追加 |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | 展開し同梱 tarball へ `npm install` を実行 |

C/C++ SDK、Cargo フィーチャ、パッケージマネージャ設定は[インストールガイド](../getting-started/installation.md)を参照してください。

<a id="quickstart"></a>

## ⚡ 3 コマンド クイックスタート

```bash
# ページを 150 DPI の PNG へレンダリング
rupdf draw -r 150 -o page-%d.png report.pdf

# 読み順テキストまたは Markdown を抽出
rupdf draw -F txt -o report.txt report.pdf

# PII と埋め込み添付ファイルを完全墨消し（終了 0 の前に保存ファイルを再検証）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF に含まれる機能

| 分野 | ハイライト |
|---|---|
| 🖼️ **レンダリング & ビューア** | 純 Rust ソフトウェアラスタライザー、ICC v2/v4 カラーマネジメント、CMYK オーバープリント、600+ DPI バンドストリーミング（`rupdf raster`）、ネイティブ GPU デスクトップビューア（`rupdf-viewer`）、ゼロフレームワーク WebViewer（`apps/webviewer/`）。 |
| 🔄 **29+ 入力から 35+ 出力** | PDF 1.0–2.0・EPS・DOCX/XLSX/PPTX・ODT/ODS/ODP・旧 DOC/XLS/PPT・HWPX・EPUB・MOBI/AZW3・FB2・CHM・RTF・EML・HTML・Markdown・XPS・SVG・DjVu・OFD・コミック・15+ 画像コーデックに対応。`--preset <archive\|print\|web\|rag\|editable>` で PDF・EPS・SVG・画像・印刷ストリーム・Markdown・Office・EPUB へ出力。 |
| ✍️ **編集・フォーム・署名** | 不変スナップショット編集、AcroForm、CSV/JSON `multifill`、XFDF/FDF、着脱可能スタンプ・Bates 番号、PDF/A（`1b`–`4f`）、PDF/UA、PDF/X、Factur-X/ZUGFeRD 電子請求書、SHA-256 PAdES / Ed25519 署名。 |
| 🔍 **テキスト・表・OCR・RAG** | ページ別読み順テキスト抽出（`--order <auto\|stream\|layout\|visual\|tags>`）、5 戦略表検出、見出し階層付き RAG チャンク（`rupdf chunks`）、トライグラム & ファジー検索、オフライン純 Rust OCR（`ocrs`/`rten`）、21 種バーコード。 |
| 🔐 **真の墨消し & セキュリティ** | コンテンツストリーム・画素・リンク先・ストリームフォーム・OCG・ページラベル・JPEG メタデータを除去し、保存後の再オープン検査を強制。全クレート `#![forbid(unsafe_code)]`、`--timeout`、`--strict-warnings`。 |
| 🧩 **モジュールクレート・MCP・SDK** | 統一 `rupdf` クレート（7 加算 Cargo 機能）、軽量 `ruoffice` クレート、43 サブコマンド CLI、11 ツールサンドボックス MCP（`rupdf-mcp`）、C11・C++20・.NET 8・Python（`pyrupdf`）・Java/Android・iOS/Swift・`@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 独立ベンチマーク（`v0.1.0-beta.2`、2026 年 12 月 30 日）

独立監査が 2026 年 12 月 30 日に公開済み **`v0.1.0-beta.2`** バイナリを計測しました（AMD Ryzen 7 6800H、Ubuntu 26.04/WSL、150 DPI 非圧縮、注記ない限り 1 スレッド）。信頼区間・正確性表・CI ゲートは[ベンチマークと検証](../benchmarks/index.md)を、留意点は[既知の制限](../reference/known-limits.md)をご覧ください。

| ベンチマーク | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | 備考 & `v0.1.0-beta.3` 更新 |
|---|---|---|---|---|
| **長編書籍 12 冊**（1,200 ページ、純処理） | **`19.8 s`** | `23.4 s` | `23.2 s` | 合計最速（`beta.1` `22.4 s`、hayro `34.4 s`）。冊単位では MuPDF とほぼ同率（比 `0.98`） |
| **混在 40 ファイル（純処理）**（&le;8 頁、常駐） | `9.65 s` | `10.17 s` | **`9.08 s`** | `beta.1`（`10.94 s`）より `12%` 高速。上位 3 エンジンは統計的に同率 |
| **混在 40 ファイル（1 起動/件）**（CLI） | **`9.90 s`** | `10.36 s` | `11.49 s` | ファイル別比は PDFium に対し `0.77`、MuPDF に対し `1.05` |
| **マルチスレッド**（300 頁、8 スレッド、CLI のみ） | **`2.69 s`** | `8.51 s` | シングルスレッド | 1 スレッド `7.29 s` vs MuPDF `10.2 s`。MuPDF C ライブラリはページ並列化可能 |
| **起動時間**（白紙 / 標準 PDF フォント） | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3` でその他未埋込フォントの初回ディスクスキャン遅延を解消（`T-06`） |
| **Web テキスト抽出**（254 件、単語 / 順序込み） | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | 10 ツール中最高の単語再現率（`beta.2` 改修の指針集）。`beta.3` で読み順改善（`T-11`） |
| **破損 PDF**（新規ランダム破損 5,200 件） | **`0` クラッシュ / `0` ハング**（`4,521` 読込） | `0` クラッシュ（`2` 件 &gt;15 s） | `0` クラッシュ（`4` 件 &gt;15 s） | Poppler `3` 墜落、hayro `1,001` 墜落。RuPDF 単独読込の `36%` は警告付き白紙描画 |
| **視覚正確性**（新規 711 件 / 既知 572 件） | `1.59%` / `0.42%` *（CMYK 回帰）* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | `beta.2` 新規 15 件はすべて淡色 CMYK 色味由来（`beta.1` は `0`）。`beta.3` で修正（`T-02`） |
| **PDF/A & PDF/UA**（全 `veraPDF` コーパス） | `965/1,333` PDF/A（`72%`）、`79/240` PDF/UA | — | — | PDF/A 誤検知 `8%`。`beta.3` で変換自己検査・`/AP` フォント検証・主要規則を追加（`T-04`, `T-05`） |
| **電子署名 & 墨消し** | **`21/21`** 署名、旧検証 `34/39` 除去 | — | — | `pyHanko 0.38.2` と一致。`beta.3` で新規 3 件の静黙漏れを塞ぎ（`T-03`）平面記号上限を 100 万へ拡張（`T-01`） |

---

<a id="cli-and-sdks"></a>

## 💻 クイックコード例

### Rust（`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93）

ベータ期間中は crates.io 未公開のため、固定した Git リリースタグを指定してください：

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# 最小 PDF 専用ビルド：
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# 軽量 Office 専用クレート（JS・OCR・バーコード依存なし）：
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

公式パッケージ名は **`pyrupdf`** です（PyPI 上の無関係な別プロジェクト `rupdf` ではありません）。ダウンロードした wheel のフォルダ内で `pip install --find-links . pyrupdf --pre` を実行してください：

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

### 全言語バインディング & 移行ガイド

| エコシステム | クイックスタート | ドキュメント |
|---|---|---|
| **Python 3.9+**（`pyrupdf`） | `pip install --find-links . pyrupdf --pre` | [Python リファレンス](../reference/python.md) · [PyMuPDF から移行](../migration/from-pymupdf.md) |
| **WASM / TS & WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM & TS リファレンス](../reference/wasm-typescript.md) |
| **C11 & C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C・C++・C# リファレンス](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C・C++・C# リファレンス](../reference/c-cpp-csharp.md) |
| **Java・Android・iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java・Android・iOS](../reference/java-android.md) |
| **他ツールからの移行** | CLI & API 対照表 | [MuPDF から移行](../migration/from-mupdf.md) · [PDFium / Poppler / qpdf から移行](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 セキュリティ & 安全性

- **100% 安全な Rust エンジン。** 全 20 ワークスペースクレートで `#![forbid(unsafe_code)]` を強制し、`cargo deny` がコアエンジン・CLI・MCP・WebAssembly での `cc`・`cmake`・`bindgen` を禁止します。
- **有界リソース & 厳密警告。** 厳格な `Limits`、平面（`1,000,000`）およびネスト（`4,096`）Form XObject 上限、`--timeout <secs>`、`--max-form-expansions`、`--strict-warnings` が敵対的入力からサーバーを守ります。
- **検証付き墨消し & 非公開報告。** `rupdf redact` はコンテンツストリーム・画素・リンク先・ストリームフォーム・OCG 名・ページラベル・JPEG コメントおよび任意の `--scrub-attachments` を除去し、終了 `0` の前に保存ファイルを再検査します。脆弱性は [`SECURITY.md`](../../SECURITY.md) から非公開報告し、[セキュリティモデル](../reference/security-and-safety.md)も参照してください。

---

<a id="build-it-yourself"></a>

## ⚙️ ソースからビルド

Rust `1.93+`（[`rust-toolchain.toml`](../../rust-toolchain.toml) で `stable` 指定、Edition 2024）が必要です。コアライブラリ・CLI・MCP・WebAssembly に C/C++ コンパイラは不要です。Linux デスクトップで `rupdf-viewer` をビルドする場合のみシステムウィンドウヘッダー（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）を導入してください。

```bash
cargo install --path crates/cli     # マルチコール rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU デスクトップビューア
cargo install --path crates/mcp     # サンドボックス MCP サーバー
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 ドキュメント・クレジット・ライセンス

- **ドキュメント：** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**（Read the Docs ミラー **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**、ソースは [`docs/index.md`](../index.md)）。
- **プロジェクト方針：** [`CHANGELOG.md`](../../CHANGELOG.md)、[`CONTRIBUTING.md`](../../CONTRIBUTING.md)、[`SECURITY.md`](../../SECURITY.md)、[`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)。
- **主要オープンソース依存関係：** [HarfRust](https://github.com/harfbuzz/harfrust)、[read-fonts & skrifa](https://github.com/googlefonts/fontations)、[fontique](https://github.com/linebender/parley)、[html5ever](https://github.com/servo/html5ever)、[Taffy](https://github.com/DioxusLabs/taffy)、[comrak](https://github.com/kivikakk/comrak)、[ocrs & rten](https://github.com/robertknight/ocrs)、[wgpu](https://github.com/gfx-rs/wgpu)、[winit](https://github.com/rust-windowing/winit)、[AccessKit](https://github.com/AccessKit/accesskit)、URW Base 35 Fonts（フォント例外付き `AGPL-3.0-or-later`）、Adobe CMap Resources & Glyph List（3-Clause BSD）。

**GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** の下で提供されます。全文は [`LICENSE`](../../LICENSE) を参照してください。
