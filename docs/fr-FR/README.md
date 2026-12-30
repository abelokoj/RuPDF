<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Langue :</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Rapide. Sûr. Rust pur.

**RuPDF lit, affiche, édite, signe et caviarde les fichiers PDF.** Il convertit aussi les suites bureautiques, les livres numériques, les graphiques vectoriels et les images vers plus de 35 formats. Tout tourne hors ligne dans un moteur en Rust pur sans dépendance C ni C++, avec CLI, visionneuse de bureau, WebViewer, serveur MCP et six bindings.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Version v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android et WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="Statut CI"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code forbid"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="Plus de 29 formats en entrée et plus de 35 en sortie"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Édition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Documentation"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Licence AGPL-3.0-or-later"></a>

<a href="#download">Télécharger</a> · <a href="#quickstart">Démarrage</a> · <a href="#features">Fonctions</a> · <a href="#independent-benchmarks">Benchmarks</a> · <a href="#cli-and-sdks">SDKs</a> · <a href="#security-and-safety">Sécurité</a> · <a href="#build-it-yourself">Compiler</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="Télécharger v0.1.0-beta.3"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Lire la documentation"></a>

</div>

---

> **Statut bêta (`v0.1.0-beta.3`) :** Prêt pour l'évaluation, le rendu, la conversion, l'extraction de texte et les chaînes vérifiables. Pour une certification d'archivage PDF/A à valeur légale, exécutez [`veraPDF`](https://verapdf.org/) en complément de RuPDF. Consultez [Limites connues](../reference/known-limits.md), [Dépannage](../guides/troubleshooting.md) et [`CHANGELOG.md`](../../CHANGELOG.md). La documentation est en ligne sur **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** (miroir sur [rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/)).

<a id="download"></a><a id="install"></a>

## 📥 Quel fichier télécharger ?

Téléchargez les binaires vérifiés **`v0.1.0-beta.3`** et `SHA256SUMS.txt` sur **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** (les registres crates.io, PyPI, npm, NuGet et Maven Central ne sont pas encore actifs en bêta) :

| Votre besoin | Fichier à télécharger (`v0.1.0-beta.3`) | Étape suivante |
|---|---|---|
| **Visionneuse Windows** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | Lancez l'installateur (aussi disponible pour `x86` et `arm64`) |
| **Ligne de commande Windows** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | Lancez l'installateur, ouvrez un terminal et exécutez `rupdf --version` |
| **Visionneuse macOS** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | Ouvrez le `.dmg` et glissez `RuPDF Viewer` dans Applications |
| **Ligne de commande macOS** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | Extrayez l'archive et placez `rupdf` dans votre `PATH` |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | Exécutez `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | Exécutez `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` |
| **Linux ancien / Alpine / conteneurs** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | Extrayez et lancez directement (aucune bibliothèque dynamique) |
| **Python 3.9+ (`pyrupdf`)** | `pyrupdf-0.1.0b3-cp39-abi3-*.whl` pour votre OS | Exécutez `pip install --find-links . pyrupdf --pre` (**n'installez pas** `rupdf`) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | Exécutez `dotnet add package RuPDF --prerelease --source ./local-nupkgs` |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | Ajoutez au classpath (extrait et met en cache les bibliothèques JNI) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | Placez dans `app/libs/` (embarque les 4 ABI) |
| **Apple iOS et macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | Décompressez et ajoutez comme dépendance locale Swift Package |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | Extrayez puis lancez `npm install` sur l'archive incluse |

Consultez le [Guide d'installation](../getting-started/installation.md) complet pour les SDK C/C++, les fonctionnalités Cargo et les modèles de gestionnaires de paquets.

<a id="quickstart"></a>

## ⚡ Démarrage rapide en 3 commandes

```bash
# Rendre les pages en PNG à 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extraire le texte brut ou Markdown dans l'ordre de lecture
rupdf draw -F txt -o report.txt report.pdf

# Effacer durablement les PII et pièces jointes (vérifie la sortie avant le code 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ Ce qu'inclut RuPDF

| Domaine | Points clés |
|---|---|
| 🖼️ **Rendu et affichage** | Rastériseur logiciel en Rust pur, gestion des couleurs ICC v2/v4, surimpression CMYK, flux par bandes à 600+ DPI (`rupdf raster`), visionneuse GPU (`rupdf-viewer`) et WebViewer sans framework (`apps/webviewer/`). |
| 🔄 **29+ entrées vers 35+ sorties** | Ouvre PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, anciens DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, bandes dessinées et 15+ codecs image. Exporte vers PDF, EPS, SVG, images, flux d'impression, Markdown, Office ou EPUB via `--preset <archive\|print\|web\|rag\|editable>`. |
| ✍️ **Édition, formulaires et signature** | Édition immuable par instantanés, AcroForms, `multifill` CSV/JSON, XFDF/FDF, tampons amovibles et numérotation Bates, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, factures Factur-X/ZUGFeRD et signatures SHA-256 PAdES / Ed25519. |
| 🔍 **Texte, tableaux, OCR et RAG** | Extraction dans l'ordre de lecture par page (`--order <auto\|stream\|layout\|visual\|tags>`), détection de tableaux à 5 stratégies, segments RAG avec titres (`rupdf chunks`), recherche par trigrammes et floue, OCR hors ligne (`ocrs`/`rten`) et 21 symbologies de codes-barres. |
| 🔐 **Caviardage réel et durcissement** | Nettoyage des flux de contenu, pixels, cibles de liens, formulaires en flux, calques OCG, libellés de page et métadonnées JPEG avec contrôle obligatoire après sauvegarde. `#![forbid(unsafe_code)]` dans tout le workspace, `--timeout` et `--strict-warnings`. |
| 🧩 **Crates modulaires, MCP et SDKs** | Crate unifiée `rupdf` (7 options Cargo additives), crate légère `ruoffice`, CLI de 43 sous-commandes, serveur MCP isolé de 11 outils (`rupdf-mcp`) et bindings C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift et `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Benchmarks indépendants (`v0.1.0-beta.2`, 30 décembre 2026)

Un audit indépendant a mesuré les binaires publiés de **`v0.1.0-beta.2`** le 30 décembre 2026 (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI non compressé, un thread sauf mention). Voir [Benchmarks et vérification](../benchmarks/index.md) pour les intervalles de confiance, tableaux de précision et contrôles CI, et [Limites connues](../reference/known-limits.md) pour toutes les réserves.

| Benchmark | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | Notes et évolutions `v0.1.0-beta.3` |
|---|---|---|---|---|
| **12 livres longs** (1,200 pages, travail seul) | **`19.8 s`** | `23.4 s` | `23.2 s` | Total le plus rapide (`beta.1` `22.4 s`, hayro `34.4 s`). Quasi-égalité par livre avec MuPDF (ratio `0.98`) |
| **40 fichiers mixtes, travail seul** (&le;8 p., processus continu) | `9.65 s` | `10.17 s` | **`9.08 s`** | `12%` plus rapide que `beta.1` (`10.94 s`). Égalité statistique entre les trois premiers |
| **40 fichiers mixtes, 1 démarrage/fichier** (scripts CLI) | **`9.90 s`** | `10.36 s` | `11.49 s` | Ratio par fichier de `0.77` vs PDFium et `1.05` vs MuPDF |
| **Multithread** (300 pages, 8 threads, CLI seule) | **`2.69 s`** | `8.51 s` | Monothread | 1 thread `7.29 s` vs `10.2 s` MuPDF. La bibliothèque C de MuPDF permet de paralléliser les pages directement |
| **Démarrage** (page vierge / police PDF standard) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3` supprime les lenteurs à froid lors du balayage disque d'autres polices système absentes (`T-06`) |
| **Rappel texte web** (254 fichiers, mots / avec ordre) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | Meilleur rappel de mots sur 10 outils (ce corpus a guidé `beta.2`). `beta.3` améliore l'ordre (`T-11`) |
| **PDF endommagés** (5,200 fichiers corrompus neufs) | **`0` plantage / `0` blocage** (`4,521` ouverts) | `0` plantage (`2` &gt;15 s) | `0` plantage (`4` &gt;15 s) | Poppler `3` plantages, hayro `1,001` plantages. `36%` des ouvertures propres à RuPDF étaient vierges avec avertissements |
| **Précision visuelle** (711 fichiers neufs / 572 connus) | `1.59%` / `0.42%` *(régression CMYK)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | Les 15 écarts neufs de `beta.2` venaient des teintes CMYK claires (`beta.1` en avait `0`). Corrigé dans `beta.3` (`T-02`) |
| **PDF/A et PDF/UA** (corpus complet `veraPDF`) | `965/1,333` PDF/A (`72%`), `79/240` PDF/UA | — | — | `8%` fausses alertes PDF/A. `beta.3` ajoute l'autocontrôle du convertisseur, les polices `/AP` et les règles clés (`T-04`, `T-05`) |
| **Signatures et caviardage** | **`21/21`** signatures, `34/39` anciens secrets | — | — | Égale `pyHanko 0.38.2`. `beta.3` ferme 3 fuites silencieuses nouvelles (`T-03`) et monte le plafond plat à 1M (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Exemples rapides de code

### Rust (`rupdf` et `ruoffice`, Édition 2024, MSRV 1.93)

Les crates ne sont pas encore publiées sur crates.io durant la bêta, utilisez donc le tag Git épinglé :

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# Compilation minimale PDF uniquement :
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# Crate légère Office uniquement (sans JS, OCR ni codes-barres) :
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

Le nom officiel du paquet est **`pyrupdf`** (et non `rupdf`, qui appartient à un autre projet sur PyPI). Installez un wheel téléchargé avec `pip install --find-links . pyrupdf --pre` :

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

### Tous les bindings et guides de migration

| Écosystème | Démarrage rapide | Documentation |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Référence Python](../reference/python.md) · [Depuis PyMuPDF](../migration/from-pymupdf.md) |
| **WASM / TS et WebViewer** | `cd apps/webviewer && npm install && npm start` | [Référence WASM et TS](../reference/wasm-typescript.md) |
| **C11 et C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [Référence C, C++ et C#](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [Référence C, C++ et C#](../reference/c-cpp-csharp.md) |
| **Java, Android et iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java, Android et iOS](../reference/java-android.md) |
| **Migrer depuis d'autres outils** | Tableaux comparatifs CLI et API | [Depuis MuPDF](../migration/from-mupdf.md) · [Depuis PDFium, Poppler et qpdf](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Sécurité et sûreté

- **Moteur 100 % Rust sûr.** Les 20 crates du workspace imposent `#![forbid(unsafe_code)]`, et `cargo deny` interdit `cc`, `cmake` et `bindgen` pour le moteur central, la CLI, MCP et WebAssembly.
- **Ressources bornées et alertes strictes.** Des `Limits` fermes, des plafonds de Form XObject plats (`1,000,000`) et imbriqués (`4,096`), `--timeout <secs>`, `--max-form-expansions` et `--strict-warnings` protègent les serveurs contre les fichiers hostiles.
- **Caviardage vérifié et signalement privé.** `rupdf redact` nettoie flux, pixels, cibles de liens, formulaires en flux, noms OCG, libellés de page, commentaires JPEG et `--scrub-attachments` optionnel. Il rouvre ensuite et vérifie le fichier avant le code `0`. Signalez toute faille en privé via [`SECURITY.md`](../../SECURITY.md) et lisez le [Modèle de sécurité](../reference/security-and-safety.md).

---

<a id="build-it-yourself"></a>

## ⚙️ Compiler depuis les sources

Nécessite Rust `1.93+` (canal `stable` dans [`rust-toolchain.toml`](../../rust-toolchain.toml), Édition 2024) sans compilateur C ni C++ pour les bibliothèques centrales, la CLI, MCP ou WebAssembly. Sur Linux bureau pour compiler `rupdf-viewer`, installez les en-têtes de fenêtrage système (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # CLI multicall rupdf + rupdf-raster
cargo install --path crates/viewer  # Visionneuse de bureau GPU
cargo install --path crates/mcp     # Serveur MCP isolé
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Documentation, crédits et licence

- **Documentation :** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (miroir Read the Docs sur **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)**, source dans [`docs/index.md`](../index.md)).
- **Gouvernance du projet :** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) et [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Principales dépendances open source :** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts et skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs et rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit) et [AccessKit](https://github.com/AccessKit/accesskit). Inclut les polices URW Base 35 (`AGPL-3.0-or-later` avec exception de police) et Adobe CMap Resources & Glyph List (BSD 3 clauses).

Sous licence **GNU Affero General Public License v3.0 ou ultérieure (`AGPL-3.0-or-later`)**. Voir [`LICENSE`](../../LICENSE) pour le texte intégral.
