<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Idioma:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rápido. Seguro. Rust puro.

Un motor documental independiente y 100% seguro en memoria (`#![forbid(unsafe_code)]`), construido desde cero en Rust puro sin dependencias de motores C/C++. Cubre PDF, Office, libros electrónicos, EPS, SVG, OCR, códigos de barras, censura permanente, firma digital y RAG mediante los crates modulares `rupdf` y `ruoffice`. El espacio de trabajo incluye una CLI de 43 subcomandos, un visor de escritorio GPU, un WebViewer para navegador, un servidor MCP aislado y seis enlaces nativos de lenguajes.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android y WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Estado de CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Más de 29 formatos de entrada y más de 35 de salida"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edición 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentación"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licencia AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Por qué existe</a> · <a href="#overview">Resumen</a> · <a href="#independent-benchmarks">Pruebas de rendimiento</a> · <a href="#download">Descarga</a> · <a href="#the-tour">Recorrido</a> · <a href="#security-and-safety">Seguridad</a> · <a href="#cli-and-sdks">CLI y SDKs</a> · <a href="#faq">Preguntas frecuentes</a> · <a href="#build-it-yourself">Compilar</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Descargar v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Leer la documentación"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Por qué existe

Los archivos PDF, paquetes de Office, fuentes tipográficas e imágenes incrustadas de origen no confiable constituyen una de las superficies de análisis de mayor riesgo en el software moderno. Sin embargo, la mayoría de las canalizaciones documentales todavía combinan bibliotecas C y C++ de hace décadas para el renderizado con entornos separados para conversión de Office y OCR. También dependen de superposiciones visuales frágiles para la censura y de bloqueos de contexto por hilo que chocan con servidores multinúcleo y WebAssembly.

**RuPDF** sigue un enfoque desde cero. Cada analizador, códec de imágenes, canalización de color ICC, moldeador OpenType, rasterizador por software, motor de maquetación de Office y libros electrónicos, códec de códigos de barras, motor OCR y firmante criptográfico vive dentro de un único espacio de trabajo en Rust puro con `#![forbid(unsafe_code)]`. El motor tiene cero dependencias C/C++ y expone instantáneas de documentos inmutables `Send + Sync`. Un solo motor impulsa una CLI multipropósito de 43 subcomandos, un visor de escritorio nativo por GPU, un WebViewer para navegador, un servidor MCP aislado, crates modulares de Rust (`rupdf` y `ruoffice`) y seis enlaces nativos de lenguajes.

> **Estado beta (`v0.1.0-beta.2`):** El renderizador, la recuperación de archivos dañados, el motor de censura y el verificador de firmas de RuPDF se auditaron de forma independiente el 28–29 de diciembre de 2026 frente a MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf y pyHanko. Las API públicas y las comprobaciones de conformidad PDF/A siguen madurando, y los paquetes en crates.io, PyPI (`pyrupdf`), npm y NuGet aún no están publicados. Para la certificación archivística PDF/A con validez legal, ejecute [`veraPDF`](https://verapdf.org/) externo junto con RuPDF.

---

<a id="overview"></a>

## 🚀 Resumen

RuPDF unifica documentos de diseño fijo, libros electrónicos adaptables, suites ofimáticas modernas y heredadas, gráficos vectoriales e imágenes ráster detrás de una única canalización en Rust puro segura para múltiples hilos. Todo se ejecuta sin conexión, sin cadenas de herramientas de compilación C/C++ y sin llamadas de red silenciosas.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Velocidad de clase C/C++ con seguridad</h3><p><b>0.21%</b> de tasa de valores atípicos visuales independientes en 572 PDF, empatando con PDFium y hayro, con <b>0 fallos críticos</b> en 5,000 archivos dañados. Empata con MuPDF y PDFium en 1,200 páginas de libros (<code>27.7 s</code>, solo trabajo) y es <b>~2.5&times; más rápido</b> que MuPDF CLI en 8 hilos.</p></td>
<td width="33%" valign="top"><h3>🔐 Seguridad y censura real</h3><p>Política global de <code>#![forbid(unsafe_code)]</code> y cero motores C/C++, límites en tiempo de interpretación con <code>Limits</code>/<code>--timeout</code>, <b>36/39</b> limpiezas de censura por defecto (más limpieza de <code>/AF</code> y escaneo tras guardar en <code>beta.2</code>) y <b>16/16</b> ataques de manipulación de firmas detectados.</p></td>
<td width="33%" valign="top"><h3>🖥️ Un motor en todas partes</h3><p><b>Más de 29</b> entradas a <b>más de 35</b> salidas (PDF, Office, EPS, libros electrónicos, OCR, 21 códigos de barras), crates modulares <code>rupdf</code> y ligero <code>ruoffice</code>, CLI de 43 subcomandos, visor de escritorio GPU, WebViewer, servidor MCP y 6 SDK nativos.</p></td>
</tr>
</table>

### ✨ Qué incluye RuPDF

| Área | Aspectos destacados |
| :--- | :--- |
| 🖼️ **Renderizado y visualización** | Rasterizador por software de cobertura exacta, gestión de color ICC v2/v4, sobreimpresión CMYK y tintas planas, transmisión en bandas a 600+ DPI (`rupdf raster`), visor de escritorio nativo GPU con `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) y WebViewer inicial para navegador (`apps/webviewer/`). |
| 🔄 **Conversión universal** | **Más de 29 formatos de entrada** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT heredados, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, cómics y más de 15 códecs de imagen) a **más de 35 salidas** mediante perfiles de una sola opción (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Edición, firma y censura** | Instantáneas inmutables `Edit`/`History`, AcroForms y XFDF/FDF/`multifill`, sellos eliminables y numeración Bates, firma PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) y Ed25519, facturas electrónicas Factur-X/ZUGFeRD y censura real sobre el flujo de contenido con `--scrub-attachments`. |
| 🔍 **Texto, tablas y RAG** | Extracción en orden de lectura y orden de flujo de contenido (`--order stream`), detección de tablas puntuada con 5 estrategias, fragmentación RAG contextualizada por encabezados (`rupdf chunks` además de `tsv`, `hocr`, `alto`, `exact-html`), búsqueda por trigramas y difusa tolerante a OCR, y `rupdf intel` para MathML, gráficos y pares clave-valor. |
| 🏷️ **OCR y 21 códigos de barras** | OCR neuronal selectivo sin conexión en Rust puro (`ocrs`/`rten` y Safetensors) que produce capas `ocr.pdf` buscables, además de codificación y decodificación en Rust puro de las 21 simbologías de códigos de barras 1D/2D ISO/IEC y SMPTE con recuperación automática ante inclinación y ruido. |
| 🧩 **Crates modulares y SDKs** | 7 características Cargo aditivas en `rupdf` + el crate ligero de Office `ruoffice`, CLI multipropósito de 43 subcomandos, servidor MCP aislado con 11 herramientas (`rupdf-mcp`), además de C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android AAR de 4 ABI, Apple iOS/macOS XCFramework y `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Pruebas de rendimiento independientes

Una auditoría independiente midió los binarios de lanzamiento de `v0.1.0-beta.1` el 29 de diciembre de 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, salida sin comprimir a 150 DPI, mediana de 3 ejecuciones y 2 ejecuciones en libros largos). A continuación se muestran tanto los tiempos de **solo trabajo** (sin arranque) como los de **un arranque por archivo**. Esos archivos eran desconocidos el 28 de diciembre y los hallazgos posteriores guiaron las correcciones de `v0.1.0-beta.2`, por lo que los próximos lanzamientos se evaluarán sobre un corpus nuevo reservado. Consulte [Pruebas de rendimiento y verificación](../benchmarks/index.md) para ver intervalos de confianza, advertencias y controles de CI.

| Prueba de rendimiento | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Otros motores |
|---|---|---|---|---|
| **Precisión visual** (572 PDF de GovDocs1 + SafeDocs, 1,031 páginas, tasa de atípicos independientes, menor es mejor) | **`0.21%`** (2/952 páginas, **98.9%** de coincidencia con MuPDF) | `0.41%` (4/965 páginas) | `0.21%` (2/967 páginas) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 páginas) |
| **Libros largos** (12 &times; 100 páginas = 1,200 páginas, solo trabajo) | `27.7 s` (empate) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Archivos mixtos, solo trabajo** (40 archivos &le;8 p., sin arranque) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Archivos mixtos, 1 arranque/archivo** (40 archivos &le;8 p., arranque incluido) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Arranque** (página en blanco / escaneo de fuente no incrustada) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Multihilo** (8 hilos, 300 páginas, mediana de 3 ejecuciones, solo CLI) | **`3.7 s`** (**~2.5&times; más rápido** que MuPDF CLI) | `9.0 s` | Monohilo | 1 hilo `9.6 s` frente a MuPDF CLI `13.0 s` (quienes usan la biblioteca MuPDF pueden paralelizar páginas directamente) |
| **PDF dañados** (5,000 archivos corrompidos aleatoriamente) | **`0` fallos / `0` bloqueos** (`4,330` abiertos, `670` rechazados) | `0` fallos (`2,919` abiertos) | `0` fallos (`2,892` abiertos, `1` &gt;15 s) | Poppler `1` fallo (`2` &gt;15 s), hayro `986` fallos. El 37% de 260 archivos abiertos solo por RuPDF salieron en blanco con advertencias |
| **Pico de RAM en renderizado ante DoS hostil** (16 archivos adversarios) | **`532 MB`** | — | `5.1 GB` | RAM típica en 40 archivos: RuPDF `31 MB` frente a MuPDF/PDFium `24 MB`, Xpdf `20 MB` |
| **Exhaustividad de censura** (39 escondites, modo por defecto) | **`36 / 39`** limpiados *(sin `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` por defecto, `25 / 39` extra. `beta.2` corrige limpieza de `/AF` y añade verificación tras guardar |
| **Manipulación de firmas** (16 ataques falsificados/modificados) | **`16 / 16`** detectados | — | — | Iguala a `pyHanko 0.38.2` (`21/21` válidas + manipuladas) |

---

<a id="download"></a><a id="install"></a>

## 📥 Descarga e instalación

Las compilaciones automatizadas de GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) publican artefactos verificados y `SHA256SUMS.txt` para **`v0.1.0-beta.2`** en **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**, validados mediante pruebas de humo de consumidor en contenedores limpios Debian 12, Node 22, JVM 17 y Python:

| Plataforma / Destino | Formatos de paquete (`v0.1.0-beta.2`) | Notas |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` y `.zip`, `RuPDF-Viewer-*.msi`/`.zip` dedicado, SDK C compartido `rupdf-c-sdk-*.zip` y estático `rupdf-c-static-*.zip` | `rupdf.exe` multipropósito + envoltorio `rupdf-raster.cmd` + `rupdf-mcp.exe` con `VERSIONINFO` y fecha de lanzamiento incrustadas. Incluye plantillas de Winget y Scoop |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, SDK C/C++ compartido y estático `.tar.gz` | Compilaciones nativas para Apple Silicon, Intel y Universal2. Plantillas de fórmula y cask de Homebrew en `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, `musl` estático, `i686`, `armv7`) | CLI y `rupdf-viewer` dedicado `.tar.gz`, `.deb`, `.rpm`, SDK C/C++ compartido y estático `.tar.gz` | Las compilaciones de escritorio apuntan a `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) junto con binarios `musl` estáticos sin dependencias. Incluye plantillas AppImage y Flatpak |
| **SDK Apple iOS y macOS** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | Paquete SwiftPM (`Package.swift`, `RuPDF.xcframework` para iOS, Simulator y macOS, `opt-level = "s"`), envoltorio Swift y app de ejemplo SwiftUI |
| **SDK Android** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Incluye las 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + `AndroidDrawDevice` sin copias + ejemplo en Jetpack Compose |
| **Paquetes de lenguajes** | Ruedas Python `pyrupdf` `cp39-abi3` + sdist limpio, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (extrae automáticamente nativos incrustados) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Precompilados para Linux/macOS/Windows. Verifique cada descarga con `SHA256SUMS.txt` |

### Rust (Cargo, Edición 2024, MSRV 1.93)

Los crates aún no se publican en crates.io durante el ciclo beta, así que utilice por ahora la etiqueta fijada de Git:

```toml
[dependencies]
# Motor completo (características por defecto: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Compilación mínima solo para PDF (características aditivas, omita lo que no necesite):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Crate hermano ligero solo para Office (sin dependencias de JS, OCR ni códigos de barras):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Consulte la [Guía de instalación](../getting-started/installation.md) completa para opciones de compilación cruzada, compilaciones Android con `cargo-ndk` y plantillas de gestores de paquetes en `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Recorrido

### 📄 Renderizado, edición y estándares

- **Renderizado de clase C/C++ en Rust seguro.** El avance de líneas de barrido DDA en punto fijo, la caché de contornos por fuente sin bloqueos mediante `OnceLock`, una caché L1 de glifos de 2,048 ranuras y la transmisión directa de páginas completas (`PdfDocument::interpret_into`) mantienen el renderizado veloz. La canalización admite RGB, Gray y CMYK de 8/16 bits, pruebas de color ICC, sobreimpresión, máscaras suaves y glifos de color OpenType SVG/COLR.
- **Edición PDF inmutable con historial de instantáneas.** Cree, combine, intercale a doble cara, divida, recorte, divida en pósteres, linealice (`clean -l`), cree subconjuntos de fuentes y aplane (`bake`) mediante instantáneas inmutables. Edite widgets AcroForm, rellene por lotes desde CSV/JSON (`multifill`), intercambie FDF/XFDF y aplique sellos etiquetados eliminables, marcas de agua, encabezados/pies de página y numeración Bates.
- **Estándares, facturas electrónicas y firma criptográfica.** Valide y convierta hacia PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) y PDF/X (`1a`/`3`/`4`), e incruste facturas XML Factur-X, ZUGFeRD o XRechnung y portafolios `/Collection`. Aplique o verifique firmas SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP y `/MAC` según ISO/TS 32004.

### 🔄 Conversión universal, Office y EPS

- **Más de 29 formatos de entrada a más de 35 salidas.** Abra formatos de diseño fijo, adaptables, archivos comprimidos, imágenes y Office detrás de una sola API `Document`. Exporte a PDF, EPS, SVG, PNG, JPEG, JP2, TIFF multipágina, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX o EPUB, o elija valores predeterminados por objetivo con `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Lectura y escritura acotada de EPS en Rust puro.** `DocumentFormat::Eps` decodifica cabeceras ASCII `%!PS-Adobe-` EPSF y binarias DOS EPS usando un subconjunto gráfico acotado de PostScript (`copy` más control de flujo limitado en pasos y profundidad, indicando cualquier operador no admitido). `OutputFormat::Eps` emite `%!PS-Adobe-3.0 EPSF-3.0` limpio con `%%BoundingBox` y `%%HiResBoundingBox` exactos.
- **Crate ligero `ruoffice`, `Story` HTML y plantillas Mustache.** Dependa de `ruoffice` cuando solo necesite DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX u Office heredado sin dependencias de JS, OCR ni códigos de barras. Genere archivos PDF paginados desde HTML5/CSS/Taffy con `Story`, o rellene plantillas Mustache HTML y Word `.docx` con `rupdf template`.

### 🔍 Extracción de texto, OCR y códigos de barras

- **Texto estructurado con orden seleccionable.** Extraiga texto semántico, estilos y cuadriláteros ajustados de caracteres con `ReadingOrder::Automatic`, `Layout`, `Tags` o el orden directo del flujo de contenido (`--order <auto|stream|layout|visual|tags>`). La versión `0.1.0-beta.2` añade preservación de glifos de espacio y punto, detección de espaciado entre letras, unión de fragmentos en la misma línea base y orden de texto plano por página.
- **Tablas, fragmentos RAG e inteligencia documental.** Ejecute extracción de tablas puntuada con 5 estrategias (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) y fragmentación RAG contextualizada por encabezados (`rupdf chunks` además de `tsv`, `hocr`, `alto`, `exact-html`). Sume búsqueda persistente por trigramas o difusa adaptada a OCR (`rupdf grep`) y extracción de diseño, gráficos a tablas, pares clave-valor y MathML (`rupdf intel`).
- **OCR sin conexión en Rust puro y 21 simbologías de códigos de barras.** Convierta páginas escaneadas o regiones de solo imagen en archivos `ocr.pdf` buscables usando pesos neuronales locales `.rten` (`ocrs`/`rten`) o Safetensors sin descargas automáticas. Codifique o decodifique las 21 simbologías de códigos de barras 1D/2D ISO/IEC y SMPTE con corrección automática de inclinación y eliminación de ruido para escaneos torcidos o ruidosos.

### 🖥️ Visor de escritorio, WebViewer y MCP

- **Visor de escritorio nativo GPU (`rupdf-viewer`).** Este visor multipestaña multiplataforma con `wgpu`, `winit` y `AccessKit` incluye caché LRU acotada de mosaicos, modo oscuro que conserva las fotografías, tinte bitono y luz nocturna. Añade búsqueda directa e inversa SyncTeX, carga progresiva por rangos HTTPS, diálogo interactivo de opciones de impresión (`PrintOptions`), anotaciones, AcroForms y mapas de teclas JSON personalizables.
- **WebViewer de navegador sin frameworks (`apps/webviewer/`).** Visor listo para usar en tema claro/oscuro impulsado por `@rupdf/wasm` y `RenderPool` con Web Workers, con arrastrar y soltar, miniaturas, zoom, resaltado de búsqueda, copia de texto, exportación a PNG y paneles de metadatos y esquema.
- **Servidor MCP aislado (`rupdf-mcp`) y CLI multipropósito (`rupdf`).** Exponga 11 herramientas documentales mediante JSON-RPC 2.0 por entrada/salida estándar dentro de sandboxes estrictos canonizados `AllowedRoot`. Automatice flujos de trabajo con el binario multipropósito `rupdf` de 43 subcomandos, incluidos `rupdf raster` y secuencias de comandos JS aisladas `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Seguridad y protección

Los documentos no confiables se tratan como entradas hostiles en todas las capas del espacio de trabajo.

- **Seguridad en tiempo de compilación y política de cero motores C/C++.** Los 20 crates del espacio de trabajo exigen `#![forbid(unsafe_code)]` y `#![forbid(unsafe_op_in_unsafe_fn)]`, mientras `cargo deny` prohíbe `cc`, `cmake` y `bindgen` en el motor principal, la CLI, MCP y WebAssembly.
- **Límites estrictos de recursos, tiempos de espera y advertencias estrictas.** `Limits` y `CancelToken` acotan los flujos decodificados, las dimensiones y tasas de descompresión de imágenes antes de asignar memoria, las expansiones de Form XObject en tiempo de interpretación, los eventos de dibujo, el recuento de caracteres, la profundidad de recursión y la ejecución de JS. La CLI añade cancelación global `--timeout <secs>` por temporizador y `--strict-warnings` para que las páginas en blanco o dañadas, los archivos `.xlsx` vacíos, los certificados de firma caducados y los decodificadores no admitidos (como AVIF) nunca pasen desapercibidos.
- **Censura real y cifrado seguro por defecto.** `rupdf redact` reescribe flujos de contenido, limpia píxeles ráster y normaliza comillas rectas o tipográficas y guiones. Advierte sobre `uninspected_attachments` (incluidos los archivos `/AF` del documento y de las páginas) y elimina los enlaces de adjuntos y los flujos `/EF` subyacentes con `--scrub-attachments`. Un escaneo obligatorio de reapertura tras guardar elimina el archivo de salida y devuelve el código `3` si sobrevive cualquier término censurado. Pasar `-U` o `-O` a `rupdf clean` sin `-E` adopta por defecto `aes-256` de forma segura (`aes-256-gcm` se documenta como una extensión experimental de ISO/TS 32003 con soporte limitado en visores de terceros).
- **Fuzzing continuo, pruebas de estabilidad y notificación de vulnerabilidades.** Trece objetivos libFuzzer en `fuzz/fuzz_targets/`, una prueba de humo de fuzzing de 2,500 iteraciones en CI, una prueba de estabilidad de 1,000 documentos y `0` fallos críticos en 5,000 PDF dañados aleatoriamente protegen la seguridad del analizador. Lea el [Modelo de seguridad y protección](../reference/security-and-safety.md) completo o informe vulnerabilidades en privado mediante [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>Los 20 crates del espacio de trabajo, en detalle</b></summary>

<br>

Veinte crates en Rust puro con `#![forbid(unsafe_code)]` (Edición 2024, MSRV 1.93) conforman un único espacio de trabajo limpio y auditable:

| Crate | Responsabilidad |
|---|---|
| `crates/rupdf` | Fachada multiformato unificada `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, escritores, comparación, validación, redistribución) con 7 características Cargo aditivas |
| `crates/ruoffice` | Fachada ligera de Office en Rust puro (`OfficeDocument`, `OfficePage`, plantillas, `pdf-export` opcional) sin dependencias de JS, OCR ni códigos de barras |
| `crates/core` | Geometría (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), archivos (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Filtros de flujo (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, predictores), más de 15 decodificadores de imagen, criptografía en Rust puro AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Gestión de perfiles ICC v2/v4, espacios de color Device/Calibrated/Lab/Indexed/Separation/DeviceN, pruebas en pantalla, sobreimpresión |
| `crates/font` | Análisis OpenType/TrueType/CFF/Type 1, moldeado HarfRust, CMaps CJK de Adobe, subconjuntos de fuentes, glifos de color (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Motor de JavaScript medido y aislado (`boa_engine`) con presupuestos de pasos, memoria y recursión |
| `crates/display` | Protocolo `Device` agnóstico al formato, grabación/reproducción `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Analizador independiente PDF 1.0–2.0, reparación de XRef, `Edit`/`History` inmutable, intérprete, AcroForms, censura, firma PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Paginación `Story` y `Book` HTML5/CSS/Taffy, libros electrónicos (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), suites de Office, formatos fijos (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), plantillas, XFA |
| `crates/render` | Rasterizador por software de cobertura exacta de área, `Pixmap`, transmisión por bandas, caché densa de glifos/contornos, división en mosaicos |
| `crates/stext` | Extracción de texto estructurado (`TextPage`), reconstrucción del orden de lectura, tablas puntuadas con 5 estrategias, búsqueda exacta/regex/difusa, `SearchIndex` por trigramas, MathML |
| `crates/output` | 34 escritores no PDF (ráster, TIFF multipágina, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Codificador y decodificador en Rust puro para las 21 simbologías 1D/2D con enderezado Radon y eliminación de ruido por mediana |
| `crates/ocr` | OCR selectivo en Rust puro (`ocrs`/`rten` + Safetensors), enderezado/binarización, salidas `ocr.*` e inteligencia de diseño/gráficos/clave-valor |
| `crates/cli` | CLI multipropósito `rupdf` de 43 subcomandos (incluidos `rupdf raster` y host JS `rupdf run`) más binario independiente `rupdf-raster` |
| `crates/viewer` | Visor de escritorio GPU multiplataforma (`wgpu` + `winit` + `AccessKit`) con pestañas, modo oscuro, SyncTeX, transmisión HTTPS y diálogo de impresión |
| `crates/mcp` | Servidor stdio JSON-RPC 2.0 de Model Context Protocol (MCP) con 11 herramientas aisladas en `AllowedRoot` |
| `crates/parity` | Banco de pruebas de paridad diferencial, ejecutor de corpus salvaje de 1,017 PDF, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak y pruebas de rendimiento de CI |
| `crates/xtask` | Verificación del espacio de trabajo, descarga de corpus externos y tareas de automatización |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI y SDKs

### CLI (`rupdf` y `rupdf raster`)

```bash
# Inspeccionar metadatos y renderizar las páginas 1-3 a 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Convertir con perfiles de una sola opción (archive | print | web | rag | editable) o hacia/desde EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Extracción de texto segura para servidor en orden de flujo con tiempo límite cooperativo y advertencias estrictas
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Censura permanente de PII + limpieza de adjuntos incrustados (devuelve 3 si hay 0 coincidencias o archivos sin inspeccionar)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Rasterización de impresión por bandas a 600 DPI mediante el multipropósito `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` y `ruoffice`)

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

El paquete oficial de RuPDF para Python es **`pyrupdf`** (no `rupdf`, que pertenece a otro proyecto en PyPI). Instale una rueda desde GitHub Releases (o `pip install pyrupdf` cuando se habilite la publicación en PyPI):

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
<summary><b>Referencia rápida de los 6 enlaces de lenguajes y el WebViewer</b></summary>

<br>

| Ecosistema | Ruta y paquete | Compilación / Instalación rápida | Guía |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, `abi3-py39` que libera el GIL) | `pip install pyrupdf-*.whl` o `cd bindings/python && maturin develop --release` | [Referencia de Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, `RenderPool` con Web Worker) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Referencia de WASM y TS](../reference/wasm-typescript.md) |
| **WebViewer de navegador** | `apps/webviewer/` (visor inicial sin frameworks) | `cd apps/webviewer && npm install && npm start` | [Referencia de WASM y TS](../reference/wasm-typescript.md) |
| **Apple iOS y macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + ejemplo SwiftUI) | Agregue `rupdf-*-apple-xcframework` descomprimido como dependencia de Swift Package | [Java, Android e iOS](../reference/java-android.md) |
| **Android y JVM 17+** | `bindings/java` (`org.rupdf`, AAR `org.rupdf.android` de 4 ABI) | Coloque `rupdf-*-android.aar` en `app/libs/` o ejecute `cd bindings/java && ./gradlew test` | [Java, Android e iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Referencia de C, C++ y C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, `rupdf.hpp` solo de cabeceras) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Referencia de C, C++ y C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Preguntas frecuentes

<details>
<summary><b>¿Enlaza RuPDF alguna biblioteca de C o C++?</b></summary>
<br>
No se compila ni se enlaza ninguna biblioteca de C o C++ en el motor principal, la CLI, el servidor MCP ni las compilaciones WebAssembly. En cada envío, CI ejecuta <code>cargo deny</code> con una política <code>deny.toml</code> que prohíbe <code>cmake</code>, <code>bindgen</code> y <code>cc</code> en escritorio y <code>wasm32-unknown-unknown</code>, permitiendo una única excepción acotada para ventanas Wayland en Linux dentro de <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>¿Puedo reducir dependencias con características de Cargo o <code>ruoffice</code>?</b></summary>
<br>
Sí. El crate principal <code>rupdf</code> expone siete indicadores aditivos de características (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), todos activados por defecto y verificados bajo <code>--no-default-features</code> en CI. Dependa directamente del crate ligero <code>ruoffice</code> (con <code>pdf-export</code> opcional) si solo necesita documentos de Office y plantillas sin JS, OCR ni códigos de barras. Cubre DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX y DOC/XLS/PPT heredados.
</details>

<details>
<summary><b>¿Cómo se compara RuPDF con MuPDF, PDFium y Poppler?</b></summary>
<br>
En 572 PDF web de GovDocs1 y SafeDocs (1,031 páginas), RuPDF alcanzó una tasa de valores atípicos visuales independientes del <code>0.21%</code> y un <code>98.9%</code> de coincidencia con MuPDF. Eso empata con PDFium y hayro y supera a MuPDF 1.28.7 (<code>0.41%</code>) y Poppler (<code>1.54%</code>). En 12 &times; libros de 100 páginas (solo trabajo), RuPDF empató con MuPDF y PDFium (<code>27.7 s</code> frente a <code>27.8 s</code> y <code>28.1 s</code>). En 40 archivos mixtos, MuPDF y PDFium lideraron ligeramente en solo trabajo (<code>11.0 s</code> y <code>10.7 s</code> frente a <code>11.7 s</code> de RuPDF), mientras RuPDF superó a PDFium por archivo (<code>12.0 s</code> frente a <code>13.4 s</code>). En 8 hilos, RuPDF fue ~2.5&times; más rápido que MuPDF CLI (<code>3.7 s</code> frente a <code>9.0 s</code>, solo CLI) y registró <code>0</code> fallos críticos en 5,000 PDF dañados. Consulte <a href="../benchmarks/index.md">Pruebas de rendimiento y verificación</a> para ver los datos completos y las advertencias.
</details>

<details>
<summary><b>¿Es suficiente el validador PDF/A de RuPDF para una certificación archivística legalmente vinculante?</b></summary>
<br>
Por sí solo todavía no. RuPDF valida la sintaxis estructural además de las reglas PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) y PDF/UA, incluidos tipos de valores de propiedades XMP y tipos de contenedores RDF. CI sigue la precisión de forma continua frente al corpus público completo de <code>veraPDF</code>. Cuando está limpio, informa <i>"no issues detected by RuPDF's built-in checks"</i>. Para cumplimiento archivístico legalmente vinculante, ejecute <a href="https://verapdf.org/"><code>veraPDF</code></a> externo junto con RuPDF.
</details>

<details>
<summary><b>¿Cómo protege RuPDF a los servidores contra PDF hostiles y censuras incompletas?</b></summary>
<br>
Los 20 crates del espacio de trabajo prohíben código <code>unsafe</code> y aplican <code>Limits</code> junto con presupuestos cooperativos de <code>CancelToken</code>. Estos limitan los píxeles y la relación de compresión de imágenes antes de asignar memoria, los Form XObjects en tiempo de interpretación, los eventos de dibujo y los caracteres por página, junto con <code>--timeout &lt;secs&gt;</code> y <code>--strict-warnings</code> en la CLI. En 16 archivos DoS hostiles, RuPDF alcanzó un pico de <code>532 MB</code> de memoria de dibujo frente a los <code>5.1 GB</code> de PDFium. Para flujos de privacidad, <code>rupdf redact</code> limpió <code>36/39</code> escondites en modo por defecto, elimina adjuntos <code>/AF</code> y <code>/EF</code> con <code>--scrub-attachments</code> y ejecuta un escaneo obligatorio de reapertura tras guardar. Si sobrevive cualquier término censurado, no hay coincidencias o quedan adjuntos sin inspeccionar, devuelve el código de salida <code>3</code>.
</details>

<details>
<summary><b>¿Qué plataformas y enlaces de lenguajes tienen binarios precompilados?</b></summary>
<br>
Cada lanzamiento en GitHub Releases incluye archivos e instaladores precompilados de CLI, MCP y Viewer para Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) y Linux (<code>glibc 2.35+</code> para <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> además de <code>musl</code> estático). También incluyen SDK C/C++ compartidos y estáticos, ruedas Python <code>pyrupdf</code> <code>cp39-abi3</code>, un AAR Android de 4 ABI y un paquete Swift <code>RuPDF.xcframework</code> para Apple iOS/macOS. Completan la matriz un paquete NuGet multi-RID para .NET 8, un JAR de Java que extrae automáticamente los nativos JNI incluidos y un archivo tarball <code>@rupdf/wasm</code> para web/empaquetador/Node.
</details>

<details>
<summary><b>¿Bajo qué licencia se distribuye RuPDF?</b></summary>
<br>
RuPDF se distribuye bajo la <b>Licencia Pública General de Affero de GNU v3.0 o posterior (<code>AGPL-3.0-or-later</code>)</b>, en coherencia con sus fuentes URW Base 35 incluidas (que incorporan la excepción estándar de incrustación PostScript/PDF). Todas las dependencias Rust de terceros se verifican contra una lista blanca explícita de SPDX en <code>deny.toml</code> y se documentan en <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Compílalo tú mismo

Requiere Rust `1.93+` (canal `stable` en [`rust-toolchain.toml`](../../rust-toolchain.toml), Edición 2024). No se necesita ningún compilador de C o C++ para las bibliotecas Rust, la CLI, el servidor MCP ni WebAssembly. En escritorio Linux al compilar `rupdf-viewer`, instale las cabeceras de ventanas del sistema (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Instalar la CLI multipropósito, el visor de escritorio GPU o el servidor MCP aislado
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Verificación completa del espacio de trabajo: formato, clippy (-D warnings), pruebas, licencias/políticas y documentación
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Estructura del proyecto</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Configuración y alias de Cargo
├── .github/
│   └── workflows/              # Canalizaciones de CI, docs en GitHub Pages, corpus salvaje (1,017 PDF), fuzz y lanzamientos
├── apps/
│   └── webviewer/              # WebViewer interactivo de navegador sin frameworks (@rupdf/wasm + RenderPool)
├── assets/                     # Marca vectorial Folded-Forge R en SVG y hoja de identidad
├── bindings/
│   ├── cpp/                    # ABI C11 (`rupdf_c`) + envoltorio RAII C++20 solo de cabeceras (`rupdf.hpp`)
│   ├── csharp/                 # Enlace C# .NET 8 listo para NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Paquete SwiftPM (`Package.swift`), envoltorio Swift y ejemplo SwiftUI
│   ├── java/                   # Enlace JNI JVM 17+, AAR Android de 4 ABI y ejemplo Jetpack Compose
│   ├── python/                 # Rueda PyO3 `abi3-py39` en Rust puro (`pyrupdf`)
│   └── wasm/                   # SDK WebAssembly + TypeScript (`@rupdf/wasm`) y `RenderPool` con Web Worker
├── crates/                     # 20 crates en Rust puro con `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 códecs de códigos de barras 1D/2D en Rust puro + enderezado/limpieza
│   ├── cli/                    # CLI multipropósito `rupdf` de 43 subcomandos + `rupdf-raster`
│   ├── codec/                  # Filtros de flujo, más de 15 códecs de imagen, criptografía en Rust puro
│   ├── color/                  # Gestión de color ICC v2/v4, separaciones CMYK/tintas planas, sobreimpresión
│   ├── core/                   # Geometría, límites, cancelación, archivos, detección de más de 29 formatos
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` agnósticos al formato
│   ├── font/                   # OpenType/CFF/Type 1, moldeado HarfRust, CMaps de Adobe, subconjuntos
│   ├── js/                     # Motor JavaScript medido y aislado (`boa_engine`)
│   ├── mcp/                    # Servidor aislado Model Context Protocol JSON-RPC 2.0 (11 herramientas)
│   ├── ocr/                    # OCR `ocrs`/`rten` y Safetensors en Rust puro + inteligencia de diseño/gráficos/KV
│   ├── output/                 # 34 escritores no PDF (ráster, TIFF, impresión, EPS, SVG, Office, RAG)
│   ├── parity/                 # Paridad diferencial, corpus salvaje, puertas veraPDF y linealización
│   ├── pdf/                    # Motor independiente PDF 1.0-2.0, editor, censura, firma, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, libros electrónicos, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Rasterizador por software de cobertura exacta, `Pixmap`, bandas y mosaicos
│   ├── ruoffice/               # Fachada ligera de Office en Rust puro (`OfficeDocument`, plantillas, exportación PDF)
│   ├── rupdf/                  # Fachada unificada `Send + Sync` con 7 características Cargo modulares
│   ├── stext/                  # Texto estructurado, orden de lectura, tablas de 5 estrategias, búsqueda por trigramas/difusa
│   ├── viewer/                 # Visor de escritorio multiplataforma (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # Verificación del espacio de trabajo y automatización de corpus externos
├── docs/
│   ├── images/                 # Pancartas SVG adaptables claro/oscuro Folded-Forge para la portada
│   └── ...                     # Portal de 25 páginas en GitHub Pages / Material for MkDocs y README localizados
├── fuzz/                       # 13 arneses aislados de libFuzzer
├── packaging/                  # WiX MSI de Windows, Info.plist de macOS, RPM/AppImage/Flatpak de Linux, Homebrew, Winget, Scoop
├── parity/                     # Manifiesto de corpus externo fijado con SHA-256 y archivos de prueba
├── tools/                      # Utilidades de oráculo diferencial
├── .readthedocs.yaml           # Configuración opcional de espejo Read the Docs v2
├── Cargo.toml                  # Manifiesto del espacio de trabajo de 20 crates y reglas forbid(unsafe_code)
├── CONTRIBUTING.md             # Reglas de implementación independiente y lista de verificación de PR
├── LICENSE                     # Licencia Pública General de Affero de GNU v3.0 o posterior
├── SECURITY.md                 # Política de notificación de vulnerabilidades y versiones admitidas
├── THIRD_PARTY_NOTICES.md      # Atribución completa de dependencias, fuentes, CMap y listas de glifos
├── deny.toml                   # Política de compilación cero C/C++ y lista blanca de licencias SPDX
├── mkdocs.yml                  # Configuración de Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Cadena de herramientas Rust estable fijada + componentes rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Créditos y licencia

RuPDF es una implementación independiente. Quienes contribuyen estudian especificaciones abiertas y motores consolidados sin copiar código. Las reglas completas de contribución están en [`CONTRIBUTING.md`](../../CONTRIBUTING.md), la notificación de seguridad está en [`SECURITY.md`](../../SECURITY.md) y las atribuciones de crates de terceros, fuentes, CMap y listas de glifos están en [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). El portal completo de documentación de usuario y API está alojado en **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (fuentes en [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts y skrifa](https://github.com/googlefonts/fontations)** y **[fontique](https://github.com/linebender/parley)** para moldeado OpenType, decodificación de contornos y detección de fuentes del sistema en Rust puro.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** y **[comrak](https://github.com/kivikakk/comrak)** para maquetación HTML5, CSS Flexbox/Grid y CommonMark.
- **[ocrs y rten](https://github.com/robertknight/ocrs)** para OCR neuronal sin conexión en Rust puro, y **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** para visualización nativa GPU y accesibilidad de lectores de pantalla del sistema operativo.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` con excepción de fuentes) y **Adobe CMap Resources &amp; Glyph List** (BSD de 3 cláusulas).

Licenciado bajo la **Licencia Pública General de Affero de GNU v3.0 o posterior (`AGPL-3.0-or-later`)**. Consulte [`LICENSE`](../../LICENSE) para ver el texto completo.
