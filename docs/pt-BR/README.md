<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Idioma:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rápido. Seguro. Rust puro.

Um motor documental independente e 100% seguro em memória (`#![forbid(unsafe_code)]`), construído do zero em Rust puro com zero dependências de motores C/C++. Ele cobre PDF, Office, e-books, EPS, SVG, OCR, códigos de barras, tarjamento permanente, assinatura digital e RAG por meio dos crates modulares `rupdf` e `ruoffice`. O workspace inclui uma CLI de 43 subcomandos, um visualizador desktop GPU, um WebViewer no navegador, um servidor MCP em sandbox e seis bindings nativos de linguagens.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android e WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Status da CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Mais de 29 formatos de entrada e mais de 35 de saída"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edição 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentação"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licença AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Por que existe</a> · <a href="#overview">Visão geral</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#download">Download</a> · <a href="#the-tour">Tour</a> · <a href="#security-and-safety">Segurança</a> · <a href="#cli-and-sdks">CLI e SDKs</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Compilar</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Baixar v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Ler a documentação"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Por que existe

PDFs, pacotes do Office, fontes e imagens incorporadas de origem não confiável formam uma das superfícies de parsing de maior risco no software moderno. Ainda assim, a maioria dos pipelines documentais combina bibliotecas C e C++ de décadas atrás para renderização com runtimes separados para conversão de Office e OCR. Eles também dependem de sobreposições visuais frágeis para tarjamento e travas de contexto por thread que dificultam o uso em servidores multicore e WebAssembly.

O **RuPDF** segue um caminho do zero. Cada parser, codec de imagem, pipeline de cor ICC, modelador OpenType, rasterizador por software, motor de layout de Office e e-books, codec de códigos de barras, runtime de OCR e assinador criptográfico vive dentro de um único workspace em Rust puro com `#![forbid(unsafe_code)]`. O motor tem zero dependências C/C++ e expõe snapshots imutáveis de documentos `Send + Sync`. Um só motor alimenta uma CLI multicall de 43 subcomandos, um visualizador desktop nativo por GPU, um WebViewer de navegador, um servidor MCP em sandbox, crates Rust modulares (`rupdf` e `ruoffice`) e seis bindings nativos de linguagens.

> **Status Beta (`v0.1.0-beta.2`):** O renderizador, a recuperação de arquivos corrompidos, o motor de tarjamento e o verificador de assinaturas do RuPDF foram auditados de forma independente em 28–29 de dezembro de 2026 frente a MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf e pyHanko. As APIs públicas e as verificações de conformidade PDF/A ainda estão evoluindo, e os pacotes no crates.io, PyPI (`pyrupdf`), npm e NuGet ainda não foram publicados. Para certificação arquivística PDF/A com validade legal, execute o [`veraPDF`](https://verapdf.org/) externo em conjunto com o RuPDF.

---

<a id="overview"></a>

## 🚀 Visão geral

O RuPDF unifica documentos de layout fixo, e-books refluíveis, suítes Office modernas e legadas, gráficos vetoriais e imagens raster por trás de um único pipeline em Rust puro seguro para múltiplas threads. Tudo roda offline, sem toolchains de compilação C/C++ e sem chamadas de rede silenciosas.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Velocidade de nível C/C++ com segurança</h3><p><b>0.21%</b> de taxa de outliers visuais isolados em 572 PDFs, empatando com PDFium e hayro, com <b>0 crashes</b> em 5,000 arquivos danificados. Empata com MuPDF e PDFium em 1,200 páginas de livros (<code>27.7 s</code>, apenas trabalho) e roda <b>~2.5&times; mais rápido</b> que o MuPDF CLI em 8 threads.</p></td>
<td width="33%" valign="top"><h3>🔐 Segurança e tarjamento real</h3><p>Política global <code>#![forbid(unsafe_code)]</code> e zero motores C/C++, limites em tempo de interpretação com <code>Limits</code>/<code>--timeout</code>, <b>36/39</b> limpezas de tarjamento padrão (mais limpeza de <code>/AF</code> e varredura após salvar no <code>beta.2</code>) e <b>16/16</b> ataques de adulteração de assinatura detectados.</p></td>
<td width="33%" valign="top"><h3>🖥️ Um motor em qualquer lugar</h3><p><b>Mais de 29</b> entradas para <b>mais de 35</b> saídas (PDF, Office, EPS, e-books, OCR, 21 códigos de barras), crates modulares <code>rupdf</code> e enxuto <code>ruoffice</code>, CLI de 43 subcomandos, visualizador desktop GPU, WebViewer, servidor MCP e 6 SDKs nativos.</p></td>
</tr>
</table>

### ✨ O que o RuPDF inclui

| Área | Destaques |
| :--- | :--- |
| 🖼️ **Renderização e visualização** | Rasterizador por software de cobertura exata, gerenciamento de cores ICC v2/v4, sobreimpressão CMYK e cores especiais, streaming em faixas a 600+ DPI (`rupdf raster`), visualizador desktop GPU nativo com `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) e WebViewer inicial para navegador (`apps/webviewer/`). |
| 🔄 **Conversão universal** | **Mais de 29 formatos de entrada** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT legados, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, quadrinhos e mais de 15 codecs de imagem) para **mais de 35 saídas** com perfis de uma única flag (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Edição, assinatura e tarjamento** | Snapshots imutáveis `Edit`/`History`, AcroForms e XFDF/FDF/`multifill`, carimbos removíveis e numeração Bates, assinatura PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) e Ed25519, notas fiscais eletrônicas Factur-X/ZUGFeRD e tarjamento real no fluxo de conteúdo com `--scrub-attachments`. |
| 🔍 **Texto, tabelas e RAG** | Extração em ordem de leitura e ordem do fluxo de conteúdo (`--order stream`), detecção de tabelas pontuada com 5 estratégias, chunking RAG contextualizado por títulos (`rupdf chunks` além de `tsv`, `hocr`, `alto`, `exact-html`), busca por trigramas e aproximada tolerante a OCR, e `rupdf intel` para MathML, gráficos e pares chave-valor. |
| 🏷️ **OCR e 21 códigos de barras** | OCR neural seletivo offline em Rust puro (`ocrs`/`rten` e Safetensors) gerando camadas `ocr.pdf` pesquisáveis, além de codificação e decodificação em Rust puro de todas as 21 simbologias de códigos de barras 1D/2D ISO/IEC e SMPTE com fallbacks automáticos de inclinação e ruído. |
| 🧩 **Crates modulares e SDKs** | 7 features aditivas do Cargo no `rupdf` + crate enxuto de Office `ruoffice`, CLI multicall de 43 subcomandos, servidor MCP em sandbox com 11 ferramentas (`rupdf-mcp`), além de C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android AAR de 4 ABIs, Apple iOS/macOS XCFramework e `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmarks independentes

Uma auditoria independente mediu os binários de lançamento `v0.1.0-beta.1` em 29 de dezembro de 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, saída sem compressão a 150 DPI, mediana de 3 execuções e 2 execuções para livros longos). Abaixo constam tanto os tempos de **apenas trabalho** (sem inicialização) quanto de **uma inicialização por arquivo**. Esses arquivos eram inéditos em 28 de dezembro e os achados desde então orientaram as correções de `v0.1.0-beta.2`, portanto futuras versões serão avaliadas em um corpus novo reservado. Consulte [Benchmarks e verificação](../benchmarks/index.md) para intervalos de confiança, ressalvas e gates de CI.

| Benchmark | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Outros motores |
|---|---|---|---|---|
| **Precisão visual** (572 PDFs de GovDocs1 + SafeDocs, 1,031 páginas, taxa de outliers isolados, menor é melhor) | **`0.21%`** (2/952 páginas, **98.9%** de concordância com MuPDF) | `0.41%` (4/965 páginas) | `0.21%` (2/967 páginas) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 páginas) |
| **Livros longos** (12 &times; 100 páginas = 1,200 páginas, apenas trabalho) | `27.7 s` (empate) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Arquivos mistos, apenas trabalho** (40 arquivos &le;8 p., sem inicialização) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Arquivos mistos, 1 início/arquivo** (40 arquivos &le;8 p., inicialização incluída) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Inicialização** (página em branco / busca de fonte não incorporada) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Multithread** (8 threads, 300 páginas, mediana de 3 execuções, apenas CLI) | **`3.7 s`** (**~2.5&times; mais rápido** que MuPDF CLI) | `9.0 s` | Single-thread | 1 thread `9.6 s` vs MuPDF CLI `13.0 s` (quem usa a biblioteca MuPDF pode paralelizar páginas diretamente) |
| **PDFs danificados** (5,000 arquivos corrompidos aleatoriamente) | **`0` crashes / `0` travamentos** (`4,330` abertos, `670` recusados) | `0` crashes (`2,919` abertos) | `0` crashes (`2,892` abertos, `1` &gt;15 s) | Poppler `1` crash (`2` &gt;15 s), hayro `986` crashes. 37% dos 260 arquivos abertos apenas pelo RuPDF saíram em branco com avisos |
| **Pico de RAM de renderização sob DoS hostil** (16 arquivos adversariais) | **`532 MB`** | — | `5.1 GB` | RAM típica em 40 arquivos: RuPDF `31 MB` vs MuPDF/PDFium `24 MB`, Xpdf `20 MB` |
| **Profundidade de tarjamento** (39 locais ocultos, modo padrão) | **`36 / 39`** limpos *(sem `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` padrão, `25 / 39` extra. `beta.2` corrige limpeza de `/AF` e adiciona verificação após salvar |
| **Adulteração de assinatura** (16 ataques forjados/modificados) | **`16 / 16`** detectados | — | — | Iguala `pyHanko 0.38.2` (`21/21` válidas + adulteradas) |

---

<a id="download"></a><a id="install"></a>

## 📥 Download e instalação

Compilações automatizadas no GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) publicam artefatos verificados e `SHA256SUMS.txt` para **`v0.1.0-beta.2`** em **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**, validados por testes de fumaça de consumidor em ambientes limpos Debian 12, Node 22, JVM 17 e Python:

| Plataforma / Alvo | Formatos de pacote (`v0.1.0-beta.2`) | Observações |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` e `.zip`, `RuPDF-Viewer-*.msi`/`.zip` dedicado, SDK C compartilhado `rupdf-c-sdk-*.zip` e estático `rupdf-c-static-*.zip` | `rupdf.exe` multicall + shim `rupdf-raster.cmd` + `rupdf-mcp.exe` com `VERSIONINFO` e data de lançamento incorporadas. Templates Winget e Scoop incluídos |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, SDK C/C++ compartilhado e estático `.tar.gz` | Builds nativos Apple Silicon, Intel e Universal2. Templates de fórmula e cask do Homebrew em `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, `musl` estático, `i686`, `armv7`) | CLI e `rupdf-viewer` dedicado `.tar.gz`, `.deb`, `.rpm`, SDK C/C++ compartilhado e estático `.tar.gz` | Builds desktop miram `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) junto com binários `musl` estáticos sem dependências. Templates AppImage e Flatpak incluídos |
| **SDK Apple iOS e macOS** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | Pacote SwiftPM (`Package.swift`, `RuPDF.xcframework` para iOS, Simulator e macOS, `opt-level = "s"`), wrapper Swift e app exemplo em SwiftUI |
| **SDK Android** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Empacota todas as 4 ABIs (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + `AndroidDrawDevice` zero-copy + exemplo em Jetpack Compose |
| **Pacotes de linguagens** | Wheels Python `pyrupdf` `cp39-abi3` + sdist limpo, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (extrai nativos incorporados automaticamente) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Pré-compilados para Linux/macOS/Windows. Verifique cada download usando `SHA256SUMS.txt` |

### Rust (Cargo, Edição 2024, MSRV 1.93)

Os crates ainda não estão publicados no crates.io durante o ciclo beta, portanto use a tag Git fixada por enquanto:

```toml
[dependencies]
# Motor completo (features padrão: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Build mínimo somente para PDF (features aditivas, omita o que não precisar):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Crate irmão enxuto somente para Office (sem dependências de JS, OCR ou códigos de barras):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Veja o [Guia de instalação](../getting-started/installation.md) completo para flags de compilação cruzada, builds Android com `cargo-ndk` e templates de gerenciadores de pacotes em `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Tour pelo RuPDF

### 📄 Renderização, edição e padrões

- **Renderização de nível C/C++ em Rust seguro.** O avanço de scanlines DDA em ponto fixo, o cache de contornos por fonte sem travas com `OnceLock`, um cache L1 de glifos de 2,048 entradas e o streaming direto de página inteira (`PdfDocument::interpret_into`) mantêm a renderização rápida. O pipeline oferece suporte a RGB, Gray e CMYK de 8/16 bits, soft-proofing ICC, sobreimpressão, máscaras suaves e glifos coloridos OpenType SVG/COLR.
- **Edição imutável de PDF com histórico de snapshots.** Crie, mescle, intercale frente e verso, divida, recorte, transforme em pôster, linearize (`clean -l`), faça subset de fontes e achate (`bake`) por meio de snapshots imutáveis. Edite widgets AcroForm, preencha em lote via CSV/JSON (`multifill`), troque FDF/XFDF e aplique carimbos marcados removíveis, marcas d'água, cabeçalhos/rodapés e numeração Bates.
- **Padrões, notas fiscais eletrônicas e assinatura criptográfica.** Valide e converta para PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) e PDF/X (`1a`/`3`/`4`), e incorpore notas XML Factur-X, ZUGFeRD ou XRechnung e portfólios `/Collection`. Aplique ou verifique assinaturas SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP e `/MAC` ISO/TS 32004.

### 🔄 Conversão universal, Office e EPS

- **Mais de 29 formatos de entrada para mais de 35 saídas.** Abra formatos de layout fixo, refluíveis, arquivos compactados, imagens e Office sob uma única API `Document`. Exporte para PDF, EPS, SVG, PNG, JPEG, JP2, TIFF multipágina, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX ou EPUB, ou escolha padrões por objetivo com `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Leitura e escrita limitadas de EPS em Rust puro.** `DocumentFormat::Eps` decodifica cabeçalhos ASCII `%!PS-Adobe-` EPSF e binários DOS EPS usando um subconjunto gráfico limitado de PostScript (`copy` mais controle de fluxo limitado em passos e profundidade, nomeando qualquer operador sem suporte). `OutputFormat::Eps` gera `%!PS-Adobe-3.0 EPSF-3.0` limpo com `%%BoundingBox` e `%%HiResBoundingBox` exatos.
- **Crate enxuto `ruoffice`, `Story` HTML e templates Mustache.** Use `ruoffice` quando precisar apenas de DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX ou Office legado sem dependências de JS, OCR ou códigos de barras. Gere PDFs paginados de HTML5/CSS/Taffy via `Story`, ou preencha templates Mustache em HTML e Word `.docx` via `rupdf template`.

### 🔍 Extração de texto, OCR e códigos de barras

- **Texto estruturado com ordenação configurável.** Extraia texto semântico, estilos e quadriláteros precisos de caracteres com `ReadingOrder::Automatic`, `Layout`, `Tags` ou ordem pura do fluxo de conteúdo (`--order <auto|stream|layout|visual|tags>`). A versão `0.1.0-beta.2` adiciona preservação de glifos de espaço e ponto, rastreamento de espaçamento entre letras, junção de fragmentos na linha de base e ordenação de texto simples por página.
- **Tabelas, chunks RAG e inteligência documental.** Execute extração de tabelas pontuada com 5 estratégias (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) e chunking RAG contextualizado por cabeçalhos (`rupdf chunks` além de `tsv`, `hocr`, `alto`, `exact-html`). Adicione busca persistente por trigramas ou aproximada consciente de OCR (`rupdf grep`) e extração de layout, gráficos para tabelas, chave-valor e MathML (`rupdf intel`).
- **OCR offline em Rust puro e 21 simbologias de códigos de barras.** Transforme páginas digitalizadas ou regiões apenas de imagem em arquivos `ocr.pdf` pesquisáveis usando pesos neurais locais `.rten` (`ocrs`/`rten`) ou Safetensors sem downloads automáticos. Codifique ou decodifique todas as 21 simbologias de códigos de barras 1D/2D ISO/IEC e SMPTE com correção automática de inclinação e filtragem de ruído para digitalizações tortas ou ruidosas.

### 🖥️ Visualizador desktop, WebViewer e MCP

- **Visualizador desktop GPU nativo (`rupdf-viewer`).** Este visualizador multiabas multiplataforma com `wgpu`, `winit` e `AccessKit` traz cache LRU limitado de blocos, modo escuro que preserva fotografias, tonalização bitonal e Luz Noturna. Ele inclui busca direta/inversa SyncTeX, carregamento progressivo por intervalos HTTPS, diálogo interativo de opções de impressão (`PrintOptions`), anotações, AcroForms e atalhos JSON personalizáveis.
- **WebViewer de navegador sem frameworks (`apps/webviewer/`).** Visualizador pronto nos modos claro e escuro movido a `@rupdf/wasm` e `RenderPool` em Web Worker, com arrastar e soltar, miniaturas, zoom, destaques de busca, cópia de texto, exportação PNG e painéis de metadados e sumário.
- **Servidor MCP em sandbox (`rupdf-mcp`) e CLI multicall (`rupdf`).** Exponha 11 ferramentas documentais via JSON-RPC 2.0 em stdio dentro de sandboxes `AllowedRoot` estritamente canonizados. Automatize fluxos de trabalho com o binário multicall `rupdf` de 43 subcomandos, incluindo `rupdf raster` e scripts JS em sandbox `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Segurança e proteção

Documentos não confiáveis são tratados como entradas hostis em todas as camadas do workspace.

- **Segurança em tempo de compilação e política de zero motores C/C++.** Todos os 20 crates do workspace aplicam `#![forbid(unsafe_code)]` e `#![forbid(unsafe_op_in_unsafe_fn)]`, enquanto o `cargo deny` proíbe `cc`, `cmake` e `bindgen` nos alvos do motor principal, CLI, MCP e WebAssembly.
- **Limites rígidos de recursos, timeouts e avisos estritos.** `Limits` e `CancelToken` limitam fluxos decodificados, dimensões e razões de descompressão de imagens antes da alocação, expansões de Form XObject em tempo de interpretação, eventos de desenho, contagem de caracteres, profundidade de recursão e execução de JS. A CLI adiciona cancelamento global `--timeout <secs>` por watchdog e `--strict-warnings` para que páginas em branco ou danificadas, arquivos `.xlsx` vazios, certificados expirados e decodificadores sem suporte (como AVIF) nunca passem despercebidos.
- **Tarjamento real e criptografia segura por padrão.** `rupdf redact` reescreve fluxos de conteúdo, limpa pixels raster e normaliza aspas retas ou tipográficas e travessões. Ele alerta sobre `uninspected_attachments` (incluindo arquivos `/AF` do documento e de páginas) e remove vínculos de anexos e fluxos `/EF` subjacentes com `--scrub-attachments`. Uma varredura obrigatória de reabertura após salvar exclui a saída e encerra com código `3` se algum termo tarjado sobreviver. Passar `-U` ou `-O` ao `rupdf clean` sem `-E` adota `aes-256` por padrão de forma segura (`aes-256-gcm` é documentado como extensão experimental da ISO/TS 32003 com compatibilidade limitada em visualizadores de terceiros).
- **Fuzzing contínuo, testes de estabilidade e relato de vulnerabilidades.** Treze alvos libFuzzer em `fuzz/fuzz_targets/`, um gate de fuzz-smoke de 2,500 iterações na CI, um gate de soak de 1,000 documentos e `0` crashes em 5,000 PDFs danificados aleatoriamente protegem a segurança dos parsers. Leia o [Modelo de segurança e proteção](../reference/security-and-safety.md) completo ou reporte vulnerabilidades em privado via [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>Os 20 crates do workspace, em detalhes</b></summary>

<br>

Vinte crates em Rust puro `#![forbid(unsafe_code)]` (Edição 2024, MSRV 1.93) compõem um único workspace limpo e auditável:

| Crate | Responsabilidade |
|---|---|
| `crates/rupdf` | Fachada multiformato unificada `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, escritores, comparação, validação, refluxo) com 7 features aditivas do Cargo |
| `crates/ruoffice` | Fachada enxuta de Office em Rust puro (`OfficeDocument`, `OfficePage`, templates, `pdf-export` opcional) sem dependências de JS, OCR ou códigos de barras |
| `crates/core` | Geometria (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), arquivos (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Filtros de fluxo (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, preditores), mais de 15 decodificadores de imagem, criptografia em Rust puro AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Gerenciamento de perfis ICC v2/v4, espaços de cor Device/Calibrated/Lab/Indexed/Separation/DeviceN, soft-proofing, sobreimpressão |
| `crates/font` | Parsing OpenType/TrueType/CFF/Type 1, shaping HarfRust, CMaps CJK da Adobe, subsetting de fontes, glifos coloridos (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Runtime JavaScript medido e em sandbox (`boa_engine`) com limites de passos, memória e recursão |
| `crates/display` | Protocolo `Device` independente de formato, gravação/reprodução `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Parser independente PDF 1.0–2.0, reparo de XRef, `Edit`/`History` imutável, interpretador, AcroForms, tarjamento, assinatura PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Paginação `Story` e `Book` HTML5/CSS/Taffy, e-books (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), suítes Office, formatos fixos (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), templates, XFA |
| `crates/render` | Rasterizador por software de cobertura exata de área, `Pixmap`, streaming por faixas, cache denso de glifos/contornos, divisão em blocos |
| `crates/stext` | Extração de texto estruturado (`TextPage`), reconstrução da ordem de leitura, tabelas pontuadas com 5 estratégias, busca exata/regex/aproximada, `SearchIndex` por trigramas, MathML |
| `crates/output` | 34 escritores não PDF (raster, TIFF multipágina, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Codificador e decodificador em Rust puro para todas as 21 simbologias 1D/2D com deskew por Radon e filtro de mediana contra ruído |
| `crates/ocr` | OCR seletivo em Rust puro (`ocrs`/`rten` + Safetensors), deskew/binarização, saídas `ocr.*` e inteligência de layout/gráficos/chave-valor |
| `crates/cli` | CLI multicall `rupdf` de 43 subcomandos (incluindo `rupdf raster` e host JS `rupdf run`) mais binário autônomo `rupdf-raster` |
| `crates/viewer` | Visualizador desktop GPU multiplataforma (`wgpu` + `winit` + `AccessKit`) com abas, modo escuro, SyncTeX, streaming HTTPS e diálogo de impressão |
| `crates/mcp` | Servidor stdio JSON-RPC 2.0 Model Context Protocol (MCP) expondo 11 ferramentas em sandbox `AllowedRoot` |
| `crates/parity` | Suite de paridade diferencial, executor de corpus selvagem de 1,017 PDFs, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak e benchmarks de CI |
| `crates/xtask` | Verificação do workspace, obtenção de corpus externos e tarefas de automação |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI e SDKs

### CLI (`rupdf` e `rupdf raster`)

```bash
# Inspecionar metadados e renderizar as páginas 1-3 a 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Converter com perfis de uma única flag (archive | print | web | rag | editable) ou para/de EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Extração de texto segura para servidores em ordem de fluxo com timeout cooperativo e avisos estritos
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Tarjamento permanente de PII + limpeza de anexos incorporados (retorna 3 com 0 ocorrências ou anexos não inspecionados)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Rasterização de impressão em faixas a 600 DPI via multicall `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` e `ruoffice`)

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

O pacote Python oficial do RuPDF é **`pyrupdf`** (não `rupdf`, que pertence a outro projeto no PyPI). Instale um wheel de lançamento do GitHub Releases (ou `pip install pyrupdf` assim que a publicação no PyPI for ativada):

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
<summary><b>Referência rápida dos 6 bindings de linguagens e do WebViewer</b></summary>

<br>

| Ecossistema | Caminho e pacote | Build / Instalação rápida | Guia |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, `abi3-py39` com liberação de GIL) | `pip install pyrupdf-*.whl` ou `cd bindings/python && maturin develop --release` | [Referência Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, `RenderPool` em Web Worker) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Referência WASM e TS](../reference/wasm-typescript.md) |
| **WebViewer de navegador** | `apps/webviewer/` (visualizador inicial sem frameworks) | `cd apps/webviewer && npm install && npm start` | [Referência WASM e TS](../reference/wasm-typescript.md) |
| **Apple iOS e macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + exemplo SwiftUI) | Adicione `rupdf-*-apple-xcframework` descompactado como dependência Swift Package | [Java, Android e iOS](../reference/java-android.md) |
| **Android e JVM 17+** | `bindings/java` (`org.rupdf`, AAR `org.rupdf.android` de 4 ABIs) | Coloque `rupdf-*-android.aar` em `app/libs/` ou `cd bindings/java && ./gradlew test` | [Java, Android e iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Referência C, C++ e C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, `rupdf.hpp` somente cabeçalhos) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Referência C, C++ e C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>O RuPDF vincula alguma biblioteca C ou C++?</b></summary>
<br>
Nenhuma biblioteca C ou C++ é compilada ou vinculada no motor principal, na CLI, no servidor MCP ou nos builds WebAssembly. Em cada push, a CI executa <code>cargo deny</code> com uma política <code>deny.toml</code> que bloqueia <code>cmake</code>, <code>bindgen</code> e <code>cc</code> nos alvos desktop e <code>wasm32-unknown-unknown</code>, permitindo uma única exceção delimitada para janelas Wayland no Linux no <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Posso reduzir dependências com features do Cargo ou <code>ruoffice</code>?</b></summary>
<br>
Sim. O crate principal <code>rupdf</code> expõe sete feature flags aditivas (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), todas habilitadas por padrão e verificadas com <code>--no-default-features</code> na CI. Dependa diretamente do crate enxuto <code>ruoffice</code> (com <code>pdf-export</code> opcional) se precisar apenas de documentos do Office e templates sem JS, OCR ou códigos de barras. Ele cobre DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX e DOC/XLS/PPT legados.
</details>

<details>
<summary><b>Como o RuPDF se compara ao MuPDF, PDFium e Poppler?</b></summary>
<br>
Em 572 PDFs web de GovDocs1 e SafeDocs (1,031 páginas), o RuPDF atingiu taxa de outliers visuais isolados de <code>0.21%</code> e <code>98.9%</code> de concordância com o MuPDF. Isso empata com PDFium e hayro e supera o MuPDF 1.28.7 (<code>0.41%</code>) e o Poppler (<code>1.54%</code>). Em 12 &times; livros de 100 páginas (apenas trabalho), o RuPDF empatou com MuPDF e PDFium (<code>27.7 s</code> contra <code>27.8 s</code> e <code>28.1 s</code>). Em 40 arquivos mistos, MuPDF e PDFium ficaram ligeiramente à frente apenas em trabalho (<code>11.0 s</code> e <code>10.7 s</code> contra <code>11.7 s</code> do RuPDF), enquanto o RuPDF superou o PDFium por arquivo (<code>12.0 s</code> contra <code>13.4 s</code>). Em 8 threads, o RuPDF rodou ~2.5&times; mais rápido que o MuPDF CLI (<code>3.7 s</code> vs <code>9.0 s</code>, apenas CLI) e registrou <code>0</code> crashes em 5,000 PDFs danificados. Veja <a href="../benchmarks/index.md">Benchmarks e verificação</a> para os dados completos e ressalvas.
</details>

<details>
<summary><b>O validador PDF/A do RuPDF basta para certificação arquivística com validade legal?</b></summary>
<br>
Ainda não sozinho. O RuPDF valida a sintaxe estrutural e as regras PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) e PDF/UA, incluindo tipos de valores de propriedades XMP e tipos de contêineres RDF. A CI acompanha a precisão continuamente no corpus público completo do <code>veraPDF</code>. Quando está limpo, ele relata <i>"no issues detected by RuPDF's built-in checks"</i>. Para conformidade arquivística legalmente vinculante, execute o <a href="https://verapdf.org/"><code>veraPDF</code></a> externo junto com o RuPDF.
</details>

<details>
<summary><b>Como o RuPDF protege servidores contra PDFs hostis e tarjamentos incompletos?</b></summary>
<br>
Todos os 20 crates do workspace proíbem código <code>unsafe</code> e aplicam <code>Limits</code> mais orçamentos cooperativos de <code>CancelToken</code>. Eles limitam pixels e razões de compressão de imagens antes da alocação, Form XObjects em tempo de interpretação, eventos de desenho e caracteres por página, junto com <code>--timeout &lt;secs&gt;</code> e <code>--strict-warnings</code> na CLI. Em 16 arquivos DoS hostis, o RuPDF teve pico de <code>532 MB</code> de memória de desenho contra <code>5.1 GB</code> do PDFium. Para fluxos de privacidade, <code>rupdf redact</code> limpou <code>36/39</code> locais ocultos no modo padrão, remove anexos <code>/AF</code> e <code>/EF</code> com <code>--scrub-attachments</code> e executa uma varredura obrigatória de reabertura após salvar. Se algum termo tarjado sobreviver, ocorrerem zero correspondências ou restarem anexos não inspecionados, ele retorna código de saída <code>3</code>.
</details>

<details>
<summary><b>Quais plataformas e bindings de linguagens possuem binários pré-compilados?</b></summary>
<br>
Cada GitHub Release entrega arquivos e instaladores pré-compilados de CLI, MCP e Viewer para Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) e Linux (<code>glibc 2.35+</code> para <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> além de <code>musl</code> estático). Os lançamentos também incluem SDKs C/C++ compartilhados e estáticos, wheels Python <code>pyrupdf</code> <code>cp39-abi3</code>, um AAR Android de 4 ABIs e um Swift Package <code>RuPDF.xcframework</code> para Apple iOS/macOS. Completam a matriz um pacote NuGet multi-RID para .NET 8, um JAR Java que extrai automaticamente os nativos JNI incorporados e um tarball <code>@rupdf/wasm</code> para web/bundler/Node.
</details>

<details>
<summary><b>Como o RuPDF é licenciado?</b></summary>
<br>
O RuPDF é licenciado sob a <b>GNU Affero General Public License v3.0 ou posterior (<code>AGPL-3.0-or-later</code>)</b>, em conformidade com suas fontes URW Base 35 integradas (que trazem a exceção padrão de incorporação PostScript/PDF). Todas as dependências Rust de terceiros são verificadas contra uma lista explícita de licenças SPDX em <code>deny.toml</code> e documentadas em <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Compile você mesmo

Requer Rust `1.93+` (canal `stable` em [`rust-toolchain.toml`](../../rust-toolchain.toml), Edição 2024). Nenhum compilador C ou C++ é necessário para as bibliotecas Rust, CLI, servidor MCP ou builds WebAssembly. No desktop Linux ao compilar o `rupdf-viewer`, instale os cabeçalhos de janela do sistema (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Instalar a CLI multicall, o visualizador desktop GPU ou o servidor MCP em sandbox
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Verificação completa do workspace: formatação, clippy (-D warnings), testes, licenças/políticas e docs
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Estrutura do projeto</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Configuração e aliases do Cargo
├── .github/
│   └── workflows/              # Pipelines de CI, docs GitHub Pages, corpus selvagem (1,017 PDFs), fuzz e releases
├── apps/
│   └── webviewer/              # WebViewer interativo de navegador sem frameworks (@rupdf/wasm + RenderPool)
├── assets/                     # Marca vetorial Folded-Forge R em SVG e folha de identidade
├── bindings/
│   ├── cpp/                    # ABI C11 (`rupdf_c`) + wrapper RAII C++20 somente cabeçalhos (`rupdf.hpp`)
│   ├── csharp/                 # Binding C# .NET 8 pronto para NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Pacote SwiftPM (`Package.swift`), wrapper Swift e exemplo SwiftUI
│   ├── java/                   # Binding JNI JVM 17+, AAR Android de 4 ABIs e exemplo Jetpack Compose
│   ├── python/                 # Wheel PyO3 `abi3-py39` em Rust puro (`pyrupdf`)
│   └── wasm/                   # SDK WebAssembly + TypeScript (`@rupdf/wasm`) e `RenderPool` em Web Worker
├── crates/                     # 20 crates do workspace em Rust puro `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 codecs de códigos de barras 1D/2D em Rust puro + deskew/despeckle
│   ├── cli/                    # CLI multicall `rupdf` de 43 subcomandos + `rupdf-raster`
│   ├── codec/                  # Filtros de fluxo, mais de 15 codecs de imagem, criptografia em Rust puro
│   ├── color/                  # Gerenciamento de cores ICC v2/v4, separações CMYK/especiais, sobreimpressão
│   ├── core/                   # Geometria, limites, cancelamento, arquivos, detecção de mais de 29 formatos
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` independentes de formato
│   ├── font/                   # OpenType/CFF/Type 1, shaping HarfRust, CMaps Adobe, subsetting
│   ├── js/                     # Motor JavaScript medido e em sandbox (`boa_engine`)
│   ├── mcp/                    # Servidor em sandbox Model Context Protocol JSON-RPC 2.0 (11 ferramentas)
│   ├── ocr/                    # OCR `ocrs`/`rten` e Safetensors em Rust puro + inteligência de layout/gráficos/KV
│   ├── output/                 # 34 escritores não PDF (raster, TIFF, impressão, EPS, SVG, Office, RAG)
│   ├── parity/                 # Paridade diferencial, corpus selvagem, gates veraPDF e linearização
│   ├── pdf/                    # Motor independente PDF 1.0-2.0, editor, tarjamento, assinatura, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, e-books, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Rasterizador por software de cobertura exata, `Pixmap`, faixas e blocos
│   ├── ruoffice/               # Fachada enxuta de Office em Rust puro (`OfficeDocument`, templates, exportação PDF)
│   ├── rupdf/                  # Fachada unificada `Send + Sync` com 7 features modulares do Cargo
│   ├── stext/                  # Texto estruturado, ordem de leitura, tabelas de 5 estratégias, busca por trigramas/aproximada
│   ├── viewer/                 # Visualizador desktop multiplataforma (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # Verificação do workspace e automação de corpus externos
├── docs/
│   ├── images/                 # Banners SVG adaptáveis claro/escuro Folded-Forge para a página inicial
│   └── ...                     # Portal de 25 páginas no GitHub Pages / Material for MkDocs e READMEs localizados
├── fuzz/                       # 13 harnesses isolados do libFuzzer
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Manifesto de corpus externo fixado com SHA-256 e fixtures
├── tools/                      # Auxiliares de oráculo diferencial
├── .readthedocs.yaml           # Configuração opcional de espelho Read the Docs v2
├── Cargo.toml                  # Manifesto do workspace de 20 crates e lints forbid(unsafe_code)
├── CONTRIBUTING.md             # Regras de implementação independente e checklist de PR
├── LICENSE                     # GNU Affero General Public License v3.0 ou posterior
├── SECURITY.md                 # Política de relato de vulnerabilidades e versões suportadas
├── THIRD_PARTY_NOTICES.md      # Atribuição completa de dependências, fontes, CMap e listas de glifos
├── deny.toml                   # Política de build zero C/C++ e lista de licenças SPDX permitidas
├── mkdocs.yml                  # Configuração do Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Toolchain Rust stable fixada + componentes rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Créditos e licença

O RuPDF é uma implementação independente. Contribuidores estudam especificações abertas e motores consolidados sem copiar código. As regras completas de contribuição estão em [`CONTRIBUTING.md`](../../CONTRIBUTING.md), o relato de segurança está em [`SECURITY.md`](../../SECURITY.md) e as atribuições de crates de terceiros, fontes, CMap e listas de glifos estão em [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). O portal completo de documentação de usuário e API está hospedado em **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (fonte em [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts e skrifa](https://github.com/googlefonts/fontations)** e **[fontique](https://github.com/linebender/parley)** para shaping OpenType, decodificação de contornos e descoberta de fontes do sistema em Rust puro.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** e **[comrak](https://github.com/kivikakk/comrak)** para layout HTML5, CSS Flexbox/Grid e CommonMark.
- **[ocrs e rten](https://github.com/robertknight/ocrs)** para OCR neural offline em Rust puro, e **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** para visualização nativa por GPU e acessibilidade de leitores de tela do SO.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` com Font Exception) e **Adobe CMap Resources &amp; Glyph List** (BSD de 3 cláusulas).

Licenciado sob a **GNU Affero General Public License v3.0 ou posterior (`AGPL-3.0-or-later`)**. Consulte [`LICENSE`](../../LICENSE) para o texto completo.
