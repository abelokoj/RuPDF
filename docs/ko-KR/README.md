<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>언어:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 빠르고. 안전하며. 순수 Rust로.

**RuPDF는 PDF 파일을 읽고, 렌더링하고, 편집하고, 서명하고, 영구 마스킹(Redaction)합니다.** Office 문서, 전자책, 벡터 그래픽, 이미지도 35+ 출력 형식으로 변환합니다. 모든 기능이 C/C++ 의존성 없는 단일 순수 Rust 엔진에서 오프라인으로 동작하며 CLI, 데스크톱 뷰어, 브라우저 WebViewer, MCP 서버, 6개 언어 바인딩을 지원합니다.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="문서"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">다운로드</a> · <a href="#quickstart">빠른 시작</a> · <a href="#features">기능</a> · <a href="#independent-benchmarks">벤치마크</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">보안</a> · <a href="#build-it-yourself">직접 빌드</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.3 다운로드"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="문서 읽기"></a>

</div>

---

> **베타 상태(`v0.1.0-beta.3`):** 평가, 렌더링, 포맷 변환, 텍스트 추출 및 검증 가능한 파이프라인에 적합합니다. 법적 효력이 있는 PDF/A 아카이브 인증에는 외부 [`veraPDF`](https://verapdf.org/)를 함께 실행하세요. [알려진 제한 사항](../reference/known-limits.md), [문제 해결](../guides/troubleshooting.md), [`CHANGELOG.md`](../../CHANGELOG.md)를 확인하세요. 문서는 **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (미러 [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/))에서 볼 수 있습니다.

<a id="download"></a><a id="install"></a>

## 📥 어떤 파일을 다운로드해야 하나요?

**[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)**에서 검증된 **`v0.1.0-beta.3`** 바이너리와 `SHA256SUMS.txt`를 받으세요(베타 중 crates.io, PyPI, npm, NuGet, Maven Central은 아직 미게시):

| 사용 목적 | 선택할 파일 (`v0.1.0-beta.3`) | 다음 단계 |
|---|---|---|
| **Windows 데스크톱 뷰어** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | 설치 프로그램 실행 (`x86`, `arm64`도 제공) |
| **Windows 명령줄** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | 설치 후 터미널에서 `rupdf --version` 실행 |
| **macOS 데스크톱 뷰어** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | `.dmg`를 열고 `RuPDF Viewer`를 Applications로 드래그 |
| **macOS 명령줄** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | 압축 해제 후 `rupdf`를 `PATH`에 추가 |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` 실행 |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` 실행 |
| **구형 Linux / Alpine / 컨테이너** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | 압축 해제 후 바로 실행 (동적 라이브러리 의존성 제로) |
| **Python 3.9+ (`pyrupdf`)** | OS에 맞는 `pyrupdf-0.1.0b3-cp39-abi3-*.whl` | 해당 폴더에서 `pip install --find-links . pyrupdf --pre` (`rupdf` 설치 **금지**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | 클래스패스에 추가 (번들 JNI 자동 추출 및 캐시) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | `app/libs/`에 배치 (4개 ABI 전체 포함) |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | 압축 해제 후 로컬 Swift Package 의존성으로 추가 |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | 압축 해제 후 포함된 tarball에 `npm install` 실행 |

C/C++ SDK, Cargo 피처, 패키지 매니저 템플릿은 [설치 가이드](../getting-started/installation.md)를 참고하세요.

<a id="quickstart"></a>

## ⚡ 3줄 빠른 시작

```bash
# 페이지를 150 DPI PNG로 렌더링
rupdf draw -r 150 -o page-%d.png report.pdf

# 읽기 순서 평문 또는 Markdown 추출
rupdf draw -F txt -o report.txt report.pdf

# PII 및 내장 첨부 파일 영구 마스킹 (종료 코드 0 전에 저장 결과 재검증)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF에 포함된 기능

| 영역 | 주요 내용 |
|---|---|
| 🖼️ **렌더링 및 뷰어** | 순수 Rust 소프트웨어 래스터라이저, ICC v2/v4 색상 관리, CMYK 오버프린트, 600+ DPI 밴드 스트리밍(`rupdf raster`), 네이티브 GPU 데스크톱 뷰어(`rupdf-viewer`), 무-프레임워크 WebViewer(`apps/webviewer/`). |
| 🔄 **29+ 입력을 35+ 출력으로** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, 레거시 DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, 만화, 15+ 이미지 코덱 지원. `--preset <archive\|print\|web\|rag\|editable>`로 PDF, EPS, SVG, 이미지, 인쇄 스트림, Markdown, Office, EPUB 내보내기. |
| ✍️ **편집, 폼 및 서명** | 불변 스냅샷 편집, AcroForm, CSV/JSON `multifill`, XFDF/FDF, 제거 가능한 스탬프 및 Bates 번호, PDF/A(`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD 송장, SHA-256 PAdES / Ed25519 서명. |
| 🔍 **텍스트, 표, OCR 및 RAG** | 페이지별 읽기 순서 추출(`--order <auto\|stream\|layout\|visual\|tags>`), 5전략 표 탐지, 제목 계층 RAG 청킹(`rupdf chunks`), 트라이그램 및 퍼지 검색, 오프라인 순수 Rust OCR(`ocrs`/`rten`), 21종 바코드. |
| 🔐 **진짜 마스킹 및 보안 강화** | 콘텐츠 스트림, 픽셀, 링크 대상, 스트림 폼, OCG, 페이지 레이블, JPEG 메타데이터 제거 및 저장 후 필수 재열기 스캔. 워크스페이스 전역 `#![forbid(unsafe_code)]`, `--timeout`, `--strict-warnings`. |
| 🧩 **모듈형 크레이트, MCP 및 SDK** | 통합 `rupdf` 크레이트(7개 가산 Cargo 피처), 경량 `ruoffice` 크레이트, 43개 하위 명령 CLI, 11개 도구 샌드박스 MCP(`rupdf-mcp`), C11, C++20, .NET 8, Python(`pyrupdf`), Java/Android, iOS/Swift, `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 독립 벤치마크 (`v0.1.0-beta.2`, 2026년 12월 30일)

독립 감사는 2026년 12월 30일 배포된 **`v0.1.0-beta.2`** 바이너리를 측정했습니다(AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI 비압축, 별도 표기 없으면 단일 스레드). 신뢰 구간, 정확도 표 및 CI 게이트는 [벤치마크 및 검증](../benchmarks/index.md)을, 상세 한계는 [알려진 제한 사항](../reference/known-limits.md)을 참조하세요.

| 벤치마크 | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | 비고 및 `v0.1.0-beta.3` 개선 |
|---|---|---|---|---|
| **장편 서적 12권** (1,200페이지, 순수 작업) | **`19.8 s`** | `23.4 s` | `23.2 s` | 총 시간 최저 (`beta.1` `22.4 s`, hayro `34.4 s`). 권별로는 MuPDF와 거의 동률 (`0.98` 비율) |
| **혼합 40파일, 순수 작업** (&le;8p, 상주) | `9.65 s` | `10.17 s` | **`9.08 s`** | `beta.1` (`10.94 s`) 대비 `12%` 빠름. 상위 3개 엔진 통계적 동률 |
| **혼합 40파일, 파일당 1회 시작** (CLI) | **`9.90 s`** | `10.36 s` | `11.49 s` | 파일별 비율 PDFium 대비 `0.77`, MuPDF 대비 `1.05` |
| **멀티스레드** (300페이지, 8스레드, CLI 전용) | **`2.69 s`** | `8.51 s` | 단일 스레드 | 1스레드 `7.29 s` vs MuPDF `10.2 s`. MuPDF C 라이브러리는 페이지 병렬화 가능 |
| **시작 시간** (빈 페이지 / 표준 PDF 폰트) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3`에서 기타 미임베드 폰트의 첫 실행 디스크 스캔 지연 제거 (`T-06`) |
| **웹 텍스트 재현율** (254파일, 단어 / 순서) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | 10개 도구 중 단어 재현율 1위 (`beta.2` 수정에 활용됨). `beta.3`에서 읽기 순서 개선 (`T-11`) |
| **손상된 PDF** (신규 무작위 손상 5,200개) | **`0` 크래시 / `0` 멈춤** (`4,521` 열림) | `0` 크래시 (`2`개 &gt;15 s) | `0` 크래시 (`4`개 &gt;15 s) | Poppler `3` 크래시, hayro `1,001` 크래시. RuPDF만 연 파일 중 `36%`는 경고와 함께 빈 페이지 |
| **시각 정확도** (신규 711개 / 기존 572개) | `1.59%` / `0.42%` *(CMYK 회귀)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | `beta.2` 신규 이상치 15개 모두 밝은 CMYK 색조 원인 (`beta.1`은 `0`). `beta.3`에서 수정 (`T-02`) |
| **PDF/A & PDF/UA** (전체 `veraPDF` 코퍼스) | `965/1,333` PDF/A (`72%`), `79/240` PDF/UA | — | — | PDF/A 오탐 `8%`. `beta.3`에서 변환기 자체 검사, `/AP` 폰트 검증 및 주요 규칙 추가 (`T-04`, `T-05`) |
| **서명 및 마스킹** | **`21/21`** 서명, 기존 `34/39` 제거 | — | — | `pyHanko 0.38.2`와 일치. `beta.3`에서 신규 침묵 유출 3건 차단 (`T-03`) 및 평면 도형 상한 100만 상향 (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 빠른 코드 예제

### Rust (`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93)

베타 기간에는 아직 crates.io에 게시되지 않았으므로 고정된 Git 릴리스 태그를 사용하세요:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# 최소 PDF 전용 빌드:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# 경량 Office 전용 크레이트 (JS, OCR, 바코드 의존성 없음):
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

### Python (`pyrupdf`)

공식 패키지 이름은 **`pyrupdf`**입니다(PyPI의 무관한 별도 프로젝트 `rupdf`가 아닙니다). wheel을 받은 폴더에서 `pip install --find-links . pyrupdf --pre`로 설치하세요:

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

### 전체 언어 바인딩 및 마이그레이션 가이드

| 생태계 | 빠른 시작 | 문서 |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Python 레퍼런스](../reference/python.md) · [PyMuPDF에서 전환](../migration/from-pymupdf.md) |
| **WASM / TS & WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM & TS 레퍼런스](../reference/wasm-typescript.md) |
| **C11 & C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ & C# 레퍼런스](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C, C++ & C# 레퍼런스](../reference/c-cpp-csharp.md) |
| **Java, Android & iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java, Android & iOS](../reference/java-android.md) |
| **타 도구에서 마이그레이션** | 나란히 비교하는 CLI 및 API 표 | [MuPDF에서 전환](../migration/from-mupdf.md) · [PDFium / Poppler / qpdf에서 전환](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 보안 및 안전성

- **100% 안전한 Rust 엔진.** 20개 워크스페이스 크레이트 전체가 `#![forbid(unsafe_code)]`를 강제하며 `cargo deny`가 코어 엔진, CLI, MCP, WebAssembly에서 `cc`, `cmake`, `bindgen`을 차단합니다.
- **유계 리소스 및 엄격 경고.** 강력한 `Limits`, 평면(`1,000,000`) 및 중첩(`4,096`) Form XObject 상한, `--timeout <secs>`, `--max-form-expansions`, `--strict-warnings`가 적대적 입력으로부터 서버를 보호합니다.
- **검증된 마스킹 및 비공개 신고.** `rupdf redact`는 콘텐츠 스트림, 픽셀, 링크 대상, 스트림 폼 값, OCG 이름, 페이지 레이블, JPEG 주석 및 선택적 `--scrub-attachments`를 제거하고 종료 `0` 전에 저장 파일을 재스캔합니다. 취약점은 [`SECURITY.md`](../../SECURITY.md)로 비공개 신고하고 [보안 및 안전 모델](../reference/security-and-safety.md)을 참고하세요.

---

<a id="build-it-yourself"></a>

## ⚙️ 소스에서 빌드

Rust `1.93+`([`rust-toolchain.toml`](../../rust-toolchain.toml)에 `stable` 고정, Edition 2024)가 필요하며 코어 라이브러리, CLI, MCP, WebAssembly 빌드에는 C/C++ 컴파일러가 필요 없습니다. Linux 데스크톱에서 `rupdf-viewer`를 컴파일할 때만 시스템 윈도잉 헤더(`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)를 설치하세요.

```bash
cargo install --path crates/cli     # 멀티콜 rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU 데스크톱 뷰어
cargo install --path crates/mcp     # 샌드박스 MCP 서버
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 문서, 크레딧 및 라이선스

- **문서:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (Read the Docs 미러 **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, 원본 [`docs/index.md`](../index.md)).
- **프로젝트 거버넌스:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md), [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **주요 오픈소스 의존성:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts & skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs & rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fonts (폰트 예외 포함 `AGPL-3.0-or-later`), Adobe CMap Resources & Glyph List (3-Clause BSD).

**GNU Affero General Public License v3.0 or later(`AGPL-3.0-or-later`)** 라이선스로 배포됩니다. 전문은 [`LICENSE`](../../LICENSE)를 확인하세요.
