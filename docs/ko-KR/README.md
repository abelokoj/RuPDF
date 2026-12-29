<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>언어:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### 빠르고. 안전하며. 순수 Rust로.

C/C++ 엔진 의존성 제로로 순수 Rust에서 처음부터 구축한 독립 구현 100% 메모리 안전(`#![forbid(unsafe_code)]`) 멀티포맷 문서 엔진입니다. 모듈형 `rupdf` 및 `ruoffice` 크레이트를 통해 PDF, Office, 전자책, EPS, SVG, OCR, 바코드, 영구 마스킹(Redaction), 전자서명, RAG를 모두 다룹니다. 워크스페이스에는 43개 하위 명령 CLI, 네이티브 GPU 데스크톱 뷰어, 브라우저 WebViewer, 샌드박스형 MCP 서버, 6개 네이티브 언어 바인딩이 함께 포함됩니다.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android, and WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Status"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Input and 35+ Output Formats"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="문서"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="License AGPL-3.0-or-later"></a>

<a href="#why-it-exists">개발 배경</a> · <a href="#overview">개요</a> · <a href="#independent-benchmarks">벤치마크</a> · <a href="#download">다운로드</a> · <a href="#the-tour">기능 둘러보기</a> · <a href="#security-and-safety">보안</a> · <a href="#cli-and-sdks">CLI &amp; SDK</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">직접 빌드</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.2 다운로드"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="문서 읽기"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 개발 배경

신뢰할 수 없는 PDF, Office 문서, 폰트, 내장 이미지는 현대 소프트웨어에서 가장 위험도가 높은 파서 공격 표면 중 하나입니다. 그럼에도 대부분의 문서 처리 파이프라인은 여전히 수십 년 된 C/C++ 렌더링 라이브러리와 별도의 Office 변환 및 OCR 런타임을 이어 붙여 사용합니다. 또한 겉면만 검은 상자로 덮는 취약한 마스킹과, 멀티코어 서버 및 WebAssembly에 맞지 않는 스레드별 컨텍스트 잠금에 의존하고 있습니다.

**RuPDF**는 완전히 새로운 길을 택했습니다. 모든 파서, 이미지 코덱, ICC 색상 파이프라인, OpenType 셰이퍼, 소프트웨어 래스터라이저, Office/전자책 레이아웃 엔진, 바코드 코덱, OCR 런타임, 암호화 서명기가 `#![forbid(unsafe_code)]`가 적용된 단일 순수 Rust 워크스페이스 안에 통합되어 있습니다. 이 엔진은 C/C++ 의존성이 전혀 없으며 `Send + Sync` 불변 문서 스냅샷을 제공합니다. 이 하나의 엔진이 43개 하위 명령의 멀티콜 CLI, 네이티브 GPU 데스크톱 뷰어, 브라우저 WebViewer, 샌드박스형 MCP 서버, 모듈형 Rust 크레이트(`rupdf` 및 `ruoffice`), 그리고 6개의 네이티브 언어 바인딩을 구동합니다.

> **베타 상태(`v0.1.0-beta.2`):** RuPDF의 렌더러, 손상 파일 복구, 영구 마스킹(Redaction) 엔진, 전자서명 검증기는 2026년 12월 28–29일 MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf, pyHanko와 독립 감사로 비교 검증되었습니다. 공개 API와 PDF/A 적합성 검사는 아직 성숙 중이며 crates.io, PyPI(`pyrupdf`), npm, NuGet 패키지는 아직 배포되지 않았습니다. 법적 효력이 있는 PDF/A 아카이브 인증에는 외부 [`veraPDF`](https://verapdf.org/)를 함께 실행하시기 바랍니다.

---

<a id="overview"></a>

## 🚀 개요

RuPDF는 고정 레이아웃 문서, 리플로우 전자책, 최신 및 레거시 Office 문서(HWPX 포함), 벡터 그래픽, 래스터 이미지를 하나의 스레드 안전 순수 Rust 파이프라인으로 통합합니다. 모든 기능은 C/C++ 빌드 툴체인 없이, 그리고 은밀한 네트워크 호출 없이 완전히 오프라인으로 동작합니다.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++급 안전한 속도</h3><p>PDF 572개에서 단독 시각 이상치율 <b>0.21%</b>로 PDFium·hayro와 동률이며, 손상 파일 5,000개에서 <b>0 크래시</b>를 기록했습니다. 1,200페이지 장편 서적에서 MuPDF·PDFium과 동률(순수 작업 <code>27.7 s</code>)이며 8스레드에서 MuPDF CLI보다 <b>~2.5&times; 빠릅니다</b>.</p></td>
<td width="33%" valign="top"><h3>🔐 보안과 진짜 마스킹</h3><p>워크스페이스 전역 <code>#![forbid(unsafe_code)]</code> 및 무-C/C++ 엔진 정책, 해석 시점 <code>Limits</code>/<code>--timeout</code> 제한, 기본 모드 <b>36/39</b>개 은닉 위치 제거(<code>beta.2</code>에서 <code>/AF</code> 정리 및 저장 후 스캔 추가), <b>16/16</b>개 서명 위변조 공격 탐지.</p></td>
<td width="33%" valign="top"><h3>🖥️ 하나의 엔진을 어디서나</h3><p><b>29+</b> 입력을 <b>35+</b> 출력(PDF, Office, EPS, 전자책, OCR, 21종 바코드)으로 변환, 모듈형 <code>rupdf</code> 및 경량 <code>ruoffice</code> 크레이트, 43개 하위 명령 CLI, GPU 데스크톱 뷰어, WebViewer, MCP 서버, 6개 네이티브 SDK.</p></td>
</tr>
</table>

### ✨ RuPDF에 포함된 기능

| 영역 | 주요 기능 |
| :--- | :--- |
| 🖼️ **렌더링 및 뷰어** | 정밀 면적 커버리지 소프트웨어 래스터라이저, ICC v2/v4 색상 관리, CMYK 및 별색 오버프린트, 600+ DPI 밴드 스트리밍(`rupdf raster`), 네이티브 `wgpu` + `winit` + `AccessKit` GPU 데스크톱 뷰어(`rupdf-viewer`), 스타터 브라우저 WebViewer(`apps/webviewer/`). |
| 🔄 **범용 포맷 변환** | **29+ 입력 포맷**(PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, 레거시 DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, 만화 아카이브, 15+ 이미지 코덱)을 **35+ 출력**으로 변환하며 원플래그 프리셋(`--preset archive\|print\|web\|rag\|editable`) 지원. |
| ✍️ **편집, 서명 및 영구 마스킹** | 불변 스냅샷 `Edit`/`History`, AcroForm 및 XFDF/FDF/`multifill` 일괄 채우기, 제거 가능한 스탬프 및 Bates 번호, PAdES(`B-B`/`B-T`/`B-LT`/`B-LTA`) 및 Ed25519 서명, Factur-X/ZUGFeRD 전자송장, `--scrub-attachments`를 지원하는 진정한 콘텐츠 스트림 마스킹. |
| 🔍 **텍스트, 표 및 RAG** | 읽기 순서 및 콘텐츠 스트림 순서(`--order stream`) 추출, 5전략 점수 기반 표 탐지, 제목 계층을 보존하는 RAG 청킹(`rupdf chunks` 및 `tsv`, `hocr`, `alto`, `exact-html`), 트라이그램 및 OCR 퍼지 검색, MathML/차트/키-값 추출(`rupdf intel`). |
| 🏷️ **OCR 및 21종 바코드** | 순수 Rust 오프라인 신경망(`ocrs`/`rten` 및 Safetensors) 선택적 OCR로 검색 가능한 `ocr.pdf` 생성, 기울어짐 및 노이즈 복원 폴백이 내장된 21종 전체 ISO/IEC·SMPTE 1D/2D 바코드 인코딩/디코딩. |
| 🧩 **모듈형 크레이트 및 SDK** | `rupdf`의 7개 가산 Cargo 피처 + 경량 `ruoffice` Office 크레이트, 43개 하위 명령 멀티콜 CLI, 11개 도구의 샌드박스형 MCP 서버(`rupdf-mcp`), C11, C++20, .NET 8, Python(`pyrupdf` `abi3-py39`), Java, Android 4-ABI AAR, Apple iOS/macOS XCFramework, `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 독립 벤치마크

독립 감사는 2026년 12월 29일에 `v0.1.0-beta.1` 릴리스 바이너리를 측정했습니다(AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI 비압축 출력, 3회 실행 중앙값, 장편 서적은 2회 실행). 아래 표에는 **순수 작업 시간**(시작 시간 제외)과 **파일당 1회 시작** 수치를 모두 보고합니다. 이 파일들은 12월 28일 기준 미공개였으며 이후 감사 결과가 `v0.1.0-beta.2` 수정에 반영되었으므로, 향후 릴리스는 별도 보관된 신규 코퍼스로 평가합니다. 신뢰 구간, 유의 사항 및 CI 게이트는 [벤치마크 및 검증](../benchmarks/index.md)을 참조하세요.

| 벤치마크 | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | 기타 엔진 |
|---|---|---|---|---|
| **시각적 정확도** (GovDocs1 + SafeDocs PDF 572개, 1,031페이지, 단독 이상치율, 낮을수록 우수) | **`0.21%`** (2/952페이지, MuPDF 일치율 **98.9%**) | `0.41%` (4/965페이지) | `0.21%` (2/967페이지) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973페이지) |
| **장편 서적** (12권 &times; 100페이지 = 1,200페이지, 순수 작업만) | `27.7 s` (동률) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **혼합 파일, 순수 작업** (40개 파일 &le;8페이지, 시작 시간 제외) | `11.7 s` (MuPDF 대비 `1.13x`, PDFium 대비 `1.04x`) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **혼합 파일, 파일당 1회 시작** (40개 파일 &le;8페이지, 시작 시간 포함) | `12.0 s` (MuPDF 대비 `1.13x`, PDFium 대비 `0.82x`) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **시작 시간** (빈 페이지 / 미임베드 폰트 스캔) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **멀티스레드** (8스레드, 300페이지, 3회 중앙값, CLI 전용) | **`3.7 s`** (MuPDF CLI 대비 **~2.5&times; 빠름**) | `9.0 s` | 단일 스레드 | 1스레드 `9.6 s` vs MuPDF CLI `13.0 s` (MuPDF 라이브러리 호출자는 페이지를 직접 병렬화 가능) |
| **손상된 PDF** (무작위 손상 파일 5,000개) | **`0` 크래시 / `0` 멈춤** (`4,330`개 열림, `670`개 안전 거부) | `0` 크래시 (`2,919`개 열림) | `0` 크래시 (`2,892`개 열림, `1`개 &gt;15 s) | Poppler `1` 크래시 (`2`개 &gt;15 s), hayro `986` 크래시. RuPDF만 연 260개 중 37%는 경고와 함께 빈 페이지로 렌더링 |
| **악성 DoS 최대 렌더링 메모리** (적대적 파일 16개) | **`532 MB`** | — | `5.1 GB` | 일반 40개 파일 평균 메모리: RuPDF `31 MB` vs MuPDF/PDFium `24 MB`, Xpdf `20 MB` |
| **마스킹 철저도** (은닉 위치 39곳, 기본 모드) | **`36 / 39`** 제거 *(`--scrub-attachments` 미사용)* | — | — | PyMuPDF 기본 `19 / 39`, 추가 정리 `25 / 39`. `beta.2`에서 `/AF` 정리 수정 및 저장 후 검증 추가 |
| **서명 위변조 탐지** (위조/변조 공격 16종) | **`16 / 16`** 탐지 | — | — | `pyHanko 0.38.2`와 동일 (`21/21` 정상 + 위변조) |

---

<a id="download"></a><a id="install"></a>

## 📥 다운로드 및 설치

GitHub Actions 자동 빌드([`release.yml`](../../.github/workflows/release.yml))가 클린 Debian 12, Node 22, JVM 17, Python 컨슈머 스모크 테스트를 통과한 **`v0.1.0-beta.2`**의 검증된 아티팩트와 `SHA256SUMS.txt`를 **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**에 게시합니다:

| 플랫폼 / 대상 | 패키지 형식 (`v0.1.0-beta.2`) | 비고 |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` 및 `.zip`, 전용 `RuPDF-Viewer-*.msi`/`.zip`, 공유 `rupdf-c-sdk-*.zip` 및 정적 `rupdf-c-static-*.zip` | 멀티콜 `rupdf.exe` + `rupdf-raster.cmd` 심 + `rupdf-mcp.exe` (`VERSIONINFO` 및 릴리스 날짜 내장). Winget 및 Scoop 템플릿 포함 |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, 공유 및 정적 C/C++ SDK `.tar.gz` | 네이티브 Apple Silicon, Intel, Universal2 빌드. `packaging/homebrew/`에 Homebrew formula &amp; cask 템플릿 제공 |
| **Linux** (`x86_64`, `aarch64`, 정적 `musl`, `i686`, `armv7`) | CLI 및 전용 `rupdf-viewer` `.tar.gz`, `.deb`, `.rpm`, 공유 및 정적 C/C++ SDK `.tar.gz` | 데스크톱 빌드는 `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10)를 대상으로 하며 의존성 없는 정적 `musl` 바이너리도 제공합니다. AppImage 및 Flatpak 템플릿 포함 |
| **Apple iOS &amp; macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM 패키지(`Package.swift`, iOS·Simulator·macOS용 `RuPDF.xcframework`, `opt-level = "s"`), Swift 래퍼, SwiftUI 샘플 |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | 4개 ABI 전체 포함(`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + 제로카피 `AndroidDrawDevice` + Jetpack Compose 샘플 |
| **언어별 패키지** | Python `pyrupdf` `cp39-abi3` wheel + 클린 sdist, `.NET 8` 멀티 RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (번들 네이티브 자동 추출) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Linux/macOS/Windows용 사전 빌드. 모든 다운로드 파일은 `SHA256SUMS.txt`로 무결성 검증 가능 |

### Rust (Cargo, Edition 2024, MSRV 1.93)

베타 기간 중에는 아직 crates.io에 게시되지 않았으므로 고정된 Git 릴리스 태그를 지정해 의존하세요:

```toml
[dependencies]
# 전체 엔진 (기본 피처: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# 최소 PDF 전용 빌드 (가산적 피처, 불필요한 기능 제외):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# 경량 Office 전용 형제 크레이트 (JS, OCR, 바코드 의존성 없음):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

크로스 컴파일 플래그, Android `cargo-ndk` 빌드 및 `packaging/` 패키지 매니저 템플릿은 전체 [설치 가이드](../getting-started/installation.md)를 참고하세요.

---

<a id="the-tour"></a>

## 🧭 기능 둘러보기

### 📄 렌더링, 편집 및 표준

- **안전한 Rust로 구현한 C/C++급 렌더링.** 고정소수점 DDA 스캔라인 스테핑, 락프리 `OnceLock` 폰트 윤곽선 캐시, 2,048슬롯 L1 글리프 캐시, 전체 페이지 직접 스트리밍(`PdfDocument::interpret_into`)이 빠른 렌더링을 유지합니다. 파이프라인은 8비트/16비트 RGB, 그레이스케일, CMYK, ICC 소프트 프루핑, 오버프린트, 소프트 마스크, OpenType SVG/COLR 컬러 글리프를 지원합니다.
- **스냅샷 히스토리를 갖춘 불변 PDF 편집.** 불변 스냅샷을 통해 생성, 병합, 양면 스캔 교차 정렬, 분할, 크롭, 포스터 타일링, 선형화(`clean -l`), 폰트 서브셋팅, 평탄화(`bake`)를 수행합니다. AcroForm 위젯 편집, CSV/JSON 일괄 채우기(`multifill`), FDF/XFDF 교환, 제거 가능한 태그형 스탬프·워터마크·머리글/바닥글·Bates 번호도 지원합니다.
- **아카이브 표준, 전자송장 및 암호화 서명.** PDF/A(`1b`–`4f`), PDF/UA(`1`/`2`), PDF/X(`1a`/`3`/`4`) 검증 및 변환을 수행하고, Factur-X, ZUGFeRD 또는 XRechnung XML 송장과 `/Collection` 포트폴리오를 임베딩합니다. SHA-256 PAdES(`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP, ISO/TS 32004 `/MAC` 서명 및 검증을 지원합니다.

### 🔄 범용 변환, Office 및 EPS

- **29+ 입력 포맷을 35+ 출력으로.** 단일 `Document` API로 고정 레이아웃, 리플로우 문서, 아카이브, 이미지, Office 문서를 엽니다. PDF, EPS, SVG, PNG, JPEG, JP2, 멀티페이지 TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX, EPUB으로 내보내거나 `rupdf convert --preset <archive|print|web|rag|editable>`로 목적별 기본값을 선택합니다.
- **유계 순수 Rust EPS 읽기 및 쓰기.** `DocumentFormat::Eps`는 제한된 PostScript 그래픽 서브셋(`copy` 및 단계·깊이 상한이 있는 제어 흐름을 지원하며 미지원 연산자 이름을 명시)으로 ASCII `%!PS-Adobe-` EPSF와 바이너리 DOS EPS 헤더를 디코딩합니다. `OutputFormat::Eps`는 정확한 `%%BoundingBox` 및 `%%HiResBoundingBox`가 포함된 표준 `%!PS-Adobe-3.0 EPSF-3.0`을 출력합니다.
- **경량 `ruoffice` 크레이트, HTML `Story`, Mustache 템플릿.** DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX 또는 레거시 Office만 필요하다면 `ruoffice`로 JS·OCR·바코드 의존성을 제거할 수 있습니다. `Story`로 HTML5/CSS/Taffy에서 페이지네이션된 PDF를 생성하거나 `rupdf template`로 Mustache HTML 및 Word `.docx` 템플릿을 채웁니다.

### 🔍 텍스트 추출, OCR 및 바코드

- **정렬 모드를 선택할 수 있는 구조화 텍스트 추출.** `ReadingOrder::Automatic`, `Layout`, `Tags` 또는 원본 콘텐츠 스트림 순서(`--order <auto|stream|layout|visual|tags>`)로 의미 텍스트, 스타일, 정밀 문자 쿼드를 추출합니다. 버전 `0.1.0-beta.2`는 공백 및 점 글리프 보존, 자간 추적, 기준선 행 결합, 페이지별 평문 정렬을 추가했습니다.
- **표, RAG 청크 및 문서 인텔리전스.** 5전략 점수 기반 표 탐지(`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`)와 제목 계층이 포함된 RAG 청킹(`rupdf chunks` 및 `tsv`, `hocr`, `alto`, `exact-html`)을 실행합니다. 영구 트라이그램 및 OCR 퍼지 검색(`rupdf grep`)과 레이아웃·차트-표 변환·키-값·MathML 추출(`rupdf intel`)을 제공합니다.
- **오프라인 순수 Rust OCR 및 21종 바코드.** 자동 다운로드 없이 로컬 `.rten`(`ocrs`/`rten`) 또는 Safetensors 신경망 가중치로 스캔 페이지와 이미지 영역을 검색 가능한 `ocr.pdf`로 변환합니다. 기울어지거나 노이즈가 있는 스캔을 위한 자동 기울기 보정·잡음 제거 폴백과 함께 21종 전체 ISO/IEC·SMPTE 1D/2D 바코드를 인코딩하고 디코딩합니다.

### 🖥️ 데스크톱 뷰어, WebViewer 및 MCP

- **네이티브 GPU 데스크톱 뷰어(`rupdf-viewer`).** 크로스 플랫폼 `wgpu`, `winit`, `AccessKit` 멀티탭 뷰어로 유계 LRU 타일 캐시, 사진 색상 보존 다크 모드, 듀얼톤 틴트, 나이트 라이트를 제공합니다. SyncTeX 순방향/역방향 검색, 점진적 HTTPS 범위 로딩, 대화형 인쇄 옵션(`PrintOptions`), 주석, AcroForm, 사용자 정의 JSON 키맵도 지원합니다.
- **무-프레임워크 브라우저 WebViewer(`apps/webviewer/`).** `@rupdf/wasm`과 Web Worker `RenderPool` 기반의 다크/라이트 브라우저 뷰어로 드래그 앤 드롭, 썸네일, 확대/축소, 검색 하이라이트, 텍스트 복사, PNG 내보내기, 메타데이터/개요 드로어를 제공합니다.
- **샌드박스형 MCP 서버(`rupdf-mcp`) 및 멀티콜 CLI(`rupdf`).** 엄격하게 정규화된 `AllowedRoot` 샌드박스 안에서 JSON-RPC 2.0 stdio로 11개 문서 도구를 노출합니다. 43개 하위 명령의 멀티콜 `rupdf` 바이너리(`rupdf raster` 및 샌드박스형 `rupdf run` JS 스크립팅 포함)로 파이프라인을 자동화합니다.

<a id="security-and-safety"></a>

### 🔒 보안 및 안전성

워크스페이스의 모든 계층에서 신뢰할 수 없는 문서를 적대적 입력으로 취급합니다.

- **컴파일 타임 메모리 안전과 무-C/C++ 엔진 정책.** 20개 워크스페이스 크레이트 전체에 `#![forbid(unsafe_code)]` 및 `#![forbid(unsafe_op_in_unsafe_fn)]`를 강제하고, `cargo deny`로 코어 엔진·CLI·MCP·WebAssembly 타깃에서 `cc`, `cmake`, `bindgen`을 차단합니다.
- **강력한 리소스 상한, 타임아웃 및 엄격 경고.** `Limits`와 `CancelToken`이 디코딩 스트림, 사전 할당 이미지 해상도 및 압축비, 해석 시점 Form XObject 확장, 디스플레이 이벤트, 페이지당 문자 수, 재귀 깊이, JS 실행량을 제한합니다. CLI 전역 `--timeout <secs>` 워치독 취소와 `--strict-warnings`는 빈 손상 페이지, 빈 `.xlsx` 출력, 만료된 서명 인증서, AVIF 같은 미지원 디코더가 조용히 통과하지 않도록 방지합니다.
- **진짜 영구 마스킹과 안전한 암호화 기본값.** `rupdf redact`는 콘텐츠 스트림을 재작성하고 래스터 픽셀을 제거하며 둥근/직선 따옴표와 대시를 정규화합니다. `uninspected_attachments`(문서 및 페이지 `/AF` 파일 포함)를 경고하며 `--scrub-attachments`로 첨부 링크와 기반 `/EF` 스트림을 제거합니다. 저장 후 필수 재열기 스캔에서 마스킹 대상 용어가 하나라도 남으면 출력 파일을 삭제하고 종료 코드 `3`으로 종료합니다. `rupdf clean`에 `-E` 없이 `-U` 또는 `-O`를 전달하면 안전하게 `aes-256`이 기본 적용됩니다(`aes-256-gcm`은 서드파티 뷰어 호환성이 제한된 실험적 ISO/TS 32003 확장으로 안내).
- **지속적 퍼징, 소크 테스트 및 취약점 신고.** `fuzz/fuzz_targets/`의 13개 libFuzzer 타깃, CI 2,500회 fuzz-smoke 게이트, 1,000문서 소크 게이트, 그리고 무작위 손상 PDF 5,000개 대상 `0` 크래시를 달성했습니다. 자세한 내용은 [보안 및 안전 모델](../reference/security-and-safety.md)을 참조하거나 [`SECURITY.md`](../../SECURITY.md)를 통해 비공개로 취약점을 신고하세요.

<details>
<summary><b>20개 워크스페이스 크레이트 상세 목록</b></summary>

<br>

20개의 `#![forbid(unsafe_code)]` 순수 Rust 크레이트(Edition 2024, MSRV 1.93)가 깔끔하고 감사 가능한 단일 워크스페이스를 이룹니다:

| 크레이트 | 역할 |
|---|---|
| `crates/rupdf` | 통합 `Send + Sync` 멀티포맷 파사드(`Document`, `Page`, `RenderConfig`, `ConversionPreset`, 라이터, 비교, 검증, 리플로우) + 7개 가산 Cargo 피처 |
| `crates/ruoffice` | 경량 순수 Rust Office 파사드(`OfficeDocument`, `OfficePage`, 템플릿, 선택적 `pdf-export`), JS, OCR, 바코드 의존성 없음 |
| `crates/core` | 기하학(`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat`(29+), 아카이브(`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | 스트림 필터(Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, 예측기), 15+ 이미지 디코더, 순수 Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 프로파일 관리, Device/Calibrated/Lab/Indexed/Separation/DeviceN 색 공간, 소프트 프루핑, 오버프린트 |
| `crates/font` | OpenType/TrueType/CFF/Type 1 파싱, HarfRust 셰이핑, Adobe CJK CMap, 폰트 서브셋팅, 컬러 글리프(`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | 스텝·메모리·재귀 예산이 적용된 샌드박스 JavaScript 런타임(`boa_engine`) |
| `crates/display` | 포맷 독립 `Device` 프로토콜, `DisplayList` 기록/재생, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | 독립 PDF 1.0–2.0 파서, XRef 복구, 불변 `Edit`/`History`, 인터프리터, AcroForm, 영구 마스킹, PAdES 서명, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` &amp; `Book` 페이지네이션, 전자책(EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office, 고정 포맷(XPS/SVG/EPS/DjVu/OFD/CBZ/이미지), 템플릿, XFA |
| `crates/render` | 정밀 면적 커버리지 소프트웨어 래스터라이저, `Pixmap`, 밴드 스트리밍, 고밀도 글리프/윤곽선 캐싱, 타일 분할 |
| `crates/stext` | 구조화 텍스트 추출(`TextPage`), 읽기 순서 재구성, 5전략 점수 기반 표 탐지, 정확/정규식/퍼지 검색, 트라이그램 `SearchIndex`, MathML |
| `crates/output` | 34종 비-PDF 라이터(래스터, 멀티페이지 TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Radon 기울기 보정 및 미디언 잡음 제거 폴백을 갖춘 21종 전체 1D/2D 순수 Rust 바코드 코덱 |
| `crates/ocr` | 순수 Rust 선택적 OCR(`ocrs`/`rten` + Safetensors), 기울기 보정/이진화, `ocr.*` 출력, 레이아웃/차트/KV 문서 인텔리전스 |
| `crates/cli` | 43개 하위 명령 멀티콜 `rupdf` CLI(`rupdf raster` 및 `rupdf run` JS 호스트 포함) + 독립 실행형 `rupdf-raster` 바이너리 |
| `crates/viewer` | 크로스 플랫폼 GPU 데스크톱 뷰어(`wgpu` + `winit` + `AccessKit`), 탭, 다크 모드, SyncTeX, HTTPS 스트리밍, 인쇄 대화상자 지원 |
| `crates/mcp` | `AllowedRoot` 샌드박스 도구 11개를 노출하는 Model Context Protocol(MCP) JSON-RPC 2.0 stdio 서버 |
| `crates/parity` | 차분 패리티 하네스, 1,017 PDF 와일드 코퍼스 러너, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, 소크, CI 벤치마크 |
| `crates/xtask` | 워크스페이스 검증, 외부 코퍼스 수집 및 자동화 작업 |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI 및 SDK

### CLI (`rupdf` &amp; `rupdf raster`)

```bash
# 메타데이터 확인 및 1~3페이지 150 DPI 렌더링
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# 원플래그 프리셋(archive | print | web | rag | editable) 및 EPS 변환
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# 협력적 타임아웃 및 엄격 경고와 함께 스트림 순서로 서버 안전 텍스트 추출
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# 영구 PII 마스킹 + 내장 첨부 파일 제거 (0건 일치 또는 미검사 파일 잔존 시 종료 코드 3)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# 멀티콜 `rupdf raster`를 이용한 600 DPI 밴드 프린터 래스터화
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

### Python (`pyrupdf`)

RuPDF의 공식 Python 패키지는 **`pyrupdf`**입니다(PyPI의 무관한 별도 프로젝트인 `rupdf`가 아닙니다). GitHub Releases에서 릴리스 wheel을 설치하거나 PyPI 배포가 활성화되면 `pip install pyrupdf`로 설치하세요:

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
<summary><b>6개 언어 바인딩 및 WebViewer 빠른 참조</b></summary>

<br>

| 생태계 | 경로 및 패키지 | 빠른 빌드 / 설치 | 가이드 |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, GIL 해제 `abi3-py39`) | `pip install pyrupdf-*.whl` 또는 `cd bindings/python && maturin develop --release` | [Python 레퍼런스](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM &amp; TS 레퍼런스](../reference/wasm-typescript.md) |
| **브라우저 WebViewer** | `apps/webviewer/` (무-프레임워크 스타터 뷰어) | `cd apps/webviewer && npm install && npm start` | [WASM &amp; TS 레퍼런스](../reference/wasm-typescript.md) |
| **Apple iOS &amp; macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + SwiftUI 샘플) | 압축 해제한 `rupdf-*-apple-xcframework`를 Swift Package 의존성으로 추가 | [Java, Android &amp; iOS](../reference/java-android.md) |
| **Android &amp; JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | `rupdf-*-android.aar`를 `app/libs/`에 복사하거나 `cd bindings/java && ./gradlew test` | [Java, Android &amp; iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [C, C++ &amp; C# 레퍼런스](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, 헤더 전용 `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ &amp; C# 레퍼런스](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>RuPDF는 C 또는 C++ 라이브러리를 링크하나요?</b></summary>
<br>
코어 엔진, CLI, MCP 서버, WebAssembly 빌드의 어디에도 C나 C++ 라이브러리를 컴파일하거나 링크하지 않습니다. CI는 모든 푸시마다 <code>cargo deny</code>로 이를 강제 검증합니다(<code>deny.toml</code>이 데스크톱과 <code>wasm32-unknown-unknown</code> 타깃에서 <code>cmake</code>, <code>bindgen</code>, <code>cc</code>를 금지하며, Linux 데스크톱 <code>rupdf-viewer</code>의 Wayland 윈도잉에만 단일 범위 예외를 둡니다).
</details>

<details>
<summary><b>Cargo 피처나 <code>ruoffice</code>로 의존성을 줄일 수 있나요?</b></summary>
<br>
네. 최상위 <code>rupdf</code> 크레이트는 7개의 가산 피처 플래그(<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>)를 제공하며, 기본 활성화되고 CI에서 <code>--no-default-features</code> 빌드도 검증합니다. JS, OCR, 바코드 없이 Office 문서와 템플릿만 필요하다면 경량 <code>ruoffice</code> 크레이트(선택적 <code>pdf-export</code>)를 직접 사용할 수 있습니다. DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX 및 레거시 DOC/XLS/PPT를 지원합니다.
</details>

<details>
<summary><b>MuPDF, PDFium, Poppler와 비교하면 어떤가요?</b></summary>
<br>
GovDocs1 및 SafeDocs 웹 PDF 572개(1,031페이지)에서 RuPDF는 단독 시각 이상치율 <code>0.21%</code>와 MuPDF 일치율 <code>98.9%</code>를 기록했습니다. PDFium·hayro와 동률이며 MuPDF 1.28.7(<code>0.41%</code>)과 Poppler(<code>1.54%</code>)보다 우수합니다. 12권 &times; 100페이지 장편 서적(순수 작업 시간)에서는 MuPDF 및 PDFium과 동률을 기록했습니다(<code>27.7 s</code> vs <code>27.8 s</code>, <code>28.1 s</code>). 40개 혼합 파일에서는 순수 작업 시간에서 MuPDF와 PDFium이 소폭 앞섰으며(<code>11.0 s</code>와 <code>10.7 s</code> vs RuPDF <code>11.7 s</code>), 파일당 시작 기준에서는 RuPDF가 PDFium을 앞섰습니다(<code>12.0 s</code> vs <code>13.4 s</code>). 8스레드에서는 MuPDF CLI보다 ~2.5&times; 빠르며(<code>3.7 s</code> vs <code>9.0 s</code>, CLI 전용), 손상 PDF 5,000개에서 <code>0</code> 크래시를 기록했습니다. 전체 데이터와 주의 사항은 <a href="../benchmarks/index.md">벤치마크 및 검증</a>을 참고하세요.
</details>

<details>
<summary><b>RuPDF의 PDF/A 검증기만으로 법적 효력이 있는 아카이브 인증이 충분한가요?</b></summary>
<br>
현재로서는 단독으로 충분하지 않습니다. RuPDF 검증기는 구조적 구문과 함께 PDF/A(<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) 및 PDF/UA 규칙(XMP 속성 값 타입과 RDF 컨테이너 종류 포함)을 검사합니다. CI는 전체 공개 <code>veraPDF</code> 코퍼스를 대상으로 정확도를 지속 추적합니다. 문제가 없을 때는 <i>"RuPDF 내장 검사에서 문제가 발견되지 않았습니다"</i>라고 보고합니다. 법적 효력이 있는 아카이브 적합성에는 외부 <a href="https://verapdf.org/"><code>veraPDF</code></a>를 함께 실행하세요.
</details>

<details>
<summary><b>적대적 PDF와 불완전한 마스킹으로부터 서버를 어떻게 보호하나요?</b></summary>
<br>
20개 워크스페이스 크레이트 전체가 <code>unsafe</code> 코드를 금지하고 <code>Limits</code> 및 협력적 <code>CancelToken</code> 예산을 강제합니다. 사전 할당 이미지 픽셀 및 압축비 상한, 해석 시점 Form XObject·디스플레이 이벤트·페이지당 문자 수 상한에 더해 CLI <code>--timeout &lt;secs&gt;</code>와 <code>--strict-warnings</code>를 지원합니다. 적대적 DoS 파일 16개에서 RuPDF의 렌더링 최대 메모리는 <code>532 MB</code>로 PDFium(<code>5.1 GB</code>)보다 훨씬 낮았습니다. 개인정보 보호에서는 <code>rupdf redact</code>가 기본 모드에서 <code>36/39</code>곳을 제거하며 <code>--scrub-attachments</code>로 <code>/AF</code> 및 <code>/EF</code> 첨부 파일을 제거하고 저장 후 필수 재열기 스캔을 실행합니다. 마스킹 대상 용어가 남거나 일치 항목이 0건이거나 미검사 첨부 파일이 남으면 종료 코드 <code>3</code>을 반환합니다.
</details>

<details>
<summary><b>어떤 플랫폼과 언어 바인딩에 사전 빌드 바이너리가 제공되나요?</b></summary>
<br>
모든 GitHub Release에서 Windows(<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS(<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>), Linux(<code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code>용 <code>glibc 2.35+</code> 및 정적 <code>musl</code>)용 CLI, MCP, Viewer 아카이브 및 설치 프로그램을 제공합니다. 릴리스에는 C/C++ 공유·정적 SDK, Python <code>pyrupdf</code> <code>cp39-abi3</code> wheel, 4-ABI Android AAR, Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Package도 함께 포함됩니다. 멀티 RID .NET 8 NuGet 패키지, 번들 JNI 네이티브를 자동 추출하는 Java JAR, web/bundler/Node용 <code>@rupdf/wasm</code> 타르볼이 전체 매트릭스를 완성합니다.
</details>

<details>
<summary><b>RuPDF의 라이선스는 무엇인가요?</b></summary>
<br>
RuPDF는 <b>GNU Affero General Public License v3.0 or later(<code>AGPL-3.0-or-later</code>)</b> 라이선스로 배포되며, 번들된 URW Base 35 폰트(표준 PostScript/PDF 임베딩 예외 포함)와 일치합니다. 모든 서드파티 Rust 의존성은 <code>deny.toml</code>의 명시적 SPDX 허용 목록으로 검증되며 <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>에 문서화되어 있습니다.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ 직접 빌드

Rust `1.93+`([`rust-toolchain.toml`](../../rust-toolchain.toml)에 `stable` 채널 고정, Edition 2024)가 필요합니다. Rust 라이브러리, CLI, MCP 서버, WebAssembly 빌드에는 C/C++ 컴파일러가 전혀 필요하지 않습니다. Linux 데스크톱에서 `rupdf-viewer`를 컴파일할 때만 시스템 윈도잉 헤더(`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`)를 설치하세요.

```bash
# 멀티콜 CLI, GPU 데스크톱 뷰어 또는 샌드박스형 MCP 서버 설치
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# 전체 워크스페이스 검증: 포맷, clippy (-D warnings), 테스트, 라이선스/정책 검사 및 문서 생성
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>프로젝트 구조</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo 설정 및 별칭
├── .github/
│   └── workflows/              # CI, GitHub Pages 문서, 1,017 PDF 와일드 코퍼스, 퍼징, 릴리스 파이프라인
├── apps/
│   └── webviewer/              # 무-프레임워크 대화형 브라우저 WebViewer (@rupdf/wasm + RenderPool)
├── assets/                     # Folded-Forge R 브랜드 마크 SVG 및 아이덴티티 시트
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + 헤더 전용 C++20 RAII 래퍼 (`rupdf.hpp`)
│   ├── csharp/                 # Native AOT 지원 .NET 8 C# 바인딩 (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM 패키지 (`Package.swift`), Swift 래퍼, SwiftUI 샘플
│   ├── java/                   # JVM 17+ JNI 바인딩, 4-ABI Android AAR, Jetpack Compose 샘플
│   ├── python/                 # 순수 Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) 및 Web Worker `RenderPool`
├── crates/                     # 20개의 `#![forbid(unsafe_code)]` 순수 Rust 워크스페이스 크레이트
│   ├── barcode/                # 21종 순수 Rust 1D/2D 바코드 코덱 + 기울기 보정/잡음 제거
│   ├── cli/                    # 43개 하위 명령 멀티콜 `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # 스트림 필터, 15+ 이미지 코덱, 순수 Rust 암호화
│   ├── color/                  # ICC v2/v4 색상 관리, CMYK/별색 분판, 오버프린트
│   ├── core/                   # 기하학, 리소스 제한, 취소, 아카이브, 29+ 포맷 감지
│   ├── display/                # 포맷 독립 `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust 셰이핑, Adobe CMap, 서브셋팅
│   ├── js/                     # 예산 제한 샌드박스 JavaScript 엔진 (`boa_engine`)
│   ├── mcp/                    # 샌드박스형 Model Context Protocol JSON-RPC 2.0 서버 (11개 도구)
│   ├── ocr/                    # 순수 Rust `ocrs`/`rten` & Safetensors OCR + 레이아웃/차트/KV 인텔
│   ├── output/                 # 34종 비-PDF 라이터 (래스터, TIFF, 인쇄, EPS, SVG, Office, RAG)
│   ├── parity/                 # 차분 패리티, 와일드 코퍼스, veraPDF & 선형화 게이트
│   ├── pdf/                    # 독립 PDF 1.0-2.0 엔진, 편집, 마스킹, 서명, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, 전자책, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # 정밀 커버리지 소프트웨어 래스터라이저, `Pixmap`, 밴드 및 타일
│   ├── ruoffice/               # 경량 순수 Rust Office 파사드 (`OfficeDocument`, 템플릿, PDF 내보내기)
│   ├── rupdf/                  # 7개 모듈형 Cargo 피처를 갖춘 통합 `Send + Sync` 파사드
│   ├── stext/                  # 구조화 텍스트, 읽기 순서, 5전략 표 탐지, 트라이그램/퍼지 검색
│   ├── viewer/                 # 크로스 플랫폼 `wgpu` + `winit` + `AccessKit` 데스크톱 뷰어
│   └── xtask/                  # 워크스페이스 검증 및 외부 코퍼스 자동화
├── docs/
│   ├── images/                 # 다크/라이트 자동 전환 Folded-Forge SVG 홈페이지 배너
│   └── ...                     # 25페이지 GitHub Pages / Material for MkDocs 포털 및 다국어 README
├── fuzz/                       # 13개의 독립 libFuzzer 하네스
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # SHA-256 고정 외부 패리티 코퍼스 매니페스트 및 픽스처
├── tools/                      # 차분 오라클 도우미
├── .readthedocs.yaml           # 선택적 Read the Docs v2 미러 설정
├── Cargo.toml                  # 20-크레이트 워크스페이스 매니페스트 및 forbid(unsafe_code) 린트
├── CONTRIBUTING.md             # 독립 구현 규칙 및 PR 체크리스트
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── SECURITY.md                 # 취약점 신고 정책 및 지원 버전
├── THIRD_PARTY_NOTICES.md      # 전체 의존성, 폰트, CMap, 글리프 목록 고지
├── deny.toml                   # 무-C/C++ 빌드 정책 및 SPDX 라이선스 허용 목록
├── mkdocs.yml                  # Material for MkDocs 설정 (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # 고정 stable Rust 툴체인 + rustfmt/clippy 컴포넌트
```

</details>

---

<a id="credits"></a>

## 📜 크레딧 및 라이선스

RuPDF는 독립 구현체입니다. 기여자들은 코드를 복사하지 않고 공개 명세와 기존 엔진을 연구하여 구현합니다. 전체 기여 규칙은 [`CONTRIBUTING.md`](../../CONTRIBUTING.md)에, 보안 취약점 신고 정책은 [`SECURITY.md`](../../SECURITY.md)에, 서드파티 크레이트·폰트·CMap·글리프 목록 저작권 표기는 [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md)에 정리되어 있습니다. 전체 사용자 및 API 문서 포털은 **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (원본 [`docs/index.md`](../index.md))에서 확인할 수 있습니다.

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)**, **[fontique](https://github.com/linebender/parley)**로 순수 Rust OpenType 셰이핑, 윤곽선 디코딩 및 시스템 폰트 탐색을 구현했습니다.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)**, **[comrak](https://github.com/kivikakk/comrak)**으로 HTML5, CSS Flexbox/Grid, CommonMark 레이아웃을 처리합니다.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)**으로 순수 Rust 오프라인 신경망 OCR을 구동합니다. **[wgpu](https://github.com/gfx-rs/wgpu)**, **[winit](https://github.com/rust-windowing/winit)**, **[AccessKit](https://github.com/AccessKit/accesskit)**으로 네이티브 GPU 뷰잉 및 OS 스크린 리더 접근성을 제공합니다.
- **URW Base 35 Fonts** (폰트 예외 포함 `AGPL-3.0-or-later`) 및 **Adobe CMap Resources &amp; Glyph List** (3-Clause BSD).

**GNU Affero General Public License v3.0 or later(`AGPL-3.0-or-later`)** 라이선스 하에 배포됩니다. 전문은 [`LICENSE`](../../LICENSE)를 확인하세요.
