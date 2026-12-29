<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Langue :</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rapide. Sûr. Rust pur.

Un moteur documentaire indépendant et 100 % sûr en mémoire (`#![forbid(unsafe_code)]`), conçu de zéro en Rust pur sans aucune dépendance de moteur C/C++. Il couvre PDF, Office, livres numériques, EPS, SVG, OCR, codes-barres, caviardage permanent, signature numérique et RAG via les crates modulaires `rupdf` et `ruoffice`. Le workspace fournit une CLI de 43 sous-commandes, une visionneuse de bureau GPU, un WebViewer navigateur, un serveur MCP isolé et six bindings natifs de langages.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Release v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android et WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Statut CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Plus de 29 formats en entrée et plus de 35 en sortie"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Édition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentation"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licence AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Pourquoi ce projet</a> · <a href="#overview">Aperçu</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#download">Télécharger</a> · <a href="#the-tour">Tour d'horizon</a> · <a href="#security-and-safety">Sécurité</a> · <a href="#cli-and-sdks">CLI &amp; SDKs</a> · <a href="#faq">FAQ</a> · <a href="#build-it-yourself">Compiler</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="Télécharger v0.1.0-beta.2"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Lire la documentation"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Pourquoi ce projet

Les fichiers PDF, suites bureautiques, polices et images intégrées non fiables constituent l'une des surfaces d'analyse les plus risquées du logiciel moderne. Pourtant, la plupart des chaînes documentaires associent encore des bibliothèques C et C++ vieilles de plusieurs décennies pour le rendu à des moteurs séparés pour la conversion Office et l'OCR. Elles reposent aussi sur des masques visuels fragiles pour le caviardage et sur des verrous de contexte par thread peu adaptés aux serveurs multicœurs et à WebAssembly.

**RuPDF** repart d'une feuille blanche. Chaque analyseur, codec d'image, chaîne de gestion des couleurs ICC, moteur de mise en forme OpenType, rastériseur logiciel, moteur de mise en page Office et e-books, codec de codes-barres, moteur OCR et signataire cryptographique réside dans un unique workspace en Rust pur sous `#![forbid(unsafe_code)]`. Le moteur ne comporte aucune dépendance C/C++ et expose des instantanés immuables de documents `Send + Sync`. Un seul moteur alimente une CLI multicall de 43 sous-commandes, une visionneuse de bureau native GPU, un WebViewer navigateur, un serveur MCP isolé, des crates Rust modulaires (`rupdf` et `ruoffice`) et six bindings natifs de langages.

> **Statut bêta (`v0.1.0-beta.2`) :** Le moteur de rendu, la récupération de fichiers endommagés, le moteur de caviardage et le vérificateur de signatures de RuPDF ont été audités de manière indépendante les 28–29 décembre 2026 face à MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf et pyHanko. Les API publiques et les contrôles de conformité PDF/A évoluent encore, et les paquets sur crates.io, PyPI (`pyrupdf`), npm et NuGet ne sont pas encore publiés. Pour une certification d'archivage PDF/A à valeur légale, exécutez [`veraPDF`](https://verapdf.org/) en complément de RuPDF.

---

<a id="overview"></a>

## 🚀 Aperçu

RuPDF unifie les documents à mise en page fixe, les livres numériques adaptatifs, les suites Office modernes et historiques, les graphiques vectoriels et les images matricielles derrière un seul pipeline Rust pur thread-safe. Tout s'exécute hors ligne, sans chaîne de compilation C/C++ et sans appel réseau silencieux.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ Vitesse de niveau C/C++ en toute sûreté</h3><p><b>0.21%</b> de taux d'anomalies visuelles isolées sur 572 PDF, à égalité avec PDFium et hayro, avec <b>0 plantage</b> sur 5,000 fichiers endommagés. À égalité avec MuPDF et PDFium sur 1,200 pages de livres (<code>27.7 s</code>, travail seul) et <b>~2.5&times; plus rapide</b> que MuPDF CLI sur 8 threads.</p></td>
<td width="33%" valign="top"><h3>🔐 Sécurité et vrai caviardage</h3><p>Politique globale <code>#![forbid(unsafe_code)]</code> et zéro moteur C/C++, limites à l'interprétation via <code>Limits</code>/<code>--timeout</code>, <b>36/39</b> nettoyages par défaut (plus purge <code>/AF</code> et contrôle après sauvegarde dans <code>beta.2</code>) et <b>16/16</b> attaques d'altération de signature détectées.</p></td>
<td width="33%" valign="top"><h3>🖥️ Un seul moteur, partout</h3><p><b>Plus de 29</b> formats en entrée vers <b>plus de 35</b> en sortie (PDF, Office, EPS, e-books, OCR, 21 codes-barres), crates modulaires <code>rupdf</code> et léger <code>ruoffice</code>, CLI de 43 sous-commandes, visionneuse GPU, WebViewer, serveur MCP et 6 SDK natifs.</p></td>
</tr>
</table>

### ✨ Ce qu'inclut RuPDF

| Domaine | Points forts |
| :--- | :--- |
| 🖼️ **Rendu et affichage** | Rastériseur logiciel à couverture exacte, gestion des couleurs ICC v2/v4, surimpression CMYK et tons directs, rendu par bandes à 600+ DPI (`rupdf raster`), visionneuse de bureau native GPU avec `wgpu` + `winit` + `AccessKit` (`rupdf-viewer`) et WebViewer navigateur prêt à l'emploi (`apps/webviewer/`). |
| 🔄 **Conversion universelle** | **Plus de 29 formats en entrée** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, DOC/XLS/PPT historiques, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, bandes dessinées et plus de 15 codecs d'image) vers **plus de 35 sorties** via des profils en un seul drapeau (`--preset archive\|print\|web\|rag\|editable`). |
| ✍️ **Édition, signature et caviardage** | Instantanés immuables `Edit`/`History`, AcroForms et XFDF/FDF/`multifill`, tampons amovibles et numérotation Bates, signatures PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) et Ed25519, factures électroniques Factur-X/ZUGFeRD et caviardage véritable du flux de contenu avec `--scrub-attachments`. |
| 🔍 **Texte, tableaux et RAG** | Extraction dans l'ordre de lecture ou du flux de contenu (`--order stream`), détection de tableaux notée à 5 stratégies, découpage RAG contextualisé par titres (`rupdf chunks` plus `tsv`, `hocr`, `alto`, `exact-html`), recherche par trigrammes et floue adaptée à l'OCR, et `rupdf intel` pour MathML, graphiques et paires clé-valeur. |
| 🏷️ **OCR et 21 codes-barres** | OCR neuronal sélectif hors ligne en Rust pur (`ocrs`/`rten` et Safetensors) produisant des couches `ocr.pdf` interrogeables, plus encodage et décodage en Rust pur des 21 symbologies de codes-barres 1D/2D ISO/IEC et SMPTE avec rattrapage automatique d'inclinaison et de bruit. |
| 🧩 **Crates modulaires et SDKs** | 7 fonctionnalités Cargo additives sur `rupdf` + le crate bureautique léger `ruoffice`, CLI multicall de 43 sous-commandes, serveur MCP isolé de 11 outils (`rupdf-mcp`), plus C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, Android AAR 4 ABI, Apple iOS/macOS XCFramework et `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmarks indépendants

Un audit indépendant a mesuré les binaires publiés de `v0.1.0-beta.1` le 29 décembre 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, sortie non compressée à 150 DPI, médiane de 3 exécutions et 2 exécutions pour les livres longs). Les temps **travail seul** (hors démarrage) et **un démarrage par fichier** figurent tous deux ci-dessous. Ces fichiers étaient inédits le 28 décembre et les constats d'audit ont depuis guidé les correctifs de `v0.1.0-beta.2`, si bien que les versions suivantes seront évaluées sur un nouveau corpus réservé. Voir [Benchmarks et vérification](../benchmarks/index.md) pour les intervalles de confiance, les réserves et les contrôles CI.

| Benchmark | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Autres moteurs |
|---|---|---|---|---|
| **Précision visuelle** (572 PDF GovDocs1 + SafeDocs, 1,031 pages, taux d'anomalies isolées, plus bas = mieux) | **`0.21%`** (2/952 pages, **98.9%** d'accord avec MuPDF) | `0.41%` (4/965 pages) | `0.21%` (2/967 pages) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 pages) |
| **Livres longs** (12 &times; 100 pages = 1,200 pages, travail seul) | `27.7 s` (égalité) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Fichiers mixtes, travail seul** (40 fichiers &le;8 p., hors démarrage) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Fichiers mixtes, 1 démarrage/fichier** (40 fichiers &le;8 p., démarrage inclus) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Démarrage** (page vierge / scan de police non incorporée) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Multithread** (8 threads, 300 pages, médiane sur 3 runs, CLI seule) | **`3.7 s`** (**~2.5&times; plus rapide** que MuPDF CLI) | `9.0 s` | Monothread | 1 thread `9.6 s` vs MuPDF CLI `13.0 s` (les utilisateurs de la bibliothèque MuPDF peuvent paralléliser les pages directement) |
| **PDF endommagés** (5,000 fichiers corrompus aléatoirement) | **`0` plantage / `0` blocage** (`4,330` ouverts, `670` refusés) | `0` plantage (`2,919` ouverts) | `0` plantage (`2,892` ouverts, `1` &gt;15 s) | Poppler `1` plantage (`2` &gt;15 s), hayro `986` plantages. 37 % des 260 ouvertures propres à RuPDF étaient vierges avec avertissements |
| **Pic RAM de rendu sous DoS hostile** (16 fichiers hostiles) | **`532 MB`** | — | `5.1 GB` | RAM typique sur 40 fichiers : RuPDF `31 MB` vs MuPDF/PDFium `24 MB`, Xpdf `20 MB` |
| **Exhaustivité du caviardage** (39 cachettes, mode par défaut) | **`36 / 39`** nettoyées *(sans `--scrub-attachments`)* | — | — | PyMuPDF `19 / 39` par défaut, `25 / 39` extra. `beta.2` corrige le nettoyage `/AF` et ajoute une vérification après sauvegarde |
| **Altération de signature** (16 attaques falsifiées/modifiées) | **`16 / 16`** détectées | — | — | Égale `pyHanko 0.38.2` (`21/21` valides + altérées) |

---

<a id="download"></a><a id="install"></a>

## 📥 Téléchargement et installation

Les compilations automatisées GitHub Actions ([`release.yml`](../../.github/workflows/release.yml)) publient des artefacts vérifiés et `SHA256SUMS.txt` pour **`v0.1.0-beta.2`** sur **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)**, validés par des tests de fumée consommateur sur Debian 12, Node 22, JVM 17 et Python propres :

| Plateforme / Cible | Formats de paquets (`v0.1.0-beta.2`) | Notes |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` et `.zip`, `RuPDF-Viewer-*.msi`/`.zip` dédié, SDK C partagé `rupdf-c-sdk-*.zip` et statique `rupdf-c-static-*.zip` | `rupdf.exe` multicall + lanceur `rupdf-raster.cmd` + `rupdf-mcp.exe` avec `VERSIONINFO` et dates de publication intégrées. Modèles Winget et Scoop inclus |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, SDK C/C++ partagé et statique `.tar.gz` | Compilations natives Apple Silicon, Intel et Universal2. Modèles Homebrew formula et cask dans `packaging/homebrew/` |
| **Linux** (`x86_64`, `aarch64`, `musl` statique, `i686`, `armv7`) | CLI et `rupdf-viewer` dédié `.tar.gz`, `.deb`, `.rpm`, SDK C/C++ partagé et statique `.tar.gz` | Les builds bureau ciblent `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) aux côtés des binaires statiques `musl` sans dépendance. Modèles AppImage et Flatpak inclus |
| **SDK Apple iOS et macOS** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | Paquet SwiftPM (`Package.swift`, `RuPDF.xcframework` pour iOS, Simulator et macOS, `opt-level = "s"`), wrapper Swift et exemple SwiftUI |
| **SDK Android** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Regroupe les 4 ABI (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + `AndroidDrawDevice` zéro copie + exemple Jetpack Compose |
| **Paquets de langages** | Wheels Python `pyrupdf` `cp39-abi3` + sdist propre, `.NET 8` multi-RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (extrait automatiquement les natifs inclus) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Précompilés pour Linux/macOS/Windows. Vérifiez chaque téléchargement avec `SHA256SUMS.txt` |

### Rust (Cargo, Édition 2024, MSRV 1.93)

Les crates ne sont pas encore publiées sur crates.io durant le cycle bêta, dépendez donc pour l'instant du tag Git épinglé :

```toml
[dependencies]
# Moteur complet (fonctionnalités par défaut : pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Compilation minimale PDF uniquement (fonctionnalités additives, omettez le superflu) :
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Crate frère léger dédié à Office (sans dépendances JS, OCR ni codes-barres) :
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Consultez le [Guide d'installation](../getting-started/installation.md) complet pour les options de compilation croisée, les builds Android `cargo-ndk` et les modèles de gestionnaires de paquets dans `packaging/`.

---

<a id="the-tour"></a>

## 🧭 Tour d'horizon

### 📄 Rendu, édition et normes

- **Rendu de niveau C/C++ en Rust sûr.** Le balayage DDA à virgule fixe, la mise en cache sans verrou (`OnceLock`) des contours par police, un cache L1 de 2,048 glyphes et le streaming direct de page entière (`PdfDocument::interpret_into`) maintiennent un rendu rapide. La chaîne prend en charge RGB, Gray et CMYK 8/16 bits, l'épreuvage ICC, la surimpression, les masques doux et les glyphes couleur OpenType SVG/COLR.
- **Édition PDF immuable avec historique d'instantanés.** Créez, fusionnez, assemblez recto-verso, scindez, rognez, découpez en affiche, linéarisez (`clean -l`), sous-ensemblez les polices et aplatissez (`bake`) grâce aux instantanés immuables. Éditez les widgets AcroForm, remplissez par lots depuis CSV/JSON (`multifill`), échangez FDF/XFDF et appliquez des tampons balisés amovibles, filigranes, en-têtes/pieds de page et numérotation Bates.
- **Normes, factures électroniques et signature cryptographique.** Validez et convertissez vers PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) et PDF/X (`1a`/`3`/`4`), et intégrez des factures XML Factur-X, ZUGFeRD ou XRechnung et des portfolios `/Collection`. Appliquez ou vérifiez des signatures SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP et `/MAC` ISO/TS 32004.

### 🔄 Conversion universelle, Office et EPS

- **Plus de 29 formats en entrée vers plus de 35 en sortie.** Ouvrez formats à mise en page fixe, adaptatifs, archives, images et Office derrière une seule API `Document`. Exportez en PDF, EPS, SVG, PNG, JPEG, JP2, TIFF multipage, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX ou EPUB, ou choisissez des profils adaptés via `rupdf convert --preset <archive|print|web|rag|editable>`.
- **Lecture et écriture EPS bornées en Rust pur.** `DocumentFormat::Eps` décode les en-têtes ASCII `%!PS-Adobe-` EPSF et binaires DOS EPS à l'aide d'un sous-ensemble graphique PostScript borné (`copy` plus flux de contrôle plafonné en étapes et profondeur, nommant tout opérateur non pris en charge). `OutputFormat::Eps` produit du `%!PS-Adobe-3.0 EPSF-3.0` propre avec `%%BoundingBox` et `%%HiResBoundingBox` exacts.
- **Crate léger `ruoffice`, `Story` HTML et modèles Mustache.** Utilisez `ruoffice` lorsque vous n'avez besoin que de DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX ou d'Office historique sans dépendances JS, OCR ni codes-barres. Générez des PDF paginés à partir de HTML5/CSS/Taffy via `Story`, ou remplissez des modèles Mustache HTML et Word `.docx` via `rupdf template`.

### 🔍 Extraction de texte, OCR et codes-barres

- **Texte structuré avec ordre au choix.** Extrayez le texte sémantique, les styles et les quadrilatères serrés des caractères avec `ReadingOrder::Automatic`, `Layout`, `Tags` ou l'ordre brut du flux de contenu (`--order <auto|stream|layout|visual|tags>`). La version `0.1.0-beta.2` ajoute la préservation des glyphes espace-et-point, le suivi d'espacement des lettres, la jonction des lignes sur même ligne de base et l'ordre du texte brut par page.
- **Tableaux, segments RAG et intelligence documentaire.** Exécutez une extraction de tableaux notée à 5 stratégies (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) et un découpage RAG contextualisé par titres (`rupdf chunks` plus `tsv`, `hocr`, `alto`, `exact-html`). Ajoutez une recherche persistante par trigrammes ou floue adaptée à l'OCR (`rupdf grep`) ainsi que l'extraction de mise en page, graphiques vers tableaux, clé-valeur et MathML (`rupdf intel`).
- **OCR hors ligne en Rust pur et 21 symbologies de codes-barres.** Transformez les pages numérisées ou zones d'image en fichiers `ocr.pdf` interrogeables à l'aide de poids neuronaux locaux `.rten` (`ocrs`/`rten`) ou Safetensors sans téléchargement automatique. Encodez ou décodez les 21 symbologies de codes-barres 1D/2D ISO/IEC et SMPTE avec redressement et débruitage automatiques pour les scans inclinés ou bruités.

### 🖥️ Visionneuse de bureau, WebViewer et MCP

- **Visionneuse de bureau GPU native (`rupdf-viewer`).** Cette visionneuse multi-onglets multiplateforme avec `wgpu`, `winit` et `AccessKit` propose un cache LRU borné de tuiles, un mode sombre préservant les photos, une teinte bicolore et un Éclairage nocturne. Elle ajoute la recherche avant/arrière SyncTeX, le chargement progressif par plages HTTPS, le dialogue interactif d'options d'impression (`PrintOptions`), les annotations, les AcroForms et des raccourcis JSON personnalisables.
- **WebViewer navigateur sans framework (`apps/webviewer/`).** Visionneuse prête à l'emploi en thèmes sombre et clair propulsée par `@rupdf/wasm` et `RenderPool` en Web Worker avec glisser-déposer, vignettes, zoom, surlignage de recherche, copie de texte, export PNG et tiroirs de métadonnées et plan.
- **Serveur MCP isolé (`rupdf-mcp`) et CLI multicall (`rupdf`).** Exposez 11 outils documentaires via JSON-RPC 2.0 sur stdio à l'intérieur de sandboxes canonisés stricts `AllowedRoot`. Automatisez vos chaînes grâce au binaire multicall `rupdf` de 43 sous-commandes, incluant `rupdf raster` et l'exécution JS isolée `rupdf run`.

<a id="security-and-safety"></a>

### 🔒 Sécurité et sûreté

Les documents non fiables sont traités comme des entrées hostiles à chaque couche du workspace.

- **Sûreté à la compilation et politique zéro moteur C/C++.** Les 20 crates du workspace imposent `#![forbid(unsafe_code)]` et `#![forbid(unsafe_op_in_unsafe_fn)]`, tandis que `cargo deny` interdit `cc`, `cmake` et `bindgen` pour le moteur central, la CLI, MCP et WebAssembly.
- **Plafonds stricts de ressources, délais et avertissements stricts.** `Limits` et `CancelToken` bornent les flux décodés, les dimensions et taux de décompression d'images avant allocation, les expansions de Form XObject à l'interprétation, les événements de dessin, le nombre de caractères, la profondeur de récursion et l'exécution JS. La CLI ajoute `--timeout <secs>` global par chien de garde et `--strict-warnings` afin qu'aucune page vierge ou endommagée, aucun fichier `.xlsx` vide, aucun certificat expiré ni aucun décodeur non pris en charge (tel qu'AVIF) ne passe silencieusement.
- **Vrai caviardage et chiffrement sûr par défaut.** `rupdf redact` réécrit les flux de contenu, nettoie les pixels matriciels et normalise les guillemets droits ou typographiques et les tirets. Il signale `uninspected_attachments` (y compris les fichiers `/AF` du document et des pages) et supprime les liens de pièces jointes ainsi que les flux `/EF` sous-jacents avec `--scrub-attachments`. Un contrôle obligatoire par réouverture après sauvegarde supprime la sortie et renvoie le code `3` si un terme caviardé subsiste. Passer `-U` ou `-O` à `rupdf clean` sans `-E` choisit par défaut `aes-256` en toute sécurité (`aes-256-gcm` est documenté comme extension expérimentale ISO/TS 32003 à compatibilité limitée dans les visionneuses tierces).
- **Fuzzing continu, tests d'endurance et signalement de vulnérabilités.** Treize cibles libFuzzer dans `fuzz/fuzz_targets/`, un contrôle fuzz-smoke CI de 2,500 itérations, un test d'endurance sur 1,000 documents et `0` plantage sur 5,000 PDF corrompus aléatoirement protègent la sûreté des analyseurs. Consultez le [Modèle de sécurité et de sûreté](../reference/security-and-safety.md) complet ou signalez toute vulnérabilité en privé via [`SECURITY.md`](../../SECURITY.md).

<details>
<summary><b>Les 20 crates du workspace, en détail</b></summary>

<br>

Vingt crates en Rust pur `#![forbid(unsafe_code)]` (Édition 2024, MSRV 1.93) forment un seul workspace propre et auditable :

| Crate | Responsabilité |
|---|---|
| `crates/rupdf` | Façade multiformat unifiée `Send + Sync` (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, écrivains, comparaison, validation, recomposition) avec 7 fonctionnalités Cargo additives |
| `crates/ruoffice` | Façade Office légère en Rust pur (`OfficeDocument`, `OfficePage`, modèles, `pdf-export` optionnel) sans dépendances JS, OCR ni codes-barres |
| `crates/core` | Géométrie (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), archives (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Filtres de flux (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, prédicteurs), plus de 15 décodeurs d'images, cryptographie Rust pur AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | Gestion de profils ICC v2/v4, espaces colorimétriques Device/Calibrated/Lab/Indexed/Separation/DeviceN, épreuvage, surimpression |
| `crates/font` | Analyse OpenType/TrueType/CFF/Type 1, mise en forme HarfRust, CMaps CJK Adobe, sous-ensemblage de polices, glyphes couleur (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Moteur JavaScript mesuré et isolé (`boa_engine`) avec budgets d'étapes, de mémoire et de récursion |
| `crates/display` | Protocole `Device` indépendant du format, enregistrement/relecture `DisplayList`, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Analyseur indépendant PDF 1.0–2.0, réparation XRef, `Edit`/`History` immuable, interpréteur, AcroForms, caviardage, signature PAdES, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | Pagination `Story` et `Book` HTML5/CSS/Taffy, e-books (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), suites Office, formats fixes (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), modèles, XFA |
| `crates/render` | Rastériseur logiciel à couverture de surface exacte, `Pixmap`, rendu par bandes, cache dense de glyphes/contours, découpage en tuiles |
| `crates/stext` | Extraction de texte structuré (`TextPage`), reconstruction de l'ordre de lecture, tableaux notés à 5 stratégies, recherche exacte/regex/floue, `SearchIndex` par trigrammes, MathML |
| `crates/output` | 34 écrivains non PDF (matriciel, TIFF multipage, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Encodeur et décodeur en Rust pur des 21 symbologies 1D/2D avec redressement de Radon et filtrage médian |
| `crates/ocr` | OCR sélectif en Rust pur (`ocrs`/`rten` + Safetensors), redressement/binarisation, sorties `ocr.*` et intelligence mise en page/graphiques/clé-valeur |
| `crates/cli` | CLI multicall `rupdf` de 43 sous-commandes (dont `rupdf raster` et hôte JS `rupdf run`) plus binaire autonome `rupdf-raster` |
| `crates/viewer` | Visionneuse de bureau GPU multiplateforme (`wgpu` + `winit` + `AccessKit`) avec onglets, mode sombre, SyncTeX, streaming HTTPS et dialogue d'impression |
| `crates/mcp` | Serveur stdio JSON-RPC 2.0 Model Context Protocol (MCP) exposant 11 outils isolés par `AllowedRoot` |
| `crates/parity` | Banc de parité différentielle, exécuteur du corpus sauvage de 1,017 PDF, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, endurance et benchmarks CI |
| `crates/xtask` | Vérification du workspace, téléchargement de corpus externes et tâches d'automatisation |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI et SDKs

### CLI (`rupdf` et `rupdf raster`)

```bash
# Inspecter les métadonnées et rendre les pages 1-3 à 150 DPI
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Convertir avec des profils en un drapeau (archive | print | web | rag | editable) ou vers/depuis EPS
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# Extraction de texte sûre pour serveur dans l'ordre du flux avec délai coopératif et avertissements stricts
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Caviardage permanent de PII + purge des pièces jointes (retourne 3 si 0 occurrence ou pièce jointe non inspectée)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Rastérisation d'impression par bandes à 600 DPI via le multicall `rupdf raster`
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` et `ruoffice`)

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

Le paquet Python officiel de RuPDF est **`pyrupdf`** (et non `rupdf`, qui appartient à un autre projet sur PyPI). Installez un wheel publié depuis GitHub Releases (ou `pip install pyrupdf` une fois la publication PyPI activée) :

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
<summary><b>Référence rapide des 6 bindings de langages et du WebViewer</b></summary>

<br>

| Écosystème | Chemin et paquet | Compilation / Installation rapide | Guide |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, `abi3-py39` libérant le GIL) | `pip install pyrupdf-*.whl` ou `cd bindings/python && maturin develop --release` | [Référence Python](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, `RenderPool` Web Worker) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [Référence WASM et TS](../reference/wasm-typescript.md) |
| **WebViewer navigateur** | `apps/webviewer/` (visionneuse prête à l'emploi sans framework) | `cd apps/webviewer && npm install && npm start` | [Référence WASM et TS](../reference/wasm-typescript.md) |
| **Apple iOS et macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + exemple SwiftUI) | Ajoutez `rupdf-*-apple-xcframework` décompressé en tant que dépendance Swift Package | [Java, Android et iOS](../reference/java-android.md) |
| **Android et JVM 17+** | `bindings/java` (`org.rupdf`, AAR `org.rupdf.android` 4 ABI) | Déposez `rupdf-*-android.aar` dans `app/libs/` ou `cd bindings/java && ./gradlew test` | [Java, Android et iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [Référence C, C++ et C#](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, `rupdf.hpp` en-têtes seuls) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Référence C, C++ et C#](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ FAQ

<details>
<summary><b>RuPDF lie-t-il des bibliothèques C ou C++ ?</b></summary>
<br>
Aucune bibliothèque C ou C++ n'est compilée ni liée dans le moteur principal, la CLI, le serveur MCP ou les compilations WebAssembly. À chaque push, la CI exécute <code>cargo deny</code> avec une politique <code>deny.toml</code> interdisant <code>cmake</code>, <code>bindgen</code> et <code>cc</code> sur les cibles bureau et <code>wasm32-unknown-unknown</code>, avec une unique exception ciblée pour le fenêtrage Wayland sous Linux dans <code>rupdf-viewer</code>.
</details>

<details>
<summary><b>Puis-je alléger les dépendances avec les fonctionnalités Cargo ou <code>ruoffice</code> ?</b></summary>
<br>
Oui. Le crate principal <code>rupdf</code> expose sept indicateurs de fonctionnalités additifs (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>), tous activés par défaut et vérifiés sous <code>--no-default-features</code> en CI. Dépendez directement du crate léger <code>ruoffice</code> (avec <code>pdf-export</code> optionnel) si vous n'avez besoin que de documents Office et de modèles sans JS, OCR ni codes-barres. Il couvre DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX et DOC/XLS/PPT historiques.
</details>

<details>
<summary><b>Comment RuPDF se compare-t-il à MuPDF, PDFium et Poppler ?</b></summary>
<br>
Sur 572 PDF Web issus de GovDocs1 et SafeDocs (1,031 pages), RuPDF a atteint un taux d'anomalies visuelles isolées de <code>0.21%</code> et <code>98.9%</code> d'accord avec MuPDF. Il fait jeu égal avec PDFium et hayro tout en devançant MuPDF 1.28.7 (<code>0.41%</code>) et Poppler (<code>1.54%</code>). Sur 12 &times; livres de 100 pages (travail seul), RuPDF est à égalité avec MuPDF et PDFium (<code>27.7 s</code> contre <code>27.8 s</code> et <code>28.1 s</code>). Sur 40 fichiers mixtes, MuPDF et PDFium devancent légèrement en travail seul (<code>11.0 s</code> et <code>10.7 s</code> contre <code>11.7 s</code> pour RuPDF), tandis que RuPDF devance PDFium par fichier (<code>12.0 s</code> contre <code>13.4 s</code>). Sur 8 threads, RuPDF tourne ~2.5&times; plus vite que MuPDF CLI (<code>3.7 s</code> contre <code>9.0 s</code>, CLI seule) et totalise <code>0</code> plantage sur 5,000 PDF endommagés. Consultez <a href="../benchmarks/index.md">Benchmarks et vérification</a> pour les données complètes et réserves.
</details>

<details>
<summary><b>Le validateur PDF/A de RuPDF suffit-il pour une certification d'archivage à valeur légale ?</b></summary>
<br>
Pas à lui seul aujourd'hui. RuPDF valide la syntaxe structurelle ainsi que les règles PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) et PDF/UA, incluant les types de valeurs des propriétés XMP et les types de conteneurs RDF. La CI suit continuellement la précision sur l'ensemble du corpus public <code>veraPDF</code>. Lorsqu'il est conforme, il indique <i>"no issues detected by RuPDF's built-in checks"</i>. Pour une conformité d'archivage juridiquement opposable, exécutez <a href="https://verapdf.org/"><code>veraPDF</code></a> en complément de RuPDF.
</details>

<details>
<summary><b>Comment RuPDF protège-t-il les serveurs contre les PDF hostiles et les caviardages incomplets ?</b></summary>
<br>
Les 20 crates du workspace interdisent le code <code>unsafe</code> et appliquent des <code>Limits</code> ainsi que des budgets coopératifs <code>CancelToken</code>. Ils plafonnent les pixels et les taux de compression d'images avant allocation, les Form XObjects à l'interprétation, les événements de dessin et les caractères par page, en complément de <code>--timeout &lt;secs&gt;</code> et <code>--strict-warnings</code> en CLI. Sur 16 fichiers DoS hostiles, RuPDF a atteint un pic de <code>532 MB</code> de mémoire de rendu contre <code>5.1 GB</code> pour PDFium. Pour les flux de confidentialité, <code>rupdf redact</code> a nettoyé <code>36/39</code> cachettes en mode par défaut, supprime les pièces jointes <code>/AF</code> et <code>/EF</code> avec <code>--scrub-attachments</code> et exécute une vérification obligatoire par réouverture après sauvegarde. Si un terme caviardé survit, si aucune occurrence n'est trouvée ou s'il reste des pièces jointes non inspectées, il retourne le code de sortie <code>3</code>.
</details>

<details>
<summary><b>Quelles plateformes et quels bindings disposent de binaires précompilés ?</b></summary>
<br>
Chaque publication GitHub Releases fournit des archives et installateurs précompilés CLI, MCP et Viewer pour Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) et Linux (<code>glibc 2.35+</code> pour <code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> plus <code>musl</code> statique). Les publications incluent aussi des SDK C/C++ partagés et statiques, des wheels Python <code>pyrupdf</code> <code>cp39-abi3</code>, un AAR Android 4 ABI et un Swift Package <code>RuPDF.xcframework</code> Apple iOS/macOS. Un paquet NuGet .NET 8 multi-RID, un JAR Java qui extrait automatiquement les bibliothèques natives JNI incluses et une archive <code>@rupdf/wasm</code> web/bundler/Node complètent la matrice.
</details>

<details>
<summary><b>Sous quelle licence RuPDF est-il distribué ?</b></summary>
<br>
RuPDF est distribué sous licence <b>GNU Affero General Public License v3.0 ou ultérieure (<code>AGPL-3.0-or-later</code>)</b>, en cohérence avec les polices URW Base 35 intégrées (qui bénéficient de l'exception standard d'incorporation PostScript/PDF). Toutes les dépendances Rust tierces sont vérifiées selon une liste blanche SPDX explicite dans <code>deny.toml</code> et documentées dans <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a>.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Compiler soi-même

Nécessite Rust `1.93+` (canal `stable` dans [`rust-toolchain.toml`](../../rust-toolchain.toml), Édition 2024). Aucun compilateur C ou C++ n'est requis pour les bibliothèques Rust, la CLI, le serveur MCP ou les cibles WebAssembly. Sur bureau Linux pour compiler `rupdf-viewer`, installez les en-têtes de fenêtrage système (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Installer la CLI multicall, la visionneuse de bureau GPU ou le serveur MCP isolé
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Vérification complète du workspace : formatage, clippy (-D warnings), tests, licences/règles et documentation
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Architecture du projet</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Configuration et alias Cargo
├── .github/
│   └── workflows/              # Pipelines CI, docs GitHub Pages, corpus sauvage (1,017 PDF), fuzz et releases
├── apps/
│   └── webviewer/              # WebViewer navigateur interactif sans framework (@rupdf/wasm + RenderPool)
├── assets/                     # Marque vectorielle Folded-Forge R en SVG et planche d'identité
├── bindings/
│   ├── cpp/                    # ABI C11 (`rupdf_c`) + wrapper RAII C++20 en-têtes seuls (`rupdf.hpp`)
│   ├── csharp/                 # Binding C# .NET 8 prêt pour NativeAOT (`RuPDF.csproj`)
│   ├── ios/                    # Paquet SwiftPM (`Package.swift`), wrapper Swift et exemple SwiftUI
│   ├── java/                   # Binding JNI JVM 17+, AAR Android 4 ABI et exemple Jetpack Compose
│   ├── python/                 # Wheel PyO3 `abi3-py39` en Rust pur (`pyrupdf`)
│   └── wasm/                   # SDK WebAssembly + TypeScript (`@rupdf/wasm`) et `RenderPool` Web Worker
├── crates/                     # 20 crates de workspace en Rust pur `#![forbid(unsafe_code)]`
│   ├── barcode/                # 21 codecs codes-barres 1D/2D en Rust pur + redressement/débruitage
│   ├── cli/                    # CLI multicall `rupdf` de 43 sous-commandes + `rupdf-raster`
│   ├── codec/                  # Filtres de flux, plus de 15 codecs d'image, cryptographie en Rust pur
│   ├── color/                  # Gestion des couleurs ICC v2/v4, séparations CMYK/tons directs, surimpression
│   ├── core/                   # Géométrie, limites, annulation, archives, détection de 29+ formats
│   ├── display/                # `Device`, `DisplayList`, `PagedDocument` indépendants du format
│   ├── font/                   # OpenType/CFF/Type 1, mise en forme HarfRust, CMaps Adobe, sous-ensemblage
│   ├── js/                     # Moteur JavaScript mesuré et isolé (`boa_engine`)
│   ├── mcp/                    # Serveur isolé Model Context Protocol JSON-RPC 2.0 (11 outils)
│   ├── ocr/                    # OCR `ocrs`/`rten` et Safetensors en Rust pur + intelligence mise en page/graphiques/KV
│   ├── output/                 # 34 écrivains non PDF (matriciel, TIFF, impression, EPS, SVG, Office, RAG)
│   ├── parity/                 # Parité différentielle, corpus sauvage, contrôles veraPDF et linéarisation
│   ├── pdf/                    # Moteur indépendant PDF 1.0-2.0, éditeur, caviardage, signature, PDF/A/UA/X
│   ├── reflow/                 # `Story` HTML5/CSS/Taffy, e-books, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Rastériseur logiciel à couverture exacte, `Pixmap`, bandes et tuiles
│   ├── ruoffice/               # Façade Office légère en Rust pur (`OfficeDocument`, modèles, export PDF)
│   ├── rupdf/                  # Façade unifiée `Send + Sync` avec 7 fonctionnalités Cargo modulaires
│   ├── stext/                  # Texte structuré, ordre de lecture, tableaux à 5 stratégies, recherche trigramme/floue
│   ├── viewer/                 # Visionneuse de bureau multiplateforme (`wgpu` + `winit` + `AccessKit`)
│   └── xtask/                  # Vérification du workspace et automatisation des corpus externes
├── docs/
│   ├── images/                 # Bannières SVG adaptatives clair/sombre Folded-Forge pour la page d'accueil
│   └── ...                     # Portail de 25 pages GitHub Pages / Material for MkDocs et README traduits
├── fuzz/                       # 13 harnais libFuzzer isolés
├── packaging/                  # WiX MSI Windows, Info.plist macOS, RPM/AppImage/Flatpak Linux, Homebrew, Winget, Scoop
├── parity/                     # Manifeste du corpus de parité externe épinglé en SHA-256 et fixtures
├── tools/                      # Outils d'oracle différentiel
├── .readthedocs.yaml           # Configuration miroir optionnelle Read the Docs v2
├── Cargo.toml                  # Manifeste du workspace de 20 crates et règles forbid(unsafe_code)
├── CONTRIBUTING.md             # Règles d'implémentation indépendante et liste de contrôle des PR
├── LICENSE                     # GNU Affero General Public License v3.0 ou ultérieure
├── SECURITY.md                 # Politique de signalement de vulnérabilités et versions prises en charge
├── THIRD_PARTY_NOTICES.md      # Attribution complète des dépendances, polices, CMap et listes de glyphes
├── deny.toml                   # Politique de compilation zéro C/C++ et liste blanche SPDX
├── mkdocs.yml                  # Configuration Material for MkDocs (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Chaîne Rust stable épinglée + composants rustfmt/clippy
```

</details>

---

<a id="credits"></a>

## 📜 Crédits et licence

RuPDF est une implémentation indépendante. Les contributeurs étudient les spécifications ouvertes et les moteurs établis sans copier de code. Les règles complètes de contribution figurent dans [`CONTRIBUTING.md`](../../CONTRIBUTING.md), le signalement de sécurité figure dans [`SECURITY.md`](../../SECURITY.md) et les attributions des crates tierces, polices, CMap et listes de glyphes figurent dans [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md). Le portail complet de documentation utilisateur et API est hébergé sur **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (sources dans [`docs/index.md`](../index.md)).

- **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts &amp; skrifa](https://github.com/googlefonts/fontations)** et **[fontique](https://github.com/linebender/parley)** pour la mise en forme OpenType, le décodage de contours et la découverte des polices système en Rust pur.
- **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** et **[comrak](https://github.com/kivikakk/comrak)** pour la mise en page HTML5, CSS Flexbox/Grid et CommonMark.
- **[ocrs &amp; rten](https://github.com/robertknight/ocrs)** pour l'OCR neuronal hors ligne en Rust pur, et **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)** pour l'affichage GPU natif et l'accessibilité des lecteurs d'écran du système.
- **URW Base 35 Fonts** (`AGPL-3.0-or-later` avec Font Exception) et **Adobe CMap Resources &amp; Glyph List** (BSD à 3 clauses).

Sous licence **GNU Affero General Public License v3.0 ou ultérieure (`AGPL-3.0-or-later`)**. Voir [`LICENSE`](../../LICENSE) pour le texte intégral.
