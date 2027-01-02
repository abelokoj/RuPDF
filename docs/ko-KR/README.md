<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>언어:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 빠르고. 안전하며. 순수 Rust로.

**RuPDF는 PDF 파일을 읽고, 렌더링하고, 편집하고, 서명하고, 영구 마스킹(Redaction)합니다.** Office 문서, 전자책, 벡터 그래픽, 이미지도 35+ 출력 형식으로 변환합니다. 모든 기능이 C/C++ 의존성 없는 단일 순수 Rust 엔진에서 오프라인으로 동작하며 CLI, 데스크톱 뷰어, 브라우저 WebViewer, MCP 서버, 6개 언어 바인딩을 지원합니다.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="문서"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#download">다운로드</a> · <a href="#quickstart">빠른 시작</a> · <a href="#features">기능</a> · <a href="#independent-benchmarks">벤치마크</a> · <a href="#cli-and-sdks">SDK</a> · <a href="#security-and-safety">보안</a> · <a href="#build-it-yourself">직접 빌드</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.6 다운로드"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="문서 읽기"></a>

</div>

---

> **베타 상태(`v0.1.0-beta.6`):** 평가, PDF 렌더링, 텍스트 추출, 검증된 마스킹, 문서 변환에 적합합니다. PDF/A 및 PDF/UA 쓰기는 활발한 베타 단계이므로 중요한 아카이브나 접근성 파일은 외부 [`veraPDF`](https://verapdf.org/) (PDF/UA는 스크린 리더 또는 PAC 포함)로 검증하세요. [알려진 제한 사항](../reference/known-limits.md), [문제 해결](../guides/troubleshooting.md), [`CHANGELOG.md`](../../CHANGELOG.md)를 확인하세요. 문서는 **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (미러 [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/))에서 볼 수 있습니다. 연결된 상세 문서 가이드는 영어로 제공됩니다.

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="벡터 산점도가 포함된 학술 PDF를 표시하는 RuPDF 네이티브 GPU 데스크톱 뷰어 미리보기" width="900"></a>
</p>
<p align="center"><em><strong>RuPDF 네이티브 GPU 데스크톱 뷰어(<code>rupdf-viewer</code>).</strong> 멀티탭 렌더링, 즉시 검색, ICC 색상 관리, 주석, AcroForm 및 마스킹(<a href="../guides/viewer.md">뷰어 가이드</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 어떤 파일을 다운로드해야 하나요?

**[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)**에서 검증된 **`v0.1.0-beta.6`** 바이너리와 `SHA256SUMS.txt`를 받으세요(베타 중 crates.io, PyPI, npm, NuGet, Maven Central은 아직 미게시):

| 사용 목적 | 선택할 파일 (`v0.1.0-beta.6`) | 다음 단계 |
|---|---|---|
| **Windows 데스크톱 뷰어** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | 설치 프로그램 실행 (`x86`, `arm64`도 제공) |
| **Windows 명령줄** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | 설치 후 터미널에서 `rupdf --version` 실행 |
| **macOS 데스크톱 뷰어** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | `.dmg`를 열고 `RuPDF Viewer`를 Applications로 드래그 |
| **macOS 명령줄** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | 압축 해제 후 `rupdf`를 `PATH`에 추가 |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` 실행 (`arm64`도 제공) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` 실행 (`aarch64`도 제공) |
| **구형 Linux / Alpine / 컨테이너** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | 압축 해제 후 바로 실행 (동적 라이브러리 의존성 제로) |
| **Python 3.9+ (`pyrupdf`)** | OS에 맞는 `pyrupdf-0.1.0b6-cp39-abi3-*.whl` | 해당 폴더에서 `pip install --find-links . pyrupdf --pre` (`rupdf` 설치 **금지**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | 클래스패스에 추가 (번들 JNI 자동 추출 및 캐시) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | `app/libs/`에 배치 (4개 ABI 전체 포함) |
| **Apple iOS & macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | 압축 해제 후 로컬 Swift Package 의존성으로 추가 |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | 압축 해제 후 포함된 tarball에 `npm install` 실행 |

`v0.1.0-beta.2` Debian `.deb`에서 업그레이드할 때는 한 번 `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb`를 실행하세요. 패키지 메타데이터는 정식 `0.1.0` 업그레이드를 위해 `0.1.0~beta.6`를 사용합니다. C/C++ SDK, Cargo 피처, 패키지 매니저 템플릿은 [설치 가이드](../getting-started/installation.md)를 참고하세요.

<a id="quickstart"></a>

## ⚡ 3줄 빠른 시작

```bash
# 페이지를 150 DPI PNG로 렌더링
rupdf draw -r 150 -o page-%d.png report.pdf

# 읽기 순서 평문 추출 (줄 끝 하이픈을 유지하려면 --keep-hyphens 추가)
rupdf draw -F txt -o report.txt report.pdf

# PII 및 모든 내장 첨부 파일 영구 마스킹 (종료 코드 0 전에 저장 결과 재검증)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF에 포함된 기능

| 영역 | 주요 내용 |
|---|---|
| 🖼️ **렌더링 및 뷰어** | 순수 Rust 소프트웨어 래스터라이저, ICC v2/v4 색상 관리, CMYK 오버프린트, 600+ DPI 밴드 스트리밍(`rupdf raster`), 네이티브 GPU 데스크톱 뷰어(`rupdf-viewer`), 무-프레임워크 WebViewer(`apps/webviewer/`). |
| 🔄 **29+ 입력을 35+ 출력으로** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, 레거시 DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu(`IW44`/`TXTz`/`DIRM`, `JB2` 미지원), OFD, 만화, 15+ 이미지 코덱 지원. `--preset <archive\|print\|web\|rag\|editable>`로 PDF, EPS, SVG, 이미지, 인쇄 스트림, Markdown, Office, EPUB 내보내기. |
| ✍️ **편집, 폼 및 서명** | 불변 스냅샷 편집, 태그 보존 `merge`/`split`/`resize`, AcroForm, `multifill`, XFDF/FDF, 스탬프 및 Bates 번호, PDF/A(`1b`–`4f`) 및 PDF/UA(`1`/`2`) 검증과 베타 쓰기(`rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD, SHA-256 PAdES / Ed25519 서명. |
| 🔍 **텍스트, 표, OCR 및 RAG** | 페이지별 읽기 순서 추출(`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), 5전략 표 탐지, 제목 계층 RAG 청킹(`rupdf chunks`), 트라이그램 및 퍼지 검색, 오프라인 순수 Rust OCR(`ocrs`/`rten`), 21종 바코드. |
| 🔐 **진짜 마스킹 및 보안 강화** | 콘텐츠 스트림, 픽셀, 링크 대상, 스트림 폼, OCG, 페이지 레이블, JPEG 메타데이터 및 모든 첨부 파일을 제거하고 문자열, 비표준 PDF 이름, 스트림을 저장 후 필수 검증합니다. 워크스페이스 전역 `#![forbid(unsafe_code)]`, `--timeout`, `--strict-warnings`. |
| 🧩 **모듈형 크레이트, MCP 및 SDK** | 통합 `rupdf` 크레이트(7개 가산 Cargo 피처), 경량 `ruoffice` 크레이트, 44개 하위 명령 CLI(`rupdf`, `pdfua` 및 `raster` 포함), 11개 도구 샌드박스 MCP(`rupdf-mcp`), C11, C++20, .NET 8, Python(`pyrupdf`), Java/Android, iOS/Swift, `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 독립 벤치마크 (`v0.1.0-beta.5`, 2027년 1월 1일)

독립 감사가 2027년 1월 1일 배포된 **`v0.1.0-beta.5`** 바이너리를 측정했습니다(AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, 별도 표기가 없으면 렌더링 단일 스레드). 전체 표와 `v0.1.0-beta.6` 수정 내역은 [벤치마크 및 검증](../benchmarks/index.md), 제한 사항은 [알려진 제한](../reference/known-limits.md)에서 확인하세요.

| 벤치마크 | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | 참고 및 `v0.1.0-beta.6` 업데이트 |
|---|---|---|---|---|
| **혼합 파일** (신규 40 / 기존 40, 파일당 1회 실행) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | 8개 속도 열 모두 총합 1위. 순수 작업 시간 `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **장문 문서** (신규 10 / 기존 12, 파일당 1회 실행) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | 순수 작업 시간 `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **멀티스레드** (300페이지, 8스레드, CLI) | **`2.6 s`** | `9.8 s` | 단일 스레드 | 1스레드 `8.3 s` 대 MuPDF `14.5 s`. 신규 40개 RAM이 **`27 MB`** 일반 / **`49 MB`** 최대로 감소 |
| **텍스트 속도** (신규 40 / 기존 40) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | 기본 멀티스레드. 단일 스레드 `-T 1` `1.31 s` 대 MuPDF `1.42 s` |
| **시각 정확도** (신규 241 / 기존 2,136페이지) | **`0 / 430`** / 회귀 `0` | `4 / 442` | `0 / 435` | 신규 GovDocs1 이상치 `0`건 (Poppler `17 / 453`), 기존 2,136페이지 회귀 `0`건 |
| **텍스트 정확도** (웹 254 / 논문 15, 단어 및 순서) | `97.66%` / `94.13%` 및 `95.46%` / `96.55%` | `97.11%` / `97.93%` 및 `94.13%` / `98.17%` | `97.85%` / **`98.22%`** 및 `94.28%` / `98.06%` | `--keep-hyphens` 적용 시 웹 단어 **`97.98%`** (순서 `94.16%`). 웹 순서도 `93.57%`에서 `94.13%`로 상승 |
| **손상된 PDF** (신규 손상 5,800건) | **`0` 크래시 / `0` 멈춤** (`5,025` 열림) | `0` 크래시 (`4` &gt;15 s) | `0` 크래시 (`4` &gt;15 s) | `87%` 열림 (hayro `1,115` 크래시, Poppler `7` &gt;15 s). RuPDF만 연 파일 중 `45%`는 경고와 함께 빈 페이지 |
| **마스킹 및 서명** (63곳 / 18서명) | **`0` 유출** (`54` 제거, `9` 거부), `17/18` 서명 | — | — | 63곳 모두 유출 없음. `clean -S` CFF가 MuPDF와 Poppler에서 픽셀 일치. 꼬리 데이터 추가 서명 1건은 범위 주석과 함께 수락 (`pyHanko`와 동일) |
| **인쇄 색상** (CMYK 500패치, CIE76) | 평균 **`1.6`** (`beta.4` `4.0`) | 평균 **`0.2`** | 평균 `0.7` | 평균 오차가 `4.0`에서 **`1.6`**으로 개선 (Poppler `5.0`). `beta.6` CI는 `1.418` (`K=100%` `1.210`) 유지 |
| **PDF/A 및 PDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 및 **`76/84`** UA-2 (`0` 오탐), `1,168/1,333` PDF/A | — | — | 소형 페이지 `36/37` 및 `55/62`, 실제 문서 `13/158` (`-O` 사용 시 `57/158`). `beta.6`에서 `W-01`–`W-14` 수정 (재감사 대기) |
---

<a id="cli-and-sdks"></a>

## 💻 빠른 코드 예제

### Rust (`rupdf` & `ruoffice`, Edition 2024, MSRV 1.93)

베타 기간에는 아직 crates.io에 게시되지 않았으므로 고정된 Git 릴리스 태그를 사용하세요:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
# 최소 PDF 전용 빌드:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
# 경량 Office 전용 크레이트 (JS, OCR, 바코드 의존성 없음):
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
| **Java, Android & iOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java, Android & iOS](../reference/java-android.md) |
| **타 도구에서 마이그레이션** | 나란히 비교하는 CLI 및 API 표 | [MuPDF에서 전환](../migration/from-mupdf.md) · [PDFium / Poppler / qpdf에서 전환](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 보안 및 안전성

- **100% 안전한 Rust 엔진.** 20개 워크스페이스 크레이트 전체가 `#![forbid(unsafe_code)]`를 강제하며 `cargo deny`가 코어 엔진, CLI, MCP, WebAssembly에서 `cc`, `cmake`, `bindgen`을 차단합니다.
- **유계 리소스 및 엄격 경고.** 강력한 `Limits`, 평면 및 중첩(`1,000,000`) Form XObject 상한과 `4,096` 지수 재귀 가드, `--timeout <secs>`, `--max-form-expansions`, `--strict-warnings`가 적대적 입력으로부터 서버를 보호합니다.
- **검증된 마스킹 및 비공개 신고.** `rupdf redact`는 콘텐츠 스트림, 픽셀, 링크 대상, 스트림 폼 값, OCG 이름, 페이지 레이블, JPEG 메타데이터 및 `--scrub-attachments`의 모든 첨부 파일을 제거합니다. 종료 `0` 전에 문자열, 비표준 PDF 이름, 스트림을 다시 열어 검증합니다. 취약점은 [`SECURITY.md`](../../SECURITY.md)로 비공개 신고하고 [보안 및 안전 모델](../reference/security-and-safety.md)을 참고하세요.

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
