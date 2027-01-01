<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Idioma:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rápido. Seguro. Rust puro.

**O RuPDF lê, renderiza, edita, assina e tarja arquivos PDF.** Ele também converte suítes Office, e-books, gráficos vetoriais e imagens em mais de 35 formatos. Tudo funciona offline em um motor em Rust puro sem dependências C ou C++, com CLI, visualizador desktop, WebViewer, servidor MCP e seis bindings de linguagens.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.5-168349?style=flat-square&logo=github&logoColor=white" alt="Lançamento v0.1.0-beta.5"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Status da CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Mais de 29 formatos de entrada e mais de 35 de saída"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edição 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentação"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licença AGPL-3.0-or-later"></a>

<a href="#download">Download</a> · <a href="#quickstart">Início rápido</a> · <a href="#features">Recursos</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Segurança</a> · <a href="#build-it-yourself">Compilar</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.5-168349?style=for-the-badge&logo=github&logoColor=white" alt="Baixar v0.1.0-beta.5"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Ler a documentação"></a>

</div>

---

> **Status Beta (`v0.1.0-beta.5`):** Pronto para avaliação, renderização de PDF, extração de texto, tarjamento verificado e conversão de documentos. A escrita de PDF/A e PDF/UA segue em beta ativo. Portanto, verifique arquivos críticos de arquivamento ou acessibilidade com o [`veraPDF`](https://verapdf.org/) externo (e um leitor de tela ou PAC para PDF/UA). Leia [Limites conhecidos](../reference/known-limits.md), [Solução de problemas](../guides/troubleshooting.md) e [`CHANGELOG.md`](../../CHANGELOG.md). A documentação fica em **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (espelho em [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Prévia do visualizador desktop GPU nativo do RuPDF exibindo um PDF científico com gráfico de dispersão vetorial incorporado" width="900"></a>
</p>
<p align="center"><em><strong>Visualizador desktop GPU nativo do RuPDF (<code>rupdf-viewer</code>).</strong> Renderização em várias abas, busca instantânea, gestão de cores ICC, anotações, AcroForms e tarjamento (<a href="../guides/viewer.md">Guia do visualizador</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Qual arquivo devo baixar?

Obtenha binários verificados de **`v0.1.0-beta.5`** e `SHA256SUMS.txt` no **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5)** (registros como crates.io, PyPI, npm, NuGet e Maven Central ainda não estão ativos durante o beta):

| Seu objetivo | Baixe este arquivo (`v0.1.0-beta.5`) | Próximo passo |
|---|---|---|
| **Visualizador desktop Windows** | `RuPDF-Viewer-v0.1.0-beta.5-windows-x64.msi` | Execute o instalador (também disponível para `x86` e `arm64`) |
| **Linha de comando Windows** | `rupdf-v0.1.0-beta.5-windows-x64.msi` | Execute o instalador, abra um terminal e rode `rupdf --version` |
| **Visualizador desktop macOS** | `RuPDF-Viewer-v0.1.0-beta.5-macos-universal.dmg` | Abra o `.dmg` e arraste `RuPDF Viewer` para Aplicativos |
| **Linha de comando macOS** | `rupdf-v0.1.0-beta.5-macos-universal.tar.gz` | Extraia e coloque `rupdf` no seu `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.5_amd64.deb` | Execute `sudo apt install ./rupdf_0.1.0.beta.5_amd64.deb` (também `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.5-1.x86_64.rpm` | Execute `sudo dnf install ./rupdf-0.1.0.beta.5-1.x86_64.rpm` (também `aarch64`) |
| **Linux antigo / Alpine / contêineres** | `rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` | Extraia e execute diretamente (zero bibliotecas dinâmicas) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b5-cp39-abi3-*.whl` para seu SO | Execute `pip install --find-links . pyrupdf --pre` (**não** instale `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.5.nupkg` | Execute `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.5.jar` | Adicione ao classpath (extrai e faz cache das bibliotecas JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.5-android.aar` | Coloque em `app/libs/` (inclui todas as 4 ABIs) |
| **Apple iOS e macOS** | `rupdf-v0.1.0-beta.5-apple-xcframework.zip` | Descompacte e adicione como dependência local Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.5.tar.gz` | Desempacote e rode `npm install` com o tarball incluído |

Atualizar um pacote Debian `.deb` a partir da `v0.1.0-beta.2` exige executar uma vez `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb`. Os metadados do pacote usam `0.1.0~beta.5` para que a versão final `0.1.0` atualize sem erros. Veja o [Guia de instalação](../getting-started/installation.md) completo para SDKs C/C++, features do Cargo e modelos de gerenciadores de pacotes.

<a id="quickstart"></a>

## ⚡ Início rápido em 3 comandos

```bash
# Renderizar páginas para PNG a 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extrair texto simples em ordem de leitura (use --keep-hyphens para manter hifens no fim da linha)
rupdf draw -F txt -o report.txt report.pdf

# Remover PII e todos os anexos incorporados permanentemente (verifica a saída antes de sair com 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ O que o RuPDF inclui

| Área | Destaques |
|---|---|
| 🖼️ **Renderização e visualização** | Rasterizador por software em Rust puro, gestão de cores ICC v2/v4, sobreimpressão CMYK, streaming em faixas a 600+ DPI (`rupdf raster`), visualizador desktop GPU (`rupdf-viewer`) e WebViewer sem frameworks (`apps/webviewer/`). |
| 🔄 **29+ entradas para 35+ saídas** | Abre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legados, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` sem suporte), OFD, quadrinhos e 15+ codecs de imagem. Exporta para PDF, EPS, SVG, imagens, fluxos de impressão, Markdown, Office ou EPUB com `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Edição, formulários e assinatura** | Edição imutável por snapshots, `merge`/`split`/`resize` que preservam tags, AcroForms, `multifill`, XFDF/FDF, carimbos e numeração Bates, validação e escrita beta de PDF/A (`1b`–`4f`) e PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD e assinaturas SHA-256 PAdES / Ed25519. |
| 🔍 **Texto, tabelas, OCR e RAG** | Extração em ordem de leitura por página (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), detecção de tabelas em 5 estratégias, fragmentos RAG com títulos (`rupdf chunks`), busca por trigramas e aproximada, OCR offline (`ocrs`/`rten`) e 21 simbologias de código de barras. |
| 🔐 **Tarjamento real e proteção** | Limpeza de fluxos de conteúdo, pixels, destinos de link, formulários em fluxo, nomes OCG, rótulos de página, metadados JPEG e todos os anexos. Verificação obrigatória após salvar em strings, nomes PDF fora do padrão e fluxos. `#![forbid(unsafe_code)]` em todo o workspace, `--timeout` e `--strict-warnings`. |
| 🧩 **Crates modulares, MCP e SDKs** | Crate unificado `rupdf` (7 features Cargo aditivas), crate enxuto `ruoffice`, CLI de 44 subcomandos (`rupdf`, incl. `pdfua` e `raster`), servidor MCP em sandbox com 11 ferramentas (`rupdf-mcp`) e bindings C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmarks independentes (`v0.1.0-beta.4`, 31 de dezembro de 2026)

Uma auditoria independente mediu os binários publicados de **`v0.1.0-beta.4`** em 31 de dezembro de 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, uma thread para renderização salvo indicação). Leia [Benchmarks e verificação](../benchmarks/index.md) para tabelas completas, conversões e correções da `v0.1.0-beta.5`, e [Limites conhecidos](../reference/known-limits.md) para ressalvas.

| Benchmark | RuPDF `beta.4` | MuPDF `1.28.7` | PDFium `162.0` | Notas e atualizações em `v0.1.0-beta.5` |
|---|---|---|---|---|
| **Arquivos mistos** (40 novos / 40 conhecidos, 1 início/arquivo) | **`8.6 s`** / **`10.7 s`** | `11.6 s` / `12.0 s` | `13.4 s` / `14.0 s` | 1º lugar no total nas 8 colunas de velocidade. Totais só de trabalho `8.4 s` / `10.5 s` (hayro `13.3 s` / `13.8 s`) |
| **Documentos longos** (10 novos / 12 conhecidos, 1 início/arquivo) | **`22.0 s`** / **`25.0 s`** | `25.5 s` / `31.7 s` | `46.2 s` / `33.0 s` | Totais só de trabalho `21.9 s` / `24.9 s` (hayro `33.1 s` / `40.4 s`). Digitalizações ~2&times; mais rápidas que na `beta.3` |
| **Multithread** (300 páginas, 8 threads, CLI) | **`2.7 s`** | `12.8 s` | Single-thread | 1 thread `8.3 s` vs `13.5 s` do MuPDF. O pico de RAM em 40 arquivos novos caiu de `156 MB` para **`92 MB`** (`28 MB` típico) |
| **Velocidade de texto** (40 arquivos novos / 40 conhecidos) | **`0.89 s`** / **`0.90 s`** | `1.61 s` / `1.95 s` | `3.39 s` / `3.74 s` | Multithread por padrão. Single-thread `-T 1` `1.50 s` vs `1.51 s` do MuPDF (`beta.3` fazia `2.16 s`) |
| **Precisão visual** (233 inéditos / 1,283 anteriores) | **`0 / 404`** / `1 / 1,902` | `1 / 407` / `25 / 1,955` | `0 / 416` / `3 / 1,939` | `0` discrepâncias inéditas no GovDocs1. A única diferença anterior desenhou `Arial Black` com o peso correto |
| **Precisão de texto** (254 web / 15 artigos, palavras e ordem) | `97.67%` / `93.57%` & `95.47%` / `96.51%` | `97.11%` / `97.93%` & `94.13%` / `98.17%` | `97.85%` / **`98.22%`** & `94.28%` / `98.06%` | Artigos subiram de `93.75%` para `96.51%` em ordem. `beta.5` adiciona `--keep-hyphens` (`V-19`) e ordenação web por tags (`U-10`) |
| **PDFs danificados** (3,800 arquivos corrompidos novos) | **`0` crashes / `0` travamentos** (`3,339` abertos) | `0` crashes (`2` &gt;15 s) | `0` crashes (`1` &gt;15 s) | `88%` abertos (hayro `708` crashes, Poppler `1` crash). `42%` das aberturas exclusivas do RuPDF saíram em branco com avisos |
| **Tarjamento e assinaturas** (63 esconderijos / 18 assinaturas) | **`0` vazamentos** (`54` limpos, `9` recusados), **`18/18`** assinaturas | — | — | Zero vazamentos em 45 locais antigos e 18 novos. O CI da `beta.5` verifica `0.0000%` de diferença em `clean -S` CFF no `mutool` e `pdftoppm` (`V-17`) |
| **Cores de impressão** (500 amostras CMYK, CIE76) | `4.0` méd. (`beta.3` `2.8`) | **`0.2`** méd. | `0.7` méd. | O `K` escuro regrediu na `beta.4` (`V-18`). O CI da `beta.5` mede **`1.418`** méd. (`1.210` em `K=100%`) contra `mutool` e `pdfium` |
| **PDF/A e PDF/UA** (corpus completo `veraPDF`) | **`1,162/1,333`** PDF/A (`87%`), `140/240` PDF/UA | — | — | O CI da `beta.5` atinge **`89.27%`** (`1,348 TP / 37 FP`, `0` FP em PDF/UA), **`37/37`** em escrita UA-1 e **`37/37`** em UA-2, e **`0.00`** MAE no `DjVuLibre` |

---

<a id="cli-and-sdks"></a>

## 💻 Exemplos rápidos de código

### Rust (`rupdf` e `ruoffice`, Edição 2024, MSRV 1.93)

Os crates ainda não estão publicados no crates.io durante o beta, portanto dependa da tag Git fixada:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
# Build mínimo somente PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5", default-features = false, features = ["pdf"] }
# Crate enxuto somente Office (sem JS, OCR ou código de barras):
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
| **Java, Android e iOS** | `rupdf-java-0.1.0-beta.5.jar`, `rupdf-v0.1.0-beta.5-android.aar`, `RuPDF.xcframework` | [Java, Android e iOS](../reference/java-android.md) |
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
