<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Dil:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Hızlı. Güvenli. Saf Rust.

**RuPDF, PDF dosyalarını okur, çizer, düzenler, imzalar ve kalıcı olarak redakte eder.** Ayrıca Office belgelerini, e-kitapları, vektör grafikleri ve görüntüleri 35'ten fazla çıktı biçimine dönüştürür. Her şey tek bir Saf Rust motorunda sıfır C veya C++ bağımlılığıyla çevrimdışı çalışır ve CLI, masaüstü görüntüleyici, tarayıcı WebViewer, MCP sunucusu ile altı dil bağlaması sunar.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.6-168349?style=flat-square&logo=github&logoColor=white" alt="Sürüm v0.1.0-beta.6"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android ve WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Durumu"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code yasak"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Girdi ve 35+ Çıktı Biçimi"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Belgeler"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Lisans AGPL-3.0-or-later"></a>

<a href="#download">İndir</a> · <a href="#quickstart">Hızlı Başlangıç</a> · <a href="#features">Özellikler</a> · <a href="#independent-benchmarks">Kıyaslamalar</a> · <a href="#cli-and-sdks">SDK'lar</a> · <a href="#security-and-safety">Güvenlik</a> · <a href="#build-it-yourself">Derle</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.6-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.6 İndir"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Belgeleri Oku"></a>

</div>

---

> **Beta Durumu (`v0.1.0-beta.6`):** Değerlendirme, PDF görüntü oluşturma, metin çıkarma, doğrulanmış redaksiyon ve belge dönüştürme için hazırdır. PDF/A ve PDF/UA yazma etkin beta aşamasındadır, bu nedenle kritik arşiv veya erişilebilir dosyaları harici [`veraPDF`](https://verapdf.org/) (ve PDF/UA için ekran okuyucu veya PAC) ile doğrulayın. [Bilinen Sınırlar](../reference/known-limits.md), [Sorun Giderme](../guides/troubleshooting.md) ve [`CHANGELOG.md`](../../CHANGELOG.md) sayfalarını okuyun. Belgeler **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** adresindedir ([rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/) aynasıyla birlikte). Bağlantılı ayrıntılı belgeler İngilizcedir.

<p align="center">
  <a href="../guides/viewer.md"><img src="../assets/viewer-preview.svg" alt="Gömülü vektör dağılım grafiği içeren bilimsel bir PDF dosyasını gösteren RuPDF Yerel GPU Masaüstü Görüntüleyici önizlemesi" width="900"></a>
</p>
<p align="center"><em><strong>RuPDF Yerel GPU Masaüstü Görüntüleyici (<code>rupdf-viewer</code>).</strong> Çok sekmeli çizim, anlık arama, ICC renk yönetimi, açıklamalar, AcroForms ve redaksiyon (<a href="../guides/viewer.md">Görüntüleyici Kılavuzu</a>).</em></p>

<a id="download"></a><a id="install"></a>

## 📥 Hangi dosyayı indirmeliyim?

Doğrulanmış **`v0.1.0-beta.6`** ikililerini ve `SHA256SUMS.txt` dosyasını **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.6)** üzerinden edinin (beta süresince crates.io, PyPI, npm, NuGet ve Maven Central kayıtları henüz aktif değildir):

| Hedefiniz | Bu Dosyayı Alın (`v0.1.0-beta.6`) | Sonra Bunu Yapın |
|---|---|---|
| **Windows masaüstü görüntüleyici** | `RuPDF-Viewer-v0.1.0-beta.6-windows-x64.msi` | Kurulum dosyasını çalıştırın (`x86` ve `arm64` sürümleri de mevcuttur) |
| **Windows komut satırı** | `rupdf-v0.1.0-beta.6-windows-x64.msi` | Kurulumu tamamlayın, ardından terminal açıp `rupdf --version` çalıştırın |
| **macOS masaüstü görüntüleyici** | `RuPDF-Viewer-v0.1.0-beta.6-macos-universal.dmg` | `.dmg` dosyasını açıp `RuPDF Viewer` uygulamasını Applications klasörüne sürükleyin |
| **macOS komut satırı** | `rupdf-v0.1.0-beta.6-macos-universal.tar.gz` | Arşivi açın ve `rupdf` ikilisini `PATH` yolunuza ekleyin |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0.beta.6_amd64.deb` | `sudo apt install ./rupdf_0.1.0.beta.6_amd64.deb` komutunu çalıştırın (`arm64` de mevcuttur) |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0.beta.6-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0.beta.6-1.x86_64.rpm` komutunu çalıştırın (`aarch64` de mevcuttur) |
| **Eski Linux / Alpine / kapsayıcılar** | `rupdf-v0.1.0-beta.6-linux-x86_64-musl.tar.gz` | Arşivi açıp doğrudan çalıştırın (sıfır dinamik kütüphane bağımlılığı) |
| **Python 3.9+ (`pyrupdf`)** | İşletim sisteminiz için `pyrupdf-0.1.0b6-cp39-abi3-*.whl` | `pip install --find-links . pyrupdf --pre` çalıştırın (`rupdf` paketini **kurmayın**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.6.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` çalıştırın |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.6.jar` | classpath'e ekleyin (gömülü JNI kütüphanelerini otomatik çıkarır ve önbelleğe alır) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.6-android.aar` | `app/libs/` klasörüne koyun (4 ABI'nin tamamını içerir) |
| **Apple iOS ve macOS** | `rupdf-v0.1.0-beta.6-apple-xcframework.zip` | Arşivi açın ve yerel Swift Package bağımlılığı olarak ekleyin |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.6.tar.gz` | Arşivi açın ve içindeki paketle `npm install` çalıştırın |

Debian `.deb` paketini `v0.1.0-beta.2` sürümünden yükseltmek için bir kez `sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.6_amd64.deb` çalıştırmanız gerekir. Paket üstverisi `0.1.0~beta.6` kullandığından kararlı `0.1.0` sürümüne yükseltme sorunsuz gerçekleşir. C/C++ SDK'ları, Cargo özellikleri ve paket yöneticisi şablonları için tam [Kurulum Kılavuzu](../getting-started/installation.md) sayfasına bakın.

<a id="quickstart"></a>

## ⚡ 3 Komutluk Hızlı Başlangıç

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text (pass --keep-hyphens to preserve line-end hyphens)
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and all embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF Neler İçerir

| Alan | Öne Çıkanlar |
|---|---|
| 🖼️ **Görüntüleme ve Çizim** | Saf Rust yazılım rasterleştiricisi, ICC v2/v4 renk yönetimi, CMYK üst baskı, 600+ DPI şeritli akış (`rupdf raster`), yerel GPU masaüstü görüntüleyici (`rupdf-viewer`) ve çerçevesiz tarayıcı WebViewer (`apps/webviewer/`). |
| 🔄 **29+ Girdiden 35+ Çıktıya** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, eski DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu (`IW44`/`TXTz`/`DIRM`, `JB2` desteklenmez), OFD, çizgi roman ve 15+ görüntü kod çözücüsünü açın. `--preset <archive\|print\|web\|rag\|editable>` ile PDF, EPS, SVG, görüntü, baskı akışı, Markdown, Office veya EPUB olarak dışa aktarın. |
| ✍️ **Düzenleme, Formlar ve İmzalama** | Değişmez anlık görüntü düzenleme, etiket koruyan `merge`/`split`/`resize`, AcroForms, `multifill`, XFDF/FDF, damgalar ve Bates numaralandırma, PDF/A (`1b`–`4f`) ve PDF/UA (`1`/`2`, `rupdf pdfua`) doğrulama ile beta yazma, PDF/X, Factur-X/ZUGFeRD ve SHA-256 PAdES / Ed25519 imzalama. |
| 🔍 **Metin, Tablo, OCR ve RAG** | Sayfa bazlı okuma sırası metin çıkarma (`--order <auto\|stream\|layout\|visual\|tags>`, `--keep-hyphens`), 5 stratejili tablo algılama, başlık duyarlı RAG parçaları (`rupdf chunks`), trigram ve bulanık arama, çevrimdışı Saf Rust OCR (`ocrs`/`rten`) ve 21 barkod türü. |
| 🔐 **Gerçek Redaksiyon ve Sağlamlaştırma** | İçerik akışı, piksel, bağlantı hedefi, akış formu, OCG, sayfa etiketi, JPEG üstverisi ve tam ek temizliği ile dizeler, standart dışı PDF adları ve akışlar genelinde kayıt sonrası zorunlu doğrulama. Çalışma alanı genelinde `#![forbid(unsafe_code)]`, `--timeout` ve `--strict-warnings`. |
| 🧩 **Modüler Crate'ler, MCP ve SDK'lar** | Birleşik `rupdf` crate'i (7 eklenebilir Cargo özelliği), yalın `ruoffice` Office crate'i, 44 alt komutlu CLI (`rupdf`, `pdfua` ve `raster` dahil), 11 araçlı izole MCP sunucusu (`rupdf-mcp`) ile C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift ve `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Bağımsız Kıyaslamalar (`v0.1.0-beta.5`, 1 Ocak 2027)

Bağımsız bir denetim, yayımlanan **`v0.1.0-beta.5`** ikili dosyalarını 1 Ocak 2027 tarihinde ölçtü (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI, aksi belirtilmedikçe çizimde tek iş parçacığı). Tam tablolar ve `v0.1.0-beta.6` düzeltmeleri için [Kıyaslamalar ve Doğrulama](../benchmarks/index.md), sınırlar için [Bilinen Sınırlar](../reference/known-limits.md) sayfasına bakın.

| Kıyaslama | RuPDF `beta.5` | MuPDF `1.28.7` | PDFium `162.0` | Notlar ve `v0.1.0-beta.6` Güncellemeleri |
|---|---|---|---|---|
| **Karma dosyalar** (40 yeni / 40 bilinen, dosya başı 1 başlatma) | **`5.4 s`** / **`10.0 s`** | `7.4 s` / `11.0 s` | `9.0 s` / `13.4 s` | 8 hız sütununun tamamında 1. sırada. Yalnızca çalışma `5.2 s` / `9.7 s` (hayro `9.8 s` / `14.1 s`) |
| **Uzun belgeler** (10 yeni / 12 bilinen, dosya başı 1 başlatma) | **`15.3 s`** / **`24.2 s`** | `15.9 s` / `25.4 s` | `19.8 s` / `30.8 s` | Yalnızca çalışma `15.2 s` / `24.2 s` (hayro `23.5 s` / `37.6 s`) |
| **Çoklu iş parçacığı** (300 sayfa, 8 iş parçacığı, CLI) | **`2.6 s`** | `9.8 s` | Tek iş parçacığı | 1 iş parçacığı `8.3 s`, MuPDF `14.5 s`. 40 yeni dosyada RAM **`27 MB`** tipik / **`49 MB`** tepe düzeyine indi |
| **Metin hızı** (40 yeni / 40 bilinen) | **`0.78 s`** / **`0.99 s`** | `1.40 s` / `2.28 s` | `3.00 s` / `4.32 s` | Varsayılan olarak çok iş parçacıklı. Tek iş parçacığı `-T 1` `1.31 s`, MuPDF `1.42 s` |
| **Görsel doğruluk** (241 yeni / 2,136 önceki) | **`0 / 430`** / `0` gerileme | `4 / 442` | `0 / 435` | Yeni GovDocs1 üzerinde `0` sapma (Poppler `17 / 453`), 2,136 önceki sayfada `0` gerileme |
| **Metin doğruluğu** (254 web / 15 makale, kelime ve sıra) | `97.66%` / `94.13%` ve `95.46%` / `96.55%` | `97.11%` / `97.93%` ve `94.13%` / `98.17%` | `97.85%` / **`98.22%`** ve `94.28%` / `98.06%` | `--keep-hyphens` web kelimelerini **`97.98%`** yapar (`94.16%` sıra). Web sırası `93.57%` düzeyinden `94.13%` düzeyine çıktı |
| **Hasarlı PDF'ler** (5,800 yeni bozuk dosya) | **`0` çökme / `0` donma** (`5,025` açıldı) | `0` çökme (`4` &gt;15 s) | `0` çökme (`4` &gt;15 s) | `%87` açıldı (hayro `1,115` çökme, Poppler `7` &gt;15 s). Yalnızca RuPDF'nin açtıklarının `%45`'i uyarıyla boş çıktı |
| **Karartma ve imzalar** (63 nokta / 18 imza) | **`0` sızıntı** (`54` temiz, `9` ret), `17/18` imza | — | — | 63 noktada sıfır sızıntı. `clean -S` CFF, MuPDF ve Poppler üzerinde piksel piksel eşleşti. Sona veri eklenmiş `1` imza kapsam notuyla kabul edildi (`pyHanko` gibi) |
| **Baskı renkleri** (500 CMYK örneği, CIE76) | **`1.6`** ort. (`beta.4` `4.0`) | **`0.2`** ort. | `0.7` ort. | Ortalama `4.0` düzeyinden **`1.6`** düzeyine indi (Poppler `5.0`). `beta.6` CI `1.418` (`K=100%` için `1.210`) koruyor |
| **PDF/A ve PDF/UA** (`veraPDF 1.30.4`) | **`143/156`** UA-1 ve **`76/84`** UA-2 (`0` FP), `1,168/1,333` PDF/A | — | — | Küçük sayfalar `36/37` ve `55/62`, gerçek belgeler `13/158` (`-O` ile `57/158`). `beta.6` `W-01`–`W-14` bulgularını düzeltir (yeniden denetim bekleniyor) |
---

<a id="cli-and-sdks"></a>

## 💻 Hızlı Kod Örnekleri

### Rust (`rupdf` ve `ruoffice`, Edition 2024, MSRV 1.93)

Beta sürecinde crate'ler henüz crates.io üzerinde yayınlanmadığı için sabitlenmiş Git sürüm etiketine bağlanın:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.6", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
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

Resmi paket adı **`pyrupdf`** şeklindedir (PyPI üzerindeki ilişkisiz bir projeye ait olan `rupdf` değildir). İndirdiğiniz wheel paketini `pip install --find-links . pyrupdf --pre` ile kurun:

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

### Tüm Dil Bağlamaları ve Geçiş Kılavuzları

| Ekosistem | Hızlı Başlangıç | Belgeler |
|---|---|---|
| **Python 3.9+** (`pyrupdf`) | `pip install --find-links . pyrupdf --pre` | [Python Başvurusu](../reference/python.md) · [PyMuPDF'ten Geçiş](../migration/from-pymupdf.md) |
| **WASM / TS ve WebViewer** | `cd apps/webviewer && npm install && npm start` | [WASM ve TS Başvurusu](../reference/wasm-typescript.md) |
| **C11 ve C++20** | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ ve C# Başvurusu](../reference/c-cpp-csharp.md) |
| **.NET 8 (C#)** | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` | [C, C++ ve C# Başvurusu](../reference/c-cpp-csharp.md) |
| **Java, Android ve iOS** | `rupdf-java-0.1.0-beta.6.jar`, `rupdf-v0.1.0-beta.6-android.aar`, `RuPDF.xcframework` | [Java, Android ve iOS](../reference/java-android.md) |
| **Diğer Araçlardan Geçiş** | Yan yana CLI ve API tabloları | [MuPDF'ten Geçiş](../migration/from-mupdf.md) · [PDFium, Poppler ve qpdf'ten Geçiş](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Güvenlik ve Emniyet

- **%100 güvenli Rust motoru.** Çalışma alanındaki 20 crate'in tamamı `#![forbid(unsafe_code)]` kuralını uygular ve `cargo deny` çekirdek motor, CLI, MCP ve WebAssembly hedeflerinde `cc`, `cmake` ile `bindgen` kullanımını yasaklar.
- **Sınırlı kaynaklar ve katı uyarılar.** Kesin `Limits`, `4,096` yükseltilmiş özyineleme korumalı düz ve iç içe (`1,000,000`) Form XObject sınırları, `--timeout <secs>`, `--max-form-expansions` ve `--strict-warnings` sunucuları kötü niyetli girdilerden korur.
- **Doğrulanmış redaksiyon ve özel bildirim.** `rupdf redact` içerik akışlarını, pikselleri, bağlantı hedeflerini, akış form değerlerini, OCG adlarını, sayfa etiketlerini, JPEG üstverisini ve `--scrub-attachments` ile tüm ekleri temizler. Ardından `0` ile çıkmadan önce dosyayı yeniden açıp dizeleri, standart dışı PDF adlarını ve akışları doğrular. Güvenlik açıklarını [`SECURITY.md`](../../SECURITY.md) üzerinden gizlice bildirin ve tam [Güvenlik ve Emniyet Modeli](../reference/security-and-safety.md) belgesini okuyun.

---

<a id="build-it-yourself"></a>

## ⚙️ Kaynaktan Derleyin

Çekirdek kütüphaneler, CLI, MCP veya WebAssembly için sıfır C veya C++ derleyicisiyle Rust `1.93+` ([`rust-toolchain.toml`](../../rust-toolchain.toml) içinde `stable` kanalı, Edition 2024) gerekir. Linux masaüstünde `rupdf-viewer` derlerken sistem pencereleme başlıklarını kurun (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
cargo install --path crates/cli     # multicall rupdf CLI + rupdf-raster
cargo install --path crates/viewer  # GPU desktop viewer
cargo install --path crates/mcp     # sandboxed MCP server
```

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
```

---

<a id="credits"></a>

## 📜 Belgeler, Teşekkür ve Lisans

- **Belgeler:** **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** (Read the Docs aynası **[https://rupdf.readthedocs.io/en/latest/](https://rupdf.readthedocs.io/en/latest/)** adresindedir, kaynak [`docs/index.md`](../index.md) içindedir).
- **Proje Yönetişimi:** [`CHANGELOG.md`](../../CHANGELOG.md), [`CONTRIBUTING.md`](../../CONTRIBUTING.md), [`SECURITY.md`](../../SECURITY.md) ve [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Açık Kaynak Bağımlılıkları:** [HarfRust](https://github.com/harfbuzz/harfrust), [read-fonts & skrifa](https://github.com/googlefonts/fontations), [fontique](https://github.com/linebender/parley), [html5ever](https://github.com/servo/html5ever), [Taffy](https://github.com/DioxusLabs/taffy), [comrak](https://github.com/kivikakk/comrak), [ocrs & rten](https://github.com/robertknight/ocrs), [wgpu](https://github.com/gfx-rs/wgpu), [winit](https://github.com/rust-windowing/winit), [AccessKit](https://github.com/AccessKit/accesskit), URW Base 35 Fontları (Font Exception ile `AGPL-3.0-or-later`) ve Adobe CMap Resources & Glyph List (3-Clause BSD).

**GNU Affero General Public License v3.0 veya sonrası (`AGPL-3.0-or-later`)** kapsamında lisanslanmıştır. Tam metin için [`LICENSE`](../../LICENSE) dosyasına bakın.
