<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>言語：</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 高速。安全。純 Rust。

C/C++ エンジン依存ゼロの純 Rust でゼロから構築された、独立実装かつ 100% メモリ安全（`#![forbid(unsafe_code)]`）なマルチフォーマット文書エンジンです。モジュール化された `rupdf` と `ruoffice` クレートを通じて、PDF・Office・電子書籍・EPS・SVG・OCR・バーコード・墨消し・電子署名・RAG に対応します。43 サブコマンドの CLI、ネイティブ GPU デスクトップビューア、ブラウザ WebViewer、サンドボックス化 MCP サーバー、および 6 言語のネイティブバインディングを同梱しています。

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="ドキュメント"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">開発の背景</a> · <a href="#overview">概要</a> · <a href="#independent-benchmarks">ベンチマーク</a> · <a href="#download">ダウンロード</a> · <a href="#the-tour">機能ツアー</a> · <a href="#security-and-safety">セキュリティ</a> · <a href="#cli-and-sdks">CLI &amp; SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">ビルド</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.2 をダウンロード"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="ドキュメントを読む"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 開発の背景

信頼できない PDF、Office 文書、フォント、埋め込み画像は、現代のソフトウェアにおいて最もリスクの高いパーサー攻撃面のひとつです。にもかかわらず、多くの文書処理パイプラインは今なお数十年前の C/C++ レンダリングライブラリと別個の Office 変換・OCR ランタイムをつぎはぎして運用しています。見た目だけ黒塗りする脆弱な墨消しや、マルチコアサーバーと WebAssembly に合わないスレッド単位のコンテキストロックも課題のままです。

**RuPDF** は白紙からの設計を選びました。すべてのパーサー、画像コーデック、ICC カラーパイプライン、OpenType シェーパー、ソフトウェアラスタライザー、Office/電子書籍レイアウトエンジン、バーコードコーデック、OCR ランタイム、暗号署名モジュールを、`#![forbid(unsafe_code)]` を強制した単一の純 Rust ワークスペースに統合しました。エンジンは C/C++ 依存ゼロで、`Send + Sync` な不変ドキュメントスナップショットを提供します。単一のエンジンで、43 サブコマンドのマルチコール CLI、ネイティブ GPU デスクトップビューア、ブラウザ WebViewer、サンドボックス化 MCP サーバー、モジュール式 Rust クレート（`rupdf`・`ruoffice`）、および 6 言語のネイティブバインディングを駆動します。

> **ベータ版ステータス（`v0.1.0-beta.2`）：** RuPDF のレンダラー、破損ファイル復旧、墨消しエンジン、電子署名検証は、2026 年 12 月 28–29 日に MuPDF・PDFium・Poppler・Xpdf・hayro・Ghostscript・pdf.js・PDFBox・PyMuPDF・qpdf・pyHanko と独立監査で比較検証済みです。公開 API と PDF/A 適合性検査は現在も成熟途上であり、crates.io・PyPI（`pyrupdf`）・npm・NuGet への公開はまだ行っていません。法的効力のある PDF/A アーカイブ認証には、外部の [`veraPDF`](https://verapdf.org/) を併用してください。

---

<a id="overview"></a>

## 🚀 概要

RuPDF は、固定レイアウト文書、リフロー型電子書籍、現行およびレガシー Office 文書、ベクターグラフィックス、ラスター画像を単一のスレッドセーフな純 Rust パイプラインで統一的に処理します。C/C++ ビルドツールチェーン不要・サイレントなネットワーク通信ゼロで、すべてオフライン動作します。

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++ 級の安全な高速性</h3><p>572 PDF で単独視覚異常率 <b>0.21%</b>（PDFium・hayro と同率）、5,000 件の破損ファイルで <b>0 クラッシュ</b>を記録。1,200 ページの長編書籍で MuPDF・PDFium と並び（純処理 <code>27.7 s</code>）、8 スレッドで MuPDF CLI より <b>~2.5&times; 高速</b>です。</p></td>
<td width="33%" valign="top"><h3>🔐 セキュリティと真の墨消し</h3><p>全ワークスペースで <code>#![forbid(unsafe_code)]</code> と C/C++ エンジン排除を徹底。解釈時 <code>Limits</code>/<code>--timeout</code> 上限、標準モードで <b>36/39</b> 箇所を除去（<code>beta.2</code> で <code>/AF</code> 除去と保存後スキャンを追加）、<b>16/16</b> 件の署名改ざん攻撃を検出。</p></td>
<td width="33%" valign="top"><h3>🖥️ 1 つのエンジンをどこでも</h3><p><b>29+</b> 入力から <b>35+</b> 出力（PDF・Office・EPS・電子書籍・OCR・21 種バーコード）、モジュール式 <code>rupdf</code> &amp; 軽量 <code>ruoffice</code> クレート、43 サブコマンド CLI、GPU ビューア、WebViewer、MCP、6 種のネイティブ SDK。</p></td>
</tr>
</table>

### ✨ RuPDF に含まれる機能

| 分野 | ハイライト |
| :--- | :--- |
| 🖼️ **レンダリング &amp; ビューア** | 正確な面積カバレッジ方式のソフトウェアラスタライザー、ICC v2/v4 カラーマネジメント、CMYK・特色オーバープリント、600+ DPI バンドストリーミング（`rupdf raster`）、ネイティブ `wgpu` + `winit` + `AccessKit` GPU デスクトップビューア（`rupdf-viewer`）、スターター WebViewer（`apps/webviewer/`）。 |
| 🔄 **ユニバーサル変換** | **29+ 入力フォーマット**（PDF 1.0–2.0、EPS、DOCX/XLSX/PPTX、ODT/ODS/ODP、旧 DOC/XLS/PPT、HWPX、EPUB、MOBI/AZW3、FB2、CHM、RTF、EML、HTML/XHTML、Markdown、XPS、SVG、DjVu、OFD、コミックアーカイブ、15+ 画像コーデック）を **35+ 出力** へ変換。ワンフラグのプリセット（`--preset archive\|print\|web\|rag\|editable`）対応。 |
| ✍️ **編集・電子署名・墨消し** | 不変スナップショット `Edit`/`History`、AcroForm &amp; XFDF/FDF/`multifill` 一括入力、着脱可能なスタンプ &amp; Bates 番号、PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）&amp; Ed25519 署名、Factur-X/ZUGFeRD 電子請求書、`--scrub-attachments` 対応のコンテンツストリーム完全墨消し。 |
| 🔍 **テキスト・表抽出 &amp; RAG** | 読み順およびコンテンツストリーム順（`--order stream`）テキスト抽出、5 戦略スコアリング表検出、見出し階層付き RAG チャンク分割（`rupdf chunks`、`tsv`/`hocr`/`alto`/`exact-html` 含む）、トライグラム &amp; OCR ファジー検索、MathML/グラフ/キーバリュー抽出（`rupdf intel`）。 |
| 🏷️ **OCR &amp; 21 種バーコード** | 純 Rust オフラインニューラル（`ocrs`/`rten` &amp; Safetensors）選択的 OCR による検索可能 `ocr.pdf` 生成、および傾斜・ノイズ耐性フォールバック付きの全 21 種 ISO/IEC・SMPTE 1D/2D バーコードエンコード/デコード。 |
| 🧩 **モジュール式クレート &amp; SDK** | `rupdf` の 7 つの加算的 Cargo フィーチャ + 軽量 `ruoffice` クレート、43 サブコマンドのマルチコール CLI、11 ツールのサンドボックス化 MCP サーバー（`rupdf-mcp`）、さらに C11・C++20・.NET 8・Python（`pyrupdf` `abi3-py39`）・Java・Android 4-ABI AAR・Apple iOS/macOS XCFramework・`@rupdf/wasm`。 |

---

<a id="independent-benchmarks"></a>

## 📊 独立ベンチマーク

独立監査は 2026 年 12 月 29 日に `v0.1.0-beta.1` リリースバイナリを計測しました（AMD Ryzen 7 6800H、Ubuntu 26.04/WSL、150 DPI 非圧縮出力、3 回計測の中央値、長編書籍は 2 回計測）。下表には**純処理時間**（起動時間除外）と**ファイル毎のプロセス起動込み**の両方を掲載しています。これらのファイルは 12 月 28 日時点では未知であり、その後の監査知見が `v0.1.0-beta.2` の修正に活かされたため、今後のリリースは別途確保した新規コーパスで評価します。信頼区間、留意点、CI ゲートは[ベンチマークと検証](../benchmarks/index.md)をご覧ください。

| ベンチマーク | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | その他のエンジン |
|---|---|---|---|---|
| **視覚的正確性**（GovDocs1 + SafeDocs PDF 572 件・1,031 ページ、単独異常率、低いほど優秀） | **`0.21%`**（2/952 ページ、MuPDF 一致率 **98.9%**） | `0.41%`（4/965 ページ） | `0.21%`（2/967 ページ） | Xpdf `0.00%`、hayro `0.21%`、Poppler `1.54%`（15/973 ページ） |
| **長編書籍**（12 冊 &times; 100 ページ = 1,200 ページ、純処理のみ） | `27.7 s`（同率） | `27.8 s` | `28.1 s` | hayro `39.8 s`、Poppler `50.3 s`、Xpdf `57.9 s` |
| **混在ファイル（純処理）**（40 ファイル &le;8 ページ、起動時間除外） | `11.7 s`（MuPDF 比 `1.13x`、PDFium 比 `1.04x`） | `11.0 s` | **`10.7 s`** | hayro `13.3 s`、Xpdf `17.7 s`、Poppler `19.8 s` |
| **混在ファイル（1 起動/件）**（40 ファイル &le;8 ページ、起動時間込み） | `12.0 s`（MuPDF 比 `1.13x`、PDFium 比 `0.82x`） | **`11.2 s`** | `13.4 s` | hayro `13.4 s`、Xpdf `19.2 s`、Poppler `21.7 s` |
| **起動時間**（白紙ページ / 未埋込フォントスキャン） | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**、Poppler `21 ms` / `48 ms`、Xpdf `37 ms` / `38 ms` |
| **マルチスレッド**（8 スレッド、300 ページ、3 回中央値、CLI のみ比較） | **`3.7 s`**（MuPDF CLI より **~2.5&times; 高速**） | `9.0 s` | シングルスレッド | 1 スレッド `9.6 s` vs MuPDF CLI `13.0 s`（MuPDF ライブラリ利用時はページ並列化可能） |
| **破損 PDF**（ランダム破損ファイル 5,000 件） | **`0` クラッシュ / `0` ハング**（`4,330` 件読込、`670` 件安全拒否） | `0` クラッシュ（`2,919` 件読込） | `0` クラッシュ（`2,892` 件読込、`1` 件 &gt;15 s） | Poppler `1` クラッシュ（`2` 件 &gt;15 s）、hayro `986` クラッシュ。RuPDF のみ開いた 260 件中 37% は警告付きで白紙描画 |
| **敵対的 DoS 描画ピークメモリ**（16 件の敵対的ファイル） | **`532 MB`** | — | `5.1 GB` | 40 件通常時の典型メモリ：RuPDF `31 MB` vs MuPDF/PDFium `24 MB`、Xpdf `20 MB` |
| **墨消しの網羅性**（39 箇所の秘匿箇所、標準モード） | **`36 / 39`** 除去 *（`--scrub-attachments` なし）* | — | — | PyMuPDF 標準 `19 / 39`、追加クリーンアップ `25 / 39`。`beta.2` で `/AF` 除去修正と保存後検証を追加 |
| **署名改ざん検出**（16 種の偽造・改ざん攻撃） | **`16 / 16`** 検出 | — | — | `pyHanko 0.38.2` と同率（`21/21` 正常 + 改ざん） |

---

<a id="download"></a><a id="install"></a>

## 📥 ダウンロード &amp; インストール

GitHub Actions 自動ビルド（[`release.yml`](../../.github/workflows/release.yml)）により、クリーンな Debian 12・Node 22・JVM 17・Python コンシューマースモークテストを通過した **`v0.1.0-beta.2`** の検証済み成果物と `SHA256SUMS.txt` が **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** で公開されています：

| プラットフォーム / ターゲット | パッケージ形式（`v0.1.0-beta.2`） | 備考 |
|---|---|---|
| **Windows**（`x64`, `x86`, `arm64`） | CLI `.msi` &amp; `.zip`、専用 `RuPDF-Viewer-*.msi`/`.zip`、共有 `rupdf-c-sdk-*.zip` &amp; 静的 `rupdf-c-static-*.zip` | マルチコール `rupdf.exe` + `rupdf-raster.cmd` シム + `rupdf-mcp.exe`（`VERSIONINFO` とリリース日を埋め込み）。Winget &amp; Scoop テンプレート同梱 |
| **macOS**（`arm64`, `x86_64`, `Universal2`） | CLI `.tar.gz`、`RuPDF-Viewer-*.dmg`、共有 &amp; 静的 C/C++ SDK `.tar.gz` | ネイティブ Apple Silicon・Intel・Universal2 ビルド。`packaging/homebrew/` に Homebrew formula &amp; cask テンプレート収録 |
| **Linux**（`x86_64`, `aarch64`, 静的 `musl`, `i686`, `armv7`） | CLI &amp; 専用 `rupdf-viewer` `.tar.gz`、`.deb`、`.rpm`、共有 &amp; 静的 C/C++ SDK `.tar.gz` | デスクトップビルドは `glibc 2.35+`（Debian 12/13・Ubuntu 22.04+・RHEL 9/10）対象で、依存ゼロの静的 `musl` バイナリも提供。AppImage &amp; Flatpak テンプレート収録 |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM パッケージ（`Package.swift`、iOS・Simulator・macOS 向け `RuPDF.xcframework`、`opt-level = "s"`）、Swift ラッパー、SwiftUI サンプル |
| **Android SDK**（API 24+） | `rupdf-v0.1.0-beta.2-android.aar` | 全 4 ABI（`arm64-v8a`・`armeabi-v7a`・`x86_64`・`x86`、`opt-level = "s"`）+ ゼロコピー `AndroidDrawDevice` + Jetpack Compose サンプル |
| **各言語パッケージ** | Python `pyrupdf` `cp39-abi3` wheel + クリーン sdist、`.NET 8` マルチ RID `RuPDF.0.1.0.nupkg`、Java `rupdf-java-0.1.0.jar`（同梱ネイティブ自動展開）+ `-sources.jar`、`rupdf-wasm-*.tar.gz` | Linux/macOS/Windows 向けビルド済み。すべてのファイルは `SHA256SUMS.txt` で検証可能 |

### Rust（Cargo, Edition 2024, MSRV 1.93）

ベータ期間中は crates.io へ未公開のため、固定した Git リリースタグを指定して依存してください：

```toml
[dependencies]
# フルエンジン（デフォルト機能：pdf, ebooks, office, ocr, barcode, js, sevenz）
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# 最小 PDF 専用ビルド（加算的フィーチャ、不要な機能を除外可能）：
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# 軽量 Office 専用クレート（JS・OCR・バーコード依存なし）：
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

クロスコンパイル手順、Android `cargo-ndk` ビルド、`packaging/` の各種パッケージマネージャテンプレートは[インストールガイド](../getting-started/installation.md)を参照してください。

---

<a id="the-tour"></a>

## 🧭 機能ツアー

### 📄 レンダリング・編集・標準規格

- **安全な Rust で C/C++ クラスのレンダリング。** 固定小数点 DDA スキャンラインステッピング、ロックフリーな `OnceLock` フォント輪郭キャッシュ、2,048 スロット L1 グリフキャッシュ、ページ直接ストリーミング（`PdfDocument::interpret_into`）により高速描画を実現します。8bit/16bit RGB・グレースケール・CMYK・ICC ソフトプルーフ・オーバープリント・ソフトマスク・OpenType SVG/COLR カラーグリフに対応します。
- **スナップショット履歴付きの不変 PDF 編集。** 不変スナップショット上で作成、結合、両面スキャン自動丁合、分割、トリミング、ポスター分割、リニアライズ（`clean -l`）、フォントサブセット化、フラット化（`bake`）を行えます。AcroForm ウィジェット編集、CSV/JSON 一括差し込み（`multifill`）、FDF/XFDF 入出力、取り外し可能なタグ付きスタンプ・透かし・ヘッダー/フッター・Bates 番号も備えます。
- **アーカイブ規格・電子請求書・暗号署名。** PDF/A（`1b`–`4f`）・PDF/UA（`1`/`2`）・PDF/X（`1a`/`3`/`4`）の検証と変換に対応し、Factur-X / ZUGFeRD / XRechnung XML 電子請求書および `/Collection` ポートフォリオを埋め込めます。SHA-256 PAdES（`B-B`/`B-T`/`B-LT`/`B-LTA`）・Ed25519・RFC 3161 TSA・OCSP/CRL LTV・DocMDP・ISO/TS 32004 `/MAC` の署名と検証もサポートします。

### 🔄 ユニバーサル変換・Office・EPS

- **29+ 入力フォーマットから 35+ 出力へ。** 単一の `Document` API で固定レイアウト、リフロー文書、アーカイブ、画像、Office ファイルを開けます。PDF・EPS・SVG・PNG・JPEG・JP2・マルチページ TIFF・PSD・PWG/URF/PCL/PCLm/PostScript・Markdown・HTML/XHTML・CSV・DOCX/ODT・XLSX/ODS・PPTX・EPUB へ出力でき、`rupdf convert --preset <archive|print|web|rag|editable>` による目的別プリセットも利用できます。
- **上限保護付き純 Rust EPS 読み書き。** `DocumentFormat::Eps` は ASCII `%!PS-Adobe-` EPSF とバイナリ DOS EPS ヘッダーを上限保護付きの PostScript グラフィックスサブセット（`copy` およびステップ数・深度上限付き制御フローに対応し、未対応オペレーター名を明示）で復号します。`OutputFormat::Eps` は正確な `%%BoundingBox` / `%%HiResBoundingBox` 付きの `%!PS-Adobe-3.0 EPSF-3.0` を出力します。
- **軽量 `ruoffice` クレート、HTML `Story`、Mustache テンプレート。** DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX/レガシー Office のみ必要な場合は `ruoffice` により JS・OCR・バーコード依存を省けます。`Story` による HTML5/CSS/Taffy ページネーション PDF 生成や、`rupdf template` による Mustache HTML / Word `.docx` テンプレート展開も備えています。

### 🔍 テキスト抽出・OCR・バーコード

- **順序指定可能な構造化テキスト抽出。** `ReadingOrder::Automatic`・`Layout`・`Tags` またはコンテンツストリーム順（`--order <auto|stream|layout|visual|tags>`）でスタイルや精密な文字クワッド付きテキストを抽出します。バージョン `0.1.0-beta.2` では空白・ドットグリフ保持、字間トラッキング、ベースライン行結合、ページ単位のプレーンテキスト順序付けを追加しました。
- **表抽出・RAG チャンク・ドキュメントインテリジェンス。** 5 戦略スコアリング表検出（`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`）と見出し階層付き RAG チャンク分割（`rupdf chunks` および `tsv`, `hocr`, `alto`, `exact-html`）を実行します。永続トライグラム・OCR ファジー検索（`rupdf grep`）とレイアウト・グラフ表変換・キーバリュー・MathML 抽出（`rupdf intel`）も提供します。
- **オフライン純 Rust OCR &amp; 21 種バーコード。** ローカル `.rten`（`ocrs`/`rten`）または Safetensors モデル（自動ダウンロード一切なし）を用いてスキャンページや画像領域を検索可能 `ocr.pdf` に変換します。全 21 種の ISO/IEC・SMPTE 1D/2D バーコードを純 Rust で生成・復号し、傾きやノイズのある画像には自動デスキューとノイズ除去フォールバックが働きます。

### 🖥️ デスクトップビューア・WebViewer・MCP

- **ネイティブ GPU デスクトップビューア（`rupdf-viewer`）。** `wgpu`・`winit`・`AccessKit` によるクロスプラットフォームのマルチタブビューアで、上限付き LRU タイルキャッシュ、写真の色味を保つダークモード、デュアルトーンティント、ナイトライトを備えます。SyncTeX 双方向ジャンプ、プログレッシブ HTTPS 範囲読み込み、印刷ダイアログ設定（`PrintOptions`）、注釈・AcroForm 編集、JSON キーマップにも対応します。
- **フレームワーク不要のブラウザ WebViewer（`apps/webviewer/`）。** `@rupdf/wasm` と Web Worker `RenderPool` で動作するダーク/ライト対応ブラウザビューア。ドラッグ＆ドロップ、サムネイル、ズーム、検索ハイライト、テキストコピー、PNG ダウンロード、メタデータ/アウトラインドロワーを搭載。
- **サンドボックス化 MCP サーバー（`rupdf-mcp`）&amp; マルチコール CLI（`rupdf`）。** 正規化済み `AllowedRoot` サンドボックス内で 11 の文書ツールを JSON-RPC 2.0 stdio で公開します。43 サブコマンドのマルチコール `rupdf` バイナリ（`rupdf raster` やサンドボックス化 `rupdf run` JS スクリプト含む）による自動化も容易です。

<a id="security-and-safety"></a>

### 🔒 セキュリティと安全性

ワークスペース全体で、外部からのすべての文書を敵対的入力として扱います。

- **コンパイル時メモリ安全性と C/C++ エンジン排除ポリシー。** 全 20 クレートで `#![forbid(unsafe_code)]` と `#![forbid(unsafe_op_in_unsafe_fn)]` を強制し、`cargo deny` がコアエンジン・CLI・MCP・WebAssembly ターゲットでの `cc`・`cmake`・`bindgen` を禁止します。
- **厳格なリソース上限・タイムアウト・厳密警告。** `Limits` と `CancelToken` がデコード済みストリーム、割り当て前の画像サイズ/圧縮比、解釈時の Form XObject 展開、表示イベント、ページあたり文字数、再帰深度、JS 実行量を制限します。CLI の `--timeout <secs>` ウォッチドッグと `--strict-warnings` により、空の破損ページ、空の `.xlsx` 出力、期限切れ署名証明書、未対応デコーダー（AVIF など）を黙って通過させません。
- **真の墨消しと安全な暗号化デフォルト。** `rupdf redact` はコンテンツストリームを書き換え、ラスター画素を塗りつぶし、引用符・ダッシュ記号を正規化します。`uninspected_attachments`（文書・ページ `/AF` 添付を含む）を警告し、`--scrub-attachments` で添付リンクと基盤 `/EF` ストリームを除去します。保存後の再オープン強制スキャンで墨消し語句が残存していれば出力を削除して終了コード `3` で終了します。`rupdf clean` で `-E` なしに `-U`/`-O` を渡すと自動的に `aes-256` が適用されます（`aes-256-gcm` はサードパーティ互換性が限定的な実験的 ISO/TS 32003 拡張として明記）。
- **継続的ファジング・ソークテスト・脆弱性報告。** `fuzz/fuzz_targets/` に 13 の libFuzzer ターゲット、CI に 2,500 イテレーションの fuzz-smoke と 1,000 文書ソークゲートを備え、5,000 件のランダム破損 PDF で `0` クラッシュを達成しています。詳細は[セキュリティ &amp; 安全性モデル](../reference/security-and-safety.md)を、脆弱性の非公開報告は [`SECURITY.md`](../../SECURITY.md) をご覧ください。

<details>
<summary><b>20 ワークスペースクレート一覧</b></summary>

<br>

20 個の `#![forbid(unsafe_code)]` 純 Rust クレート（Edition 2024, MSRV 1.93）が監査しやすい単一ワークスペースを構成します：

| クレート | 役割 |
|---|---|
| `crates/rupdf` | 統一 `Send + Sync` マルチフォーマットファサード（`Document`, `Page`, `RenderConfig`, `ConversionPreset`, ライター, 比較, 検証, リフロー）+ 7 加算的 Cargo 機能 |
| `crates/ruoffice` | 軽量純 Rust Office ファサード（`OfficeDocument`, `OfficePage`, テンプレート, 任意 `pdf-export`）。JS・OCR・バーコード依存なし |
| `crates/core` | 幾何型（`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`）、`Path`、`Limits`、`CancelToken`、`Diagnostics`、`DocumentFormat`（29+）、アーカイブ（`ZIP`/`TAR`/`RAR`/`7z`/`CFB`） |
| `crates/codec` | ストリームフィルタ（Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, 予測器）、15+ 画像デコーダー、純 Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 プロファイル管理、Device/Calibrated/Lab/Indexed/Separation/DeviceN 色空間、ソフトプルーフ、オーバープリント |
| `crates/font` | OpenType/TrueType/CFF/Type 1 解析、HarfRust シェーピング、Adobe CJK CMap、フォントサブセット化、カラーグリフ（`COLR`/`SVG`/`CBDT`）、`FontLibrary` |
| `crates/js` | ステップ・メモリ・再帰上限付きのサンドボックス化 JavaScript ランタイム（`boa_engine`） |
| `crates/display` | フォーマット非依存 `Device` プロトコル、`DisplayList` 記録/再生、`PagedDocument`、`Layout`、`OutlineItem`、`Link`、`MetadataKey` |
| `crates/pdf` | 独立 PDF 1.0–2.0 パーサー、XRef 修復、不変 `Edit`/`History`、インタプリタ、AcroForm、墨消し、PAdES 署名、PDF/A・PDF/UA・PDF/X、`PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` &amp; `Book` ページネーション、電子書籍（EPUB/MOBI/FB2/CHM/RTF/MD/TXT）、Office、固定フォーマット（XPS/SVG/EPS/DjVu/OFD/CBZ/画像）、テンプレート、XFA |
| `crates/render` | 正確な面積カバレッジのソフトウェアラスタライザー、`Pixmap`、バンドストリーミング、高密度グリフ/輪郭キャッシュ、タイル分割 |
| `crates/stext` | 構造化テキスト抽出（`TextPage`）、読み順再構築、5 戦略スコア表抽出、完全/正規/ファジー検索、トライグラム `SearchIndex`、MathML |
| `crates/output` | 34 種の非 PDF ライター（ラスター, マルチページ TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB）+ RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Radon デスキュー &amp; メディアンノイズ除去フォールバック付きの全 21 種 1D/2D 純 Rust バーコードコーデック |
| `crates/ocr` | 純 Rust 選択的 OCR（`ocrs`/`rten` + Safetensors）、傾き補正/二値化、`ocr.*` 出力、レイアウト/チャート/KV 文書インテリジェンス |
| `crates/cli` | 43 サブコマンドのマルチコール `rupdf` CLI（`rupdf raster`・`rupdf run` JS ホスト含む）+ スタンドアロン `rupdf-raster` バイナリ |
| `crates/viewer` | クロスプラットフォーム GPU デスクトップビューア（`wgpu` + `winit` + `AccessKit`）。タブ、ダークモード、SyncTeX、HTTPS ストリーミング、印刷ダイアログ搭載 |
| `crates/mcp` | `AllowedRoot` サンドボックス対応 11 ツールを提供する Model Context Protocol（MCP）JSON-RPC 2.0 stdio サーバー |
| `crates/parity` | 差分パリティハーネス、1,017 PDF ワイルドコーパスランナー、`verapdf-accuracy`、`qpdf --check-linearization`、fuzz-smoke、ソークテスト、CI ベンチマーク |
| `crates/xtask` | ワークスペース検証、外部コーパス取得、自動化タスク |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI &amp; SDK

### CLI（`rupdf` &amp; `rupdf raster`）

```bash
# メタデータ確認と 1-3 ページの 150 DPI レンダリング
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# ワンフラグプリセット（archive | print | web | rag | editable）および EPS 変換
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# 協調タイムアウト & 厳密警告付きのサーバー向けストリーム順テキスト抽出
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# PII の完全墨消し + 埋め込み添付ファイルの除去（0 件一致または未検査添付残存時は終了コード 3）
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# マルチコール `rupdf raster` による 600 DPI バンド印刷ラスタライズ
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust（`rupdf` &amp; `ruoffice`）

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

RuPDF の公式 Python パッケージ名は **`pyrupdf`** です（PyPI 上の無関係な別プロジェクトである `rupdf` ではありません）。GitHub Releases からリリース wheel をインストールしてください（PyPI 公開後は `pip install pyrupdf` で導入できます）：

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
<summary><b>全 6 言語バインディング &amp; WebViewer クイックリファレンス</b></summary>

<br>

| エコシステム | パス &amp; パッケージ | クイックビルド / インストール | ガイド |
|---|---|---|---|
| **Python 3.9+** | `bindings/python`（`pyrupdf`、GIL 解放 `abi3-py39`） | `pip install pyrupdf-*.whl` または `cd bindings/python && maturin develop --release` | [Python リファレンス](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm`（`@rupdf/wasm`、Web Worker `RenderPool`） | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM &amp; TS リファレンス](../reference/wasm-typescript.md) |
| **ブラウザ WebViewer** | `apps/webviewer/`（フレームワーク不要スタータービューア） | `cd apps/webviewer && npm install && npm start` | [WASM &amp; TS リファレンス](../reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios`（`RuPDF.xcframework`、SwiftPM + SwiftUI サンプル） | 解凍した `rupdf-*-apple-xcframework` を Swift Package 依存に追加 | [Java・Android・iOS](../reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java`（`org.rupdf`, `org.rupdf.android` 4-ABI AAR） | `rupdf-*-android.aar` を `app/libs/` に配置、または `cd bindings/java && ./gradlew test` | [Java・Android・iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp`（`RuPDF.csproj`、Native AOT 対応） | `dotnet add package RuPDF --source ./local-nupkgs` | [C・C++・C# リファレンス](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp`（`rupdf.h`、ヘッダーオンリー `rupdf.hpp`） | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C・C++・C# リファレンス](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>RuPDF は C や C++ のライブラリをリンクしますか？</b></summary>
<br>
コアエンジン、CLI、MCP サーバー、WebAssembly ビルドのどこにも C/C++ ライブラリはコンパイル・リンクされません。すべての CI プッシュで <code>cargo deny</code> による検証が実行されます（<code>deny.toml</code> がデスクトップおよび <code>wasm32-unknown-unknown</code> ターゲットで <code>cmake</code>・<code>bindgen</code>・<code>cc</code> を禁止し、Linux デスクトップ版 <code>rupdf-viewer</code> の Wayland ウィンドウ処理のみ単一の限定例外としています）。
</details>

<details>
<summary><b>Cargo フィーチャや <code>ruoffice</code> で依存関係を軽量化できますか？</b></summary>
<br>
はい。トップレベルの <code>rupdf</code> クレートは 7 つの加算的フィーチャフラグ（<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>）を備えており、デフォルトではすべて有効で、CI で <code>--no-default-features</code> も検証しています。JS・OCR・バーコードなしで Office 文書とテンプレートだけを扱いたい場合は、軽量な <code>ruoffice</code> クレート（任意 <code>pdf-export</code> 付き）を直接利用できます。DOCX・XLSX・PPTX・ODT・ODS・ODP・HWPX・旧 DOC/XLS/PPT に対応します。
</details>

<details>
<summary><b>MuPDF・PDFium・Poppler と比べてどうですか？</b></summary>
<br>
GovDocs1・SafeDocs ウェブ PDF 572 件（1,031 ページ）において、RuPDF は単独視覚異常率 <code>0.21%</code> と MuPDF 一致率 <code>98.9%</code> を記録しました。PDFium・hayro と同率で、MuPDF 1.28.7（<code>0.41%</code>）および Poppler（<code>1.54%</code>）を上回ります。12 冊 &times; 100 ページの長編書籍（純処理時間）では MuPDF・PDFium と並びました（<code>27.7 s</code> vs <code>27.8 s</code>・<code>28.1 s</code>）。40 件の混在ファイルでは純処理時間で MuPDF・PDFium がわずかに先行し（<code>11.0 s</code>・<code>10.7 s</code> vs RuPDF <code>11.7 s</code>）、ファイル毎の起動込みでは RuPDF が PDFium を上回りました（<code>12.0 s</code> vs <code>13.4 s</code>）。8 スレッド時は MuPDF CLI より ~2.5&times; 高速（<code>3.7 s</code> vs <code>9.0 s</code>、CLI のみ比較）で、5,000 件の破損 PDF で <code>0</code> クラッシュを達成しました。詳細は <a href="../benchmarks/index.md">ベンチマークと検証</a> をご覧ください。
</details>

<details>
<summary><b>RuPDF の PDF/A 検証器だけで法的効力のあるアーカイブ認証は足りますか？</b></summary>
<br>
現時点では単独では十分ではありません。RuPDF の検証器は構造構文に加え、PDF/A（<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>）および PDF/UA 規則（XMP プロパティ値型や RDF コンテナ種別を含む）を検査します。CI は公開 <code>veraPDF</code> コーパス全体に対する精度を継続追跡しています。問題がなければ<i>「RuPDF の組み込みチェックでは問題は検出されませんでした」</i>と報告します。法的効力のあるアーカイブ準拠には外部の <a href="https://verapdf.org/"><code>veraPDF</code></a> を併用してください。
</details>

<details>
<summary><b>敵対的 PDF や不完全な墨消しからサーバーをどう守りますか？</b></summary>
<br>
全 20 ワークスペースクレートで <code>unsafe</code> コードを禁止し、<code>Limits</code> と協調的 <code>CancelToken</code> の予算制御を強制します。割り当て前画像ピクセル・圧縮比上限、解釈時の Form XObject・表示イベント・ページ文字数上限に加え、CLI の <code>--timeout &lt;secs&gt;</code> および <code>--strict-warnings</code> で保護します。16 件の敵対的 DoS ファイルでは PDFium の <code>5.1 GB</code> に対して RuPDF の描画ピークメモリは <code>532 MB</code> に収まりました。プライバシー保護では <code>rupdf redact</code> が標準モードで <code>36/39</code> 箇所を除去し、<code>--scrub-attachments</code> で <code>/AF</code>・<code>/EF</code> 添付を剥離したうえで保存後の再オープン強制スキャンを実行します。墨消し語句の残存、一致 0 件、または未検査添付ファイルが残る場合は終了コード <code>3</code> を返します。
</details>

<details>
<summary><b>どのプラットフォームと言語バインディングにビルド済みバイナリがありますか？</b></summary>
<br>
GitHub Releases では、Windows（<code>x64</code>, <code>x86</code>, <code>arm64</code>）・macOS（<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>）・Linux（<code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> 向け <code>glibc 2.35+</code> および静的 <code>musl</code>）の CLI・MCP・Viewer アーカイブおよびインストーラーを提供しています。さらに C/C++ 共有・静的 SDK、Python <code>pyrupdf</code> <code>cp39-abi3</code> wheel、4-ABI Android AAR、Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package も同梱されます。マルチ RID .NET 8 NuGet、同梱 JNI ネイティブを自動展開する Java JAR、web/bundler/Node 向け <code>@rupdf/wasm</code> ターボールも揃っています。
</details>

<details>
<summary><b>ライセンスは何ですか？</b></summary>
<br>
RuPDF は <b>GNU Affero General Public License v3.0 or later（<code>AGPL-3.0-or-later</code>）</b> のもとで公開されており、同梱の URW Base 35 フォント（PostScript/PDF 埋め込み例外付き）と整合しています。すべてのサードパーティ Rust 依存関係は <code>deny.toml</code> の明示的 SPDX 許可リストで検証され、<a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a> に記載されています。
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ ビルド方法

Rust `1.93+`（[`rust-toolchain.toml`](../../rust-toolchain.toml) で `stable` チャンネル指定、Edition 2024）が必要です。Rust ライブラリ・CLI・MCP サーバー・WebAssembly のビルドに C/C++ コンパイラは不要です。Linux デスクトップで `rupdf-viewer` をコンパイルする場合のみ、システムウィンドウ開発ヘッダー（`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`）をインストールしてください。

```bash
# マルチコール CLI、GPU デスクトップビューア、またはサンドボックス化 MCP サーバーをインストール
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# ワークスペース全体検証：フォーマット、clippy (-D warnings)、テスト、ライセンス/ポリシー検査、ドキュメント
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>プロジェクト構成</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo 設定とエイリアス
├── .github/
│   └── workflows/              # CI、GitHub Pages ドキュメント、1,017 PDF ワイルドコーパス、ファジング、リリースワークフロー
├── apps/
│   └── webviewer/              # フレームワーク不要のブラウザ WebViewer（@rupdf/wasm + RenderPool）
├── assets/                     # Folded-Forge R ブランドマーク SVG とアイデンティティシート
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + ヘッダーオンリー C++20 RAII ラッパー (`rupdf.hpp`)
│   ├── csharp/                 # Native AOT 対応 .NET 8 C# バインディング (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM パッケージ (`Package.swift`)、Swift ラッパー、SwiftUI サンプル
│   ├── java/                   # JVM 17+ JNI バインディング、4-ABI Android AAR、Jetpack Compose サンプル
│   ├── python/                 # 純 Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) & Web Worker `RenderPool`
├── crates/                     # 20 個の `#![forbid(unsafe_code)]` 純 Rust ワークスペースクレート
│   ├── barcode/                # 21 種の純 Rust 1D/2D バーコードコーデック + デスキュー/デスペックル
│   ├── cli/                    # 43 サブコマンドのマルチコール `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # ストリームフィルタ、15+ 画像コーデック、純 Rust 暗号
│   ├── color/                  # ICC v2/v4 カラーマネジメント、CMYK/特色分版、オーバープリント
│   ├── core/                   # 幾何、上限管理、キャンセル、アーカイブ、29+ フォーマット判別
│   ├── display/                # フォーマット非依存 `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1、HarfRust シェーピング、Adobe CMap、サブセット化
│   ├── js/                     # 予算制限付きサンドボックス JavaScript エンジン (`boa_engine`)
│   ├── mcp/                    # サンドボックス化 Model Context Protocol JSON-RPC 2.0 サーバー（11 ツール）
│   ├── ocr/                    # 純 Rust `ocrs`/`rten` & Safetensors OCR + レイアウト/チャート/KV 解析
│   ├── output/                 # 34 種の非 PDF ライター（ラスター、TIFF、印刷、EPS、SVG、Office、RAG）
│   ├── parity/                 # 差分パリティ、ワイルドコーパス、veraPDF & リニアライズゲート
│   ├── pdf/                    # 独立 PDF 1.0-2.0 エンジン、編集、墨消し、署名、PDF/A・UA・X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`、電子書籍、Office、XPS/SVG/EPS/DjVu/OFD、XFA
│   ├── render/                 # 正確カバレッジのソフトウェアラスタライザー、`Pixmap`、バンド & タイル
│   ├── ruoffice/               # 軽量純 Rust Office ファサード (`OfficeDocument`, テンプレート, PDF 出力)
│   ├── rupdf/                  # 7 モジュール Cargo 機能を備えた統一 `Send + Sync` ファサード
│   ├── stext/                  # 構造化テキスト、読み順、5 戦略表抽出、トライグラム/ファジー検索
│   ├── viewer/                 # クロスプラットフォーム `wgpu` + `winit` + `AccessKit` デスクトップビューア
│   └── xtask/                  # ワークスペース検証と外部コーパス自動化
├── docs/
│   ├── images/                 # ダーク/ライト自動切替 Folded-Forge SVG ホームページバナー
│   └── ...                     # 25 ページの GitHub Pages / Material for MkDocs ポータル & 多言語 README
├── fuzz/                       # 13 個の独立 libFuzzer ハーネス
├── packaging/                  # Windows WiX MSI、macOS Info.plist、Linux RPM/AppImage/Flatpak、Homebrew、Winget、Scoop
├── parity/                     # SHA-256 固定の外部パリティコーパスマニフェスト & フィクスチャ
├── tools/                      # 差分オラクル補助ツール
├── .readthedocs.yaml           # 任意 Read the Docs v2 ミラー設定
├── Cargo.toml                  # 20 クレートワークスペースマニフェスト & forbid(unsafe_code) リント
├── CONTRIBUTING.md             # 独立実装ガイドライン & PR チェックリスト
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── SECURITY.md                 # 脆弱性報告ポリシー & サポート対象バージョン
├── THIRD_PARTY_NOTICES.md      # 依存関係・フォント・CMap・グリフリスト帰属一覧
├── deny.toml                   # C/C++ ゼロビルドポリシー & SPDX ライセンス許可リスト
├── mkdocs.yml                  # Material for MkDocs 設定（https://abelokoj.github.io/RuPDF/）
└── rust-toolchain.toml         # 固定 stable Rust ツールチェーン & rustfmt/clippy コンポーネント
```

</details>

---

<a id="credits"></a>

## 📜 クレジット &amp; ライセンス

RuPDF は独立実装です。コントリビューターは公開仕様と既存エンジンを研究しつつ、コードを一切コピーせずに実装します。コントリビューション規約は [`CONTRIBUTING.md`](../../CONTRIBUTING.md)、セキュリティ脆弱性報告ポリシーは [`SECURITY.md`](../../SECURITY.md)、サードパーティクレート・フォント・CMap・グリフリストの帰属表示は [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md) に記載しています。完全なユーザー &amp; API ドキュメントは **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**（ソースは [`docs/index.md`](../index.md)）で公開しています。

- **[HarfRust](https://github.com/harfbuzz/harfrust)**、**[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)**、**[fontique](https://github.com/linebender/parley)** による純 Rust の OpenType シェーピング、輪郭デコード、ホストフォント探索。
- **[html5ever](https://github.com/servo/html5ever)**、**[Taffy](https://github.com/DioxusLabs/taffy)**、**[comrak](https://github.com/kivikakk/comrak)** による HTML5、CSS Flexbox/Grid、CommonMark レイアウト。
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** による純 Rust オフラインニューラル OCR。**[wgpu](https://github.com/gfx-rs/wgpu)**、**[winit](https://github.com/rust-windowing/winit)**、**[AccessKit](https://github.com/AccessKit/accesskit)** によるネイティブ GPU 描画と OS スクリーンリーダーアクセシビリティ。
- **URW Base 35 Fonts**（フォント例外付き `AGPL-3.0-or-later`）および **Adobe CMap Resources &amp; Glyph List**（3-Clause BSD）。

**GNU Affero General Public License v3.0 or later（`AGPL-3.0-or-later`）** の下でライセンスされています。全文は [`LICENSE`](../../LICENSE) を参照してください。
