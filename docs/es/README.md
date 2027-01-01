<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Idioma:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rápido. Seguro. Rust puro.

**RuPDF lee, renderiza, edita, firma y censura archivos PDF.** También convierte suites Office, libros electrónicos, gráficos vectoriales e imágenes a más de 35 formatos. Todo se ejecuta sin conexión en un motor Rust puro sin dependencias C ni C++, con CLI, visor de escritorio, WebViewer, servidor MCP y seis enlaces de lenguajes.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.5-168349?style=flat-square&logo=github&logoColor=white" alt="Lanzamiento v0.1.0-beta.5"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android y WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Estado de CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Más de 29 formatos de entrada y más de 35 de salida"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edición 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentación"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licencia AGPL-3.0-or-later"></a>

<a href="#download">Descarga</a> · <a href="#quickstart">Inicio rápido</a> · <a href="#features">Funciones</a> · <a href="#independent-benchmarks">Rendimiento</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Seguridad</a> · <a href="#build-it-yourself">Compilar</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.5-168349?style=for-the-badge&logo=github&logoColor=white" alt="Descargar v0.1.0-beta.5"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Leer la documentación"></a>

</div>

---

> **Estado beta (`v0.1.0-beta.5`):** Listo para evaluación, renderizado PDF, extracción de texto, censura verificada y conversión de documentos. La escritura de PDF/A y PDF/UA sigue en beta activa. Verifique los archivos críticos de archivo o accesibilidad con [`veraPDF`](https://verapdf.org/) externo (y un lector de pantalla o PAC para PDF/UA). Consulte [Límites conocidos](../reference/known-limits.md), [Solución de problemas](../guides/troubleshooting.md) y [`CHANGELOG.md`](../../CHANGELOG.md). La documentación está en **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (espejo en [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Vista previa del visor de escritorio GPU nativo de RuPDF mostrando un PDF científico con un diagrama de dispersión vectorial incrustado" width="900"></a>
</p>
<p align="center"><em><strong>Visor de escritorio GPU nativo de RuPDF (<code>rupdf-viewer</code>).</strong> Renderizado multipestaña, búsqueda instantánea, gestión de color ICC, anotaciones, AcroForms y censura (<a href="../guides/viewer.md">Guía del visor</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 ¿Qué archivo debo descargar?

Obtenga binarios verificados de **`v0.1.0-beta.5`** y `SHA256SUMS.txt` en **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.5)** (los registros crates.io, PyPI, npm, NuGet y Maven Central aún no están publicados en beta):

| Su objetivo | Descargue este archivo (`v0.1.0-beta.5`) | Siguiente paso |
|---|---|---|
| **Visor de escritorio Windows** | `RuPDF-Viewer-v0.1.0-beta.5-windows-x64.msi` | Ejecute el instalador (también disponible para `x86` y `arm64`) |
| **Línea de comandos Windows** | `rupdf-v0.1.0-beta.5-windows-x64.msi` | Ejecute el instalador, abra una terminal y ejecute `rupdf --version` |
| **Visor de escritorio macOS** | `RuPDF-Viewer-v0.1.0-beta.5-macos-universal.dmg` | Abra el `.dmg` y arrastre `RuPDF Viewer` a Aplicaciones |
| **Línea de comandos macOS** | `rupdf-v0.1.0-beta.5-macos-universal.tar.gz` | Extraiga el archivo y coloque `rupdf` en su `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.5_amd64.deb` | Ejecute `sudo apt install ./rupdf_0.1.0.beta.5_amd64.deb` (también `arm64`) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.5-1.x86_64.rpm` | Ejecute `sudo dnf install ./rupdf-0.1.0.beta.5-1.x86_64.rpm` (también `aarch64`) |
| **Linux antiguo / Alpine / contenedores** | `rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` | Extraiga y ejecute directamente (cero bibliotecas dinámicas) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b5-cp39-abi3-*.whl` para su SO | Ejecute `pip install --find-links . pyrupdf --pre` (**no** instale `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.5.nupkg` | Ejecute `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.5.jar` | Añada al classpath (extrae y guarda en caché las bibliotecas JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.5-android.aar` | Coloque en `app/libs/` (incluye las 4 ABI) |
| **Apple iOS y macOS** | `rupdf-v0.1.0-beta.5-apple-xcframework.zip` | Descomprima y añada como dependencia local de Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.5.tar.gz` | Desempaquete y ejecute `npm install` sobre el archivo incluido |

Actualizar un paquete Debian `.deb` desde `v0.1.0-beta.2` requiere ejecutar una sola vez `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb`. Los metadatos del paquete usan `0.1.0~beta.5` para que la versión final `0.1.0` se actualice sin problemas. Consulte la [Guía de instalación](../getting-started/installation.md) completa para SDKs C/C++, funciones de Cargo y plantillas de gestores de paquetes.

<a id="quickstart"></a>

## ⚡ Inicio rápido en 3 comandos

```bash
# Renderizar páginas a PNG a 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extraer texto plano en orden de lectura (pase --keep-hyphens para conservar los guiones de fin de línea)
rupdf draw -F txt -o report.txt report.pdf

# Eliminar PII y todos los adjuntos incrustados de forma permanente (verifica la salida antes de salir con 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Qué incluye RuPDF

| Área | Puntos destacados |
|---|---|
| 🖼️ **Renderizado y visualización** | Rasterizador software en Rust puro, gestión de color ICC v2/v4, sobreimpresión CMYK, bandas a 600+ DPI (`rupdf raster`), visor de escritorio GPU (`rupdf-viewer`) y WebViewer sin frameworks (`apps/webviewer/`). |
| 🔄 **29+ entradas a 35+ salidas** | Abre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT heredados, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` no compatible), OFD, cómics y más de 15 códecs de imagen. Exporta a PDF, EPS, SVG, imágenes, flujos de impresión, Markdown, Office o EPUB con `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Edición, formularios y firma** | Edición inmutable por instantáneas, `merge`/`split`/`resize` que preservan etiquetas, AcroForms, `multifill`, XFDF/FDF, sellos y numeración Bates, validación y escritura beta de PDF/A (`1b`–`4f`) y PDF/UA (`1`/`2`, `rupdf pdfua`), PDF/X, Factur-X/ZUGFeRD y firmas SHA-256 PAdES / Ed25519. |
| 🔍 **Texto, tablas, OCR y RAG** | Extracción en orden de lectura por página (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), detección de tablas con 5 estrategias, fragmentos RAG con encabezados (`rupdf chunks`), búsqueda por trigramas y difusa, OCR offline (`ocrs`/`rten`) y 21 simbologías de códigos de barras. |
| 🔐 **Censura real y endurecimiento** | Limpieza de flujos de contenido, píxeles, destinos de enlace, formularios en flujo, OCG, etiquetas de página, metadatos JPEG y todos los adjuntos. Incluye verificación obligatoria tras guardar en cadenas, nombres PDF no estándar y flujos. `#![forbid(unsafe_code)]` en todo el workspace, `--timeout` y `--strict-warnings`. |
| 🧩 **Crates modulares, MCP y SDKs** | Crate unificado `rupdf` (7 funciones Cargo aditivas), crate ligero `ruoffice`, CLI de 44 subcomandos (`rupdf`, incl. `pdfua` y `raster`), servidor MCP aislado de 11 herramientas (`rupdf-mcp`) y enlaces C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift y `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Pruebas independientes (`v0.1.0-beta.4`, 31 de diciembre de 2026)

Una auditoría independiente midió los binarios publicados de **`v0.1.0-beta.4`** el 31 de diciembre de 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, un hilo al renderizar salvo indicación). Consulte [Pruebas de rendimiento y verificación](../benchmarks/index.md) para ver las tablas completas, conversiones y correcciones de `v0.1.0-beta.5`, y [Límites conocidos](../reference/known-limits.md) para advertencias.

| Prueba | RuPDF `beta.4` | MuPDF `1.28.7` | PDFium `162.0` | Notas y actualizaciones de `v0.1.0-beta.5` |
|---|---|---|---|---|
| **Archivos mixtos** (40 nuevos / 40 conocidos, 1 arranque/archivo) | **`8.6 s`** / **`10.7 s`** | `11.6 s` / `12.0 s` | `13.4 s` / `14.0 s` | N.º 1 en total en las 8 columnas de velocidad. Solo trabajo `8.4 s` / `10.5 s` (hayro `13.3 s` / `13.8 s`) |
| **Documentos largos** (10 nuevos / 12 conocidos, 1 arranque/archivo) | **`22.0 s`** / **`25.0 s`** | `25.5 s` / `31.7 s` | `46.2 s` / `33.0 s` | Solo trabajo `21.9 s` / `24.9 s` (hayro `33.1 s` / `40.4 s`). Escaneos ~2&times; más rápidos que en `beta.3` |
| **Multihilo** (300 páginas, 8 hilos, CLI) | **`2.7 s`** | `12.8 s` | Monohilo | 1 hilo `8.3 s` frente a `13.5 s` de MuPDF. El pico de RAM en 40 archivos nuevos bajó de `156 MB` a **`92 MB`** (`28 MB` típico) |
| **Velocidad de texto** (40 archivos nuevos / 40 conocidos) | **`0.89 s`** / **`0.90 s`** | `1.61 s` / `1.95 s` | `3.39 s` / `3.74 s` | Multihilo por defecto. Monohilo `-T 1` `1.50 s` frente a `1.51 s` de MuPDF (`beta.3` era `2.16 s`) |
| **Precisión visual** (233 inéditos / 1,283 previos) | **`0 / 404`** / `1 / 1,902` | `1 / 407` / `25 / 1,955` | `0 / 416` / `3 / 1,939` | `0` valores atípicos inéditos en GovDocs1. La única diferencia previa dibujó `Arial Black` con el grosor correcto |
| **Precisión de texto** (254 web / 15 artículos, palabras y orden) | `97.67%` / `93.57%` & `95.47%` / `96.51%` | `97.11%` / `97.93%` & `94.13%` / `98.17%` | `97.85%` / **`98.22%`** & `94.28%` / `98.06%` | Los artículos subieron de `93.75%` a `96.51%` en orden. `beta.5` añade `--keep-hyphens` (`V-19`) y ordenación web por etiquetas (`U-10`) |
| **PDF dañados** (3,800 archivos corrompidos nuevos) | **`0` fallos / `0` bloqueos** (`3,339` abiertos) | `0` fallos (`2` &gt;15 s) | `0` fallos (`1` &gt;15 s) | `88%` abiertos (hayro `708` fallos, Poppler `1` fallo). El `42%` de aperturas exclusivas de RuPDF salieron en blanco con avisos |
| **Censura y firmas** (63 escondites / 18 firmas) | **`0` fugas** (`54` limpios, `9` rechazados), **`18/18`** firmas | — | — | Cero fugas en 45 lugares antiguos y 18 nuevos. El CI de `beta.5` verifica `0.0000%` de diferencia en `clean -S` CFF sobre `mutool` y `pdftoppm` (`V-17`) |
| **Colores de impresión** (500 parches CMYK, CIE76) | `4.0` prom. (`beta.3` `2.8`) | **`0.2`** prom. | `0.7` prom. | El `K` oscuro retrocedió en `beta.4` (`V-18`). El CI de `beta.5` mide **`1.418`** prom. (`1.210` en `K=100%`) frente a `mutool` y `pdfium` |
| **PDF/A y PDF/UA** (corpus completo `veraPDF`) | **`1,162/1,333`** PDF/A (`87%`), `140/240` PDF/UA | — | — | El CI de `beta.5` logra **`89.27%`** (`1,348 TP / 37 FP`, `0` FP en PDF/UA), **`37/37`** en escritura UA-1 y **`37/37`** en UA-2, y **`0.00`** MAE en `DjVuLibre` |

---

<a id="cli-and-sdks"></a>

## 💻 Ejemplos rápidos de código

### Rust (`rupdf` y `ruoffice`, Edición 2024, MSRV 1.93)

Los crates aún no se publican en crates.io durante la fase beta, así que utilice la etiqueta fijada de Git:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5" }
# Compilación mínima solo PDF:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.5", default-features = false, features = ["pdf"] }
# Crate ligero solo Office (sin JS, OCR ni códigos de barras):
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

El nombre oficial del paquete es **`pyrupdf`** (no `rupdf`, que pertenece a otro proyecto en PyPI). Instale una rueda descargada con `pip install --find-links . pyrupdf --pre`:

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

### Todos los enlaces de lenguajes y guías de migración

| Ecosistema | Inicio rápido | Documentación |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Referencia de Python](../reference/python.md) · [Desde PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS y WebViewer** | `cd apps/webviewer && npm install && npm start` | [Referencia WASM y TS](../reference/wasm-typescript.md) |
| **C11 y C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Referencia C, C++ y C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Referencia C, C++ y C#](../reference/c-cpp-csharp.md) |
| **Java, Android e iOS** | `rupdf-java-0.1.0-beta.5.jar`, `rupdf-v0.1.0-beta.5-android.aar`, `RuPDF.xcframework` | [Java, Android e iOS](../reference/java-android.md) |
| **Migrar desde otras herramientas** | Tablas comparativas de CLI y API | [Desde MuPDF](../migration/from-mupdf.md) · [Desde PDFium, Poppler y qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Seguridad y protección

- **Motor 100% en Rust seguro.** Los 20 crates del workspace aplican `#![forbid(unsafe_code)]`, y `cargo deny` prohíbe `cc`, `cmake` y `bindgen` en el motor central, la CLI, MCP y WebAssembly.
- **Recursos acotados y advertencias estrictas.** Límites `Limits`, topes de Form XObject planos y anidados (`1,000,000`) con una protección contra recursión amplificada en `4,096`, `--timeout <secs>`, `--max-form-expansions` y `--strict-warnings` protegen los servidores frente a archivos hostiles.
- **Censura verificada y reporte privado.** `rupdf redact` limpia flujos de contenido, píxeles, destinos de enlace, formularios en flujo, nombres OCG, etiquetas de página, metadatos JPEG y todos los adjuntos con `--scrub-attachments`. Luego reabre y verifica cadenas, nombres PDF no estándar y flujos antes de salir con `0`. Informe problemas de seguridad en privado mediante [`SECURITY.md`](../../SECURITY.md) y lea el [Modelo de seguridad](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Compilar desde el código fuente

Requiere Rust `1.93+` (canal `stable` en [`rust-toolchain.toml`](../../rust-toolchain.toml), Edición 2024) sin compiladores C ni C++ para bibliotecas centrales, CLI, MCP o WebAssembly. En escritorio Linux al compilar `rupdf-viewer`, instale cabeceras de ventanas del sistema (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # CLI multicall rupdf + rupdf-raster
cargo install --path crates/viewer  # Visor de escritorio GPU
cargo install --path crates/mcp     # Servidor MCP aislado
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Documentación, créditos y licencia

- **Documentación:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (espejo en Read the Docs en **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, fuente en [`docs/index.md`](../index.md)).
- **Gobernanza del proyecto:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) y [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Dependencias clave de código abierto:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts y skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs y rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) y [AccessKit](https://github.com/AccessKit/accesskit). Incluye fuentes URW Base 35 (`AGPL-3.0-or-later` con excepción de fuentes) y Adobe CMap Resources & Glyph List (BSD de 3 cláusulas).

Publicado bajo la licencia **GNU Affero General Public License v3.0 o posterior (`AGPL-3.0-or-later`)**. Consulte [`LICENSE`](../../LICENSE) para ver el texto completo.
