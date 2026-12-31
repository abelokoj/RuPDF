<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Idioma:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rápido. Seguro. Rust puro.

**O RuPDF lê, renderiza, edita, assina e tarja arquivos PDF.** Ele também converte suítes Office, e-books, gráficos vetoriais e imagens em mais de 35 formatos. Tudo funciona offline em um motor em Rust puro sem dependências C ou C++, com CLI, visualizador desktop, WebViewer, servidor MCP e seis bindings de linguagens.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.4-168349?style=flat-square&logo=github&logoColor=white" alt="Lançamento v0.1.0-beta.4"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Status da CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Mais de 29 formatos de entrada e mais de 35 de saída"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edição 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentação"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licença AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Início rápido</a> · <a href="#features">Recursos</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Segurança</a> · <a href="#build-it-yourself">Compilar</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.4-168349?style=for-the-badge&logo=github&logoColor=white" alt="Baixar v0.1.0-beta.4"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Ler a documentação"></a>

</div>

---

> **Status Beta (`v0.1.0-beta.4`):** Pronto para avaliação, renderização, conversão, extração de texto e pipelines verificáveis. Para certificação arquivística PDF/A com validade legal, execute o [`veraPDF`](https://verapdf.org/) externo em conjunto com o RuPDF. Leia [Limites conhecidos](../reference/known-limits.md), [Solução de problemas](../guides/troubleshooting.md) e [`CHANGELOG.md`](../../CHANGELOG.md). A documentação fica em **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (espelho em [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Qual arquivo devo baixar?

Obtenha binários verificados de **`v0.1.0-beta.4`** e `SHA256SUMS.txt` no **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.4)** (registros como crates.io, PyPI, npm, NuGet e Maven Central ainda não estão ativos durante o beta):

| Seu objetivo | Baixe este arquivo (`v0.1.0-beta.4`) | Próximo passo |
|---|---|---|
| **Visualizador desktop Windows** | `RuPDF-Viewer-v0.1.0-beta.4-windows-x64.msi` | Execute o instalador (também disponível para `x86` e `arm64`) |
| **Linha de comando Windows** | `rupdf-v0.1.0-beta.4-windows-x64.msi` | Execute o instalador, abra um terminal e rode `rupdf --version` |
| **Visualizador desktop macOS** | `RuPDF-Viewer-v0.1.0-beta.4-macos-universal.dmg` | Abra o `.dmg` e arraste `RuPDF Viewer` para Aplicativos |
| **Linha de comando macOS** | `rupdf-v0.1.0-beta.4-macos-universal.tar.gz` | Extraia e coloque `rupdf` no seu `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.4_amd64.deb` | Execute `sudo apt install ./rupdf_0.1.0.beta.4_amd64.deb` (também `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.4-1.x86_64.rpm` | Execute `sudo dnf install ./rupdf-0.1.0.beta.4-1.x86_64.rpm` (também `aarch64`) |
| **Linux antigo / Alpine / contêineres** | `rupdf-v0.1.0-beta.4-linux-x86_64-musl.tar.gz` | Extraia e execute diretamente (zero bibliotecas dinâmicas) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b4-cp39-abi3-*.whl` para seu SO | Execute `pip install --find-links . pyrupdf --pre` (**não** instale `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.4.nupkg` | Execute `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.4.jar` | Adicione ao classpath (extrai e faz cache das bibliotecas JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.4-android.aar` | Coloque em `app/libs/` (inclui todas as 4 ABIs) |
| **Apple iOS e macOS** | `rupdf-v0.1.0-beta.4-apple-xcframework.zip` | Descompacte e adicione como dependência local Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.4.tar.gz` | Desempacote e rode `npm install` com o tarball incluído |

Atualizar um pacote Debian `.deb` a partir da `v0.1.0-beta.2` exige executar uma vez `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.4_amd64.deb`. Os metadados do pacote usam `0.1.0~beta.4` para que a versão final `0.1.0` atualize sem erros. Veja o [Guia de instalação](../getting-started/installation.md) completo para SDKs C/C++, features do Cargo e modelos de gerenciadores de pacotes.

<a id="quickstart"></a>

## ⚡ Início rápido em 3 comandos

```bash
# Renderizar páginas para PNG a 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extrair texto simples ou Markdown em ordem de leitura
rupdf draw -F txt -o report.txt report.pdf

# Remover PII e todos os anexos incorporados permanentemente (verifica a saída antes de sair com 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ O que o RuPDF inclui

<p align="center"><a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Prévia do visualizador desktop GPU do RuPDF exibindo um PDF científico com gráfico de dispersão vetorial incorporado" width="880"></a></p>

| Área | Destaques |
|---|---|
| 🖼️ **Renderização e visualização** | Rasterizador por software em Rust puro, gestão de cores ICC v2/v4, sobreimpressão CMYK, streaming em faixas a 600+ DPI (`rupdf raster`), visualizador desktop GPU (`rupdf-viewer`) e WebViewer sem frameworks (`apps/webviewer/`). |
| 🔄 **29+ entradas para 35+ saídas** | Abre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legados, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, quadrinhos e 15+ codecs de imagem. Exporta para PDF, EPS, SVG, imagens, fluxos de impressão, Markdown, Office ou EPUB com `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Edição, formulários e assinatura** | Edição imutável por snapshots, AcroForms, `multifill` CSV/JSON, XFDF/FDF, carimbos removíveis e numeração Bates, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, faturas Factur-X/ZUGFeRD e assinaturas SHA-256 PAdES / Ed25519. |
| 🔍 **Texto, tabelas, OCR e RAG** | Extração em ordem de leitura por página (`--order <auto\|stream\|layout\|visual\|tags>`), detecção de tabelas em 5 estratégias, fragmentos RAG com títulos (`rupdf chunks`), busca por trigramas e aproximada, OCR offline (`ocrs`/`rten`) e 21 simbologias de código de barras. |
| 🔐 **Tarjamento real e proteção** | Limpeza de fluxos de conteúdo, pixels, destinos de link, formulários em fluxo, nomes OCG, rótulos de página, metadados JPEG e todos os anexos. Verificação obrigatória após salvar em strings, nomes PDF fora do padrão e fluxos. `#![forbid(unsafe_code)]` em todo o workspace, `--timeout` e `--strict-warnings`. |
| 🧩 **Crates modulares, MCP e SDKs** | Crate unificado `rupdf` (7 features Cargo aditivas), crate enxuto `ruoffice`, CLI de 43 subcomandos, servidor MCP em sandbox com 11 ferramentas (`rupdf-mcp`) e bindings C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmarks independentes (`v0.1.0-beta.3`, 30 de dezembro de 2026)

Uma auditoria independente mediu os binários publicados de **`v0.1.0-beta.3`** em 30 de dezembro de 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI sem compressão, uma thread salvo indicação). Leia [Benchmarks e verificação](../benchmarks/index.md) para intervalos de confiança, tabelas completas e ganhos de desempenho da `v0.1.0-beta.4`, e [Limites conhecidos](../reference/known-limits.md) para ressalvas.

| Benchmark | RuPDF `beta.3` | MuPDF `1.28.7` | PDFium `162.0` | Notas e atualizações em `v0.1.0-beta.4` |
|---|---|---|---|---|
| **Precisão visual** (1,509 arquivos, 2,252 verificações) | **`0 / 2,252` (`0.00%`)** | `24 / 2,303` | `3 / 2,294` | `0 / 355` em 226 arquivos inéditos do GovDocs1 (1º lugar empatado com Xpdf, zero regressões vs `beta.2`) |
| **Livros longos** (12 conhecidos / 10 novos, 1 início/arquivo) | **`19.1 s`** / **`14.5 s`** | `21.8 s` / `22.4 s` | `22.8 s` / `19.6 s` | Menor total (hayro `32.8 s` / `26.1 s`). Totais só de trabalho `18.9 s` / `14.2 s` |
| **Arquivos mistos** (40 conhecidos / 40 novos, 1 início/arquivo) | **`9.8 s`** / **`9.4 s`** | `10.1 s` / `10.2 s` | `11.4 s` / `10.2 s` | Só em trabalho, PDFium `8.9 s` / `7.7 s`, RuPDF `9.3 s` / `8.5 s` e MuPDF `9.9 s` / `10.0 s`. `beta.4` ativa varreduras 1-bit empacotadas (`U-08`) e caminhos rápidos `1:1` e vetoriais |
| **Multithread** (300 páginas, 8 threads, CLI) | **`2.63 s`** | `8.89 s` | Single-thread | 1 thread `7.15 s` vs `10.2 s` do MuPDF. `beta.4` adiciona balanceamento dinâmico de carga e paralelismo em faixas para página única |
| **Velocidade de texto** (40 arquivos conhecidos / 40 novos) | `2.39 s` / `2.86 s` | `2.19 s` / **`1.80 s`** | `4.06 s` / `3.73 s` | `beta.3` consultava fontes do sistema em comandos de texto (`U-07`). `beta.4` ativa `skip_system_fonts`, `skip_images_and_clips` e aliases Base 35 |
| **Cobertura de texto web** (254 arquivos, palavras / ordem) | **`97.98%`** / `93.58%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | `--order stream` atingiu `95.86%` (`beta.4` aprimora a ordem de colunas e linhas e a junção de hifens, `U-10`) |
| **PDFs danificados** (4,400 arquivos corrompidos novos) | **`0` crashes / `0` travamentos** (`3,835` abertos) | `0` crashes (`1` &gt;15 s) | `0` crashes (`2` &gt;15 s) | hayro `805` crashes, Poppler `10` &gt;15 s. `39%` das aberturas exclusivas do RuPDF saíram em branco com avisos |
| **Cores de impressão** (500 amostras CMYK, CIE76) | `2.8` méd. | **`0.2`** méd. | `0.7` méd. | Melhorou de `5.8` na `beta.2` (Poppler `5.0`). `beta.4` adota uma LUT CMYK 4D para papel revestido visando `< 1.0` |
| **PDF/A e PDF/UA** (corpus completo `veraPDF`) | `1,026/1,333` PDF/A (`77%`), `119/240` PDF/UA | — | — | `6%` falsos alarmes PDF/A, **`10/10`** convertidos e assinados passaram no `veraPDF`. `beta.4` adiciona 7 verificações no conversor e as principais regras pendentes (`U-03`, `U-09`) |
| **Assinaturas, tarjamento e gráficos** | **`18/18`** assinaturas, `35/39` segredos antigos | — | — | `beta.4` remove todos os anexos com `--scrub-attachments` (`U-04`), verifica todos os nomes PDF fora do padrão (`U-06`) e corrige gráficos LaTeX/Typst aninhados (`U-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Exemplos rápidos de código

### Rust (`rupdf` e `ruoffice`, Edição 2024, MSRV 1.93)

Os crates ainda não estão publicados no crates.io durante o beta, portanto dependa da tag Git fixada:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
# Build mínimo somente PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4", default-features = false, features = ["pdf"] }
# Crate enxuto somente Office (sem JS, OCR ou código de barras):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.4" }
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

O nome oficial do pacote é **`pyrupdf`** (não `rupdf`, que pertence a outro projeto no PyPI). Instale um wheel baixado com `pip install --find-links . pyrupdf --pre`:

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

### Todos os bindings e guias de migração

| Ecossistema | Início rápido | Documentação |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Referência Python](../reference/python.md) · [De PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS e WebViewer** | `cd apps/webviewer && npm install && npm start` | [Referência WASM e TS](../reference/wasm-typescript.md) |
| **C11 e C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Referência C, C++ e C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Referência C, C++ e C#](../reference/c-cpp-csharp.md) |
| **Java, Android e iOS** | `rupdf-java-0.1.0-beta.4.jar`, `rupdf-v0.1.0-beta.4-android.aar`, `RuPDF.xcframework` | [Java, Android e iOS](../reference/java-android.md) |
| **Migrando de outras ferramentas** | Tabelas lado a lado de CLI e API | [De MuPDF](../migration/from-mupdf.md) · [De PDFium, Poppler e qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Segurança e proteção

- **Motor 100% em Rust seguro.** Todos os 20 crates do workspace aplicam `#![forbid(unsafe_code)]`, e o `cargo deny` proíbe `cc`, `cmake` e `bindgen` nos alvos do motor central, CLI, MCP e WebAssembly.
- **Recursos limitados e avisos estritos.** `Limits` rígidos, limites de Form XObject planos e aninhados (`1,000,000`) com proteção de recursão amplificada em `4,096`, `--timeout <secs>`, `--max-form-expansions` e `--strict-warnings` protegem servidores contra entradas hostis.
- **Tarjamento verificado e relato privado.** `rupdf redact` limpa fluxos de conteúdo, pixels, destinos de link, formulários em fluxo, nomes OCG, rótulos de página, metadados JPEG e todos os anexos com `--scrub-attachments`. Depois reabre e verifica strings, nomes PDF fora do padrão e fluxos antes de sair com `0`. Reporte falhas de segurança em privado via [`SECURITY.md`](../../SECURITY.md) e leia o [Modelo de segurança](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Compilar a partir do código-fonte

Requer Rust `1.93+` (canal `stable` em [`rust-toolchain.toml`](../../rust-toolchain.toml), Edição 2024) sem compiladores C ou C++ para bibliotecas principais, CLI, MCP ou WebAssembly. No desktop Linux ao compilar o `rupdf-viewer`, instale os cabeçalhos de janelas do sistema (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # CLI multicall rupdf + rupdf-raster
cargo install --path crates/viewer  # Visualizador desktop GPU
cargo install --path crates/mcp     # Servidor MCP em sandbox
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Documentação, créditos e licença

- **Documentação:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (espelho no Read the Docs em **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, fonte em [`docs/index.md`](../index.md)).
- **Governança do projeto:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) e [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Principais dependências de código aberto:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts e skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs e rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) e [AccessKit](https://github.com/AccessKit/accesskit). Inclui fontes URW Base 35 (`AGPL-3.0-or-later` com exceção de fontes) e Adobe CMap Resources & Glyph List (BSD de 3 cláusulas).

Licenciado sob a **GNU Affero General Public License v3.0 ou posterior (`AGPL-3.0-or-later`)**. Consulte [`LICENSE`](../../LICENSE) para o texto integral.
