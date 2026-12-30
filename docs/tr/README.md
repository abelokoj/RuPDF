<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Dil:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Hızlı. Güvenli. Saf Rust.

**RuPDF, PDF dosyalarını okur, çizer, düzenler, imzalar ve kalıcı olarak redakte eder.** Ayrıca Office belgelerini, e-kitapları, vektör grafikleri ve görüntüleri 35'ten fazla çıktı biçimine dönüştürür. Her şey tek bir Saf Rust motorunda sıfır C veya C++ bağımlılığıyla çevrimdışı çalışır ve CLI, masaüstü görüntüleyici, tarayıcı WebViewer, MCP sunucusu ile altı dil bağlaması sunar.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.3-168349?style=flat-square&logo=github&logoColor=white" alt="Sürüm v0.1.0-beta.3"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android ve WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Durumu"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code yasak"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Girdi ve 35+ Çıktı Biçimi"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="Belgeler"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Lisans AGPL-3.0-or-later"></a>

<a href="#download">İndir</a> · <a href="#quickstart">Hızlı Başlangıç</a> · <a href="#features">Özellikler</a> · <a href="#independent-benchmarks">Kıyaslamalar</a> · <a href="#cli-and-sdks">SDK'lar</a> · <a href="#security-and-safety">Güvenlik</a> · <a href="#build-it-yourself">Derle</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.3-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.3 İndir"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Belgeleri Oku"></a>

</div>

---

> **Beta Durumu (`v0.1.0-beta.3`):** Değerlendirme, görüntü oluşturma, dönüştürme, metin çıkarma ve doğrulanabilir iş akışları için hazırdır. Hukuken bağlayıcı PDF/A arşiv sertifikasyonu için RuPDF'in yanında harici [`veraPDF`](https://verapdf.org/) aracını çalıştırın. [Bilinen Sınırlar](../reference/known-limits.md), [Sorun Giderme](../guides/troubleshooting.md) ve [`CHANGELOG.md`](../../CHANGELOG.md) sayfalarını okuyun. Belgeler **[abelokoj.github.io/RuPDF](https://abelokoj.github.io/RuPDF/)** adresindedir ([rupdf.readthedocs.io](https://rupdf.readthedocs.io/en/latest/) aynasıyla birlikte).

<a id="download"></a><a id="install"></a>

## 📥 Hangi dosyayı indirmeliyim?

Doğrulanmış **`v0.1.0-beta.3`** ikililerini ve `SHA256SUMS.txt` dosyasını **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.3)** üzerinden edinin (beta süresince crates.io, PyPI, npm, NuGet ve Maven Central kayıtları henüz aktif değildir):

| Hedefiniz | Bu Dosyayı Alın (`v0.1.0-beta.3`) | Sonra Bunu Yapın |
|---|---|---|
| **Windows masaüstü görüntüleyici** | `RuPDF-Viewer-v0.1.0-beta.3-windows-x64.msi` | Kurulum dosyasını çalıştırın (`x86` ve `arm64` sürümleri de mevcuttur) |
| **Windows komut satırı** | `rupdf-v0.1.0-beta.3-windows-x64.msi` | Kurulumu tamamlayın, ardından terminal açıp `rupdf --version` çalıştırın |
| **macOS masaüstü görüntüleyici** | `RuPDF-Viewer-v0.1.0-beta.3-macos-universal.dmg` | `.dmg` dosyasını açıp `RuPDF Viewer` uygulamasını Applications klasörüne sürükleyin |
| **macOS komut satırı** | `rupdf-v0.1.0-beta.3-macos-universal.tar.gz` | Arşivi açın ve `rupdf` ikilisini `PATH` yolunuza ekleyin |
| **Linux (Debian / Ubuntu)** | `rupdf_0.1.0~beta.3_amd64.deb` | `sudo apt install ./rupdf_0.1.0~beta.3_amd64.deb` komutunu çalıştırın |
| **Linux (Fedora / RHEL 9+)** | `rupdf-0.1.0~beta.3-1.x86_64.rpm` | `sudo dnf install ./rupdf-0.1.0~beta.3-1.x86_64.rpm` komutunu çalıştırın |
| **Eski Linux / Alpine / kapsayıcılar** | `rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` | Arşivi açıp doğrudan çalıştırın (sıfır dinamik kütüphane bağımlılığı) |
| **Python 3.9+ (`pyrupdf`)** | İşletim sisteminiz için `pyrupdf-0.1.0b3-cp39-abi3-*.whl` | `pip install --find-links . pyrupdf --pre` çalıştırın (`rupdf` paketini **kurmayın**) |
| **.NET 8 (C#)** | `RuPDF.0.1.0-beta.3.nupkg` | `dotnet add package RuPDF --prerelease --source ./local-nupkgs` çalıştırın |
| **Java (JVM 17+)** | `rupdf-java-0.1.0-beta.3.jar` | classpath'e ekleyin (gömülü JNI kütüphanelerini otomatik çıkarır ve önbelleğe alır) |
| **Android (API 24+)** | `rupdf-v0.1.0-beta.3-android.aar` | `app/libs/` klasörüne koyun (4 ABI'nin tamamını içerir) |
| **Apple iOS ve macOS** | `rupdf-v0.1.0-beta.3-apple-xcframework.zip` | Arşivi açın ve yerel Swift Package bağımlılığı olarak ekleyin |
| **WebAssembly / TypeScript** | `rupdf-wasm-v0.1.0-beta.3.tar.gz` | Arşivi açın ve içindeki paketle `npm install` çalıştırın |

C/C++ SDK'ları, Cargo özellikleri ve paket yöneticisi şablonları için tam [Kurulum Kılavuzu](../getting-started/installation.md) sayfasına bakın.

<a id="quickstart"></a>

## ⚡ 3 Komutluk Hızlı Başlangıç

```bash
# Render pages to PNG at 150 DPI
rupdf draw -r 150 -o page-%d.png report.pdf

# Extract reading-order plain text or Markdown
rupdf draw -F txt -o report.txt report.pdf

# Permanently scrub PII and embedded attachments (verifies output before exiting 0)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

---

<a id="features"></a>

## ✨ RuPDF Neler İçerir

| Alan | Öne Çıkanlar |
|---|---|
| 🖼️ **Görüntüleme ve Çizim** | Saf Rust yazılım rasterleştiricisi, ICC v2/v4 renk yönetimi, CMYK üst baskı, 600+ DPI şeritli akış (`rupdf raster`), yerel GPU masaüstü görüntüleyici (`rupdf-viewer`) ve çerçevesiz tarayıcı WebViewer (`apps/webviewer/`). |
| 🔄 **29+ Girdiden 35+ Çıktıya** | PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, eski DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML, Markdown, XPS, SVG, DjVu, OFD, çizgi roman ve 15+ görüntü kod çözücüsünü açın. `--preset <archive\|print\|web\|rag\|editable>` ile PDF, EPS, SVG, görüntü, baskı akışı, Markdown, Office veya EPUB olarak dışa aktarın. |
| ✍️ **Düzenleme, Formlar ve İmzalama** | Değişmez anlık görüntü düzenleme, AcroForms, CSV/JSON `multifill`, XFDF/FDF, kaldırılabilir damgalar ve Bates numaralandırma, PDF/A (`1b`–`4f`), PDF/UA, PDF/X, Factur-X/ZUGFeRD faturaları ve SHA-256 PAdES / Ed25519 imzalama. |
| 🔍 **Metin, Tablo, OCR ve RAG** | Sayfa bazlı okuma sırası metin çıkarma (`--order <auto\|stream\|layout\|visual\|tags>`), 5 stratejili tablo algılama, başlık duyarlı RAG parçaları (`rupdf chunks`), trigram ve bulanık arama, çevrimdışı Saf Rust OCR (`ocrs`/`rten`) ve 21 barkod türü. |
| 🔐 **Gerçek Redaksiyon ve Sağlamlaştırma** | İçerik akışı, piksel, bağlantı hedefi, akış formu, OCG, sayfa etiketi ve JPEG üstveri temizliği ile kayıt sonrası zorunlu yeniden açma doğrulaması. Çalışma alanı genelinde `#![forbid(unsafe_code)]`, `--timeout` ve `--strict-warnings`. |
| 🧩 **Modüler Crate'ler, MCP ve SDK'lar** | Birleşik `rupdf` crate'i (7 eklenebilir Cargo özelliği), yalın `ruoffice` Office crate'i, 43 alt komutlu CLI, 11 araçlı izole MCP sunucusu (`rupdf-mcp`) ile C11, C++20, .NET 8, Python (`pyrupdf`), Java/Android, iOS/Swift ve `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Bağımsız Kıyaslamalar (`v0.1.0-beta.2`, 30 Aralık 2026)

Bağımsız bir denetim 30 Aralık 2026'da yayımlanan **`v0.1.0-beta.2`** ikililerini ölçtü (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI sıkıştırılmamış, aksi belirtilmedikçe tek iş parçacığı). Güven aralıkları, doğruluk tabloları ve CI kapıları için [Kıyaslamalar ve Doğrulama](../benchmarks/index.md), tüm uyarılar için [Bilinen Sınırlar](../reference/known-limits.md) sayfasını okuyun.

| Kıyaslama | RuPDF `beta.2` | MuPDF `1.28.7` | PDFium `162.0` | Notlar ve `v0.1.0-beta.3` Güncellemeleri |
|---|---|---|---|---|
| **12 uzun kitap** (1,200 sayfa, yalnızca çalışma) | **`19.8 s`** | `23.4 s` | `23.2 s` | En hızlı toplam süre (`beta.1` `22.4 s`, hayro `34.4 s`). Kitap başına MuPDF ile neredeyse eşit (`0.98` oranı) |
| **40 karma dosya, yalnızca çalışma** (&le;8s, açık tutulmuş) | `9.65 s` | `10.17 s` | **`9.08 s`** | `beta.1` (`10.94 s`) sürümünden `%12` daha hızlı. İlk üç arasında istatistiksel eşitlik |
| **40 karma dosya, 1 başlatma/dosya** (CLI betikleri) | **`9.90 s`** | `10.36 s` | `11.49 s` | PDFium karşısında dosya başına `0.77`, MuPDF karşısında `1.05` oranı |
| **Çok iş parçacıklı** (300 sayfa, 8 iş parçacığı, yalnızca CLI) | **`2.69 s`** | `8.51 s` | Tek iş parçacığı | 1 iş parçacığı `7.29 s` iken MuPDF `10.2 s`. MuPDF C kütüphanesi çağıranları sayfaları doğrudan paralelleştirebilir |
| **Başlatma** (boş sayfa / standart PDF yazı tipi) | `6 ms` / `9.5 ms` | `5 ms` / `12.5 ms` | **`2.7 ms`** / `82 ms` | `beta.3`, eksik sistem yazı tiplerinde soğuk disk taraması gecikmesini kaldırır (`T-06`) |
| **Web metin yakalama** (254 dosya, kelime / sırayla) | **`97.98%`** / `92.02%` | `97.11%` / `97.93%` | `97.85%` / **`98.22%`** | 10 araç arasında en yüksek kelime yakalama (derlem `beta.2` düzeltmelerine yön verdi). `beta.3` okuma sırasını iyileştirir (`T-11`) |
| **Bozuk PDF'ler** (5,200 yeni bozulmuş dosya) | **`0` çökme / `0` takılma** (`4,521` açıldı) | `0` çökme (`2` &gt;15 s) | `0` çökme (`4` &gt;15 s) | Poppler `3` çökme, hayro `1,001` çökme. Yalnızca RuPDF'in açtıklarının `%36`'sı uyarılarla boş çizildi |
| **Görsel doğruluk** (711 yeni / 572 bilinen dosya) | `1.59%` / `0.42%` *(CMYK gerilemesi)* | `1.64%` / `0.41%` | `0.00%` / `0.21%` | `beta.2`'deki 15 yeni aykırı sayfanın tamamı açık CMYK tonlarından kaynaklandı (`beta.1` `0` idi). `beta.3`'te düzeltildi (`T-02`) |
| **PDF/A ve PDF/UA** (tam `veraPDF` derlemi) | `965/1,333` PDF/A (`72%`), `79/240` PDF/UA | — | — | `%8` PDF/A yanlış alarm. `beta.3` dönüştürücü öz-denetimi, `/AP` yazı tipi kontrolleri ve ana kuralları ekler (`T-04`, `T-05`) |
| **İmzalar ve Redaksiyon** | **`21/21`** imza, `34/39` eski gizli veri | — | — | `pyHanko 0.38.2` ile eşleşir. `beta.3` yeni test edilen 3 sessiz redaksiyon sızıntısını kapatır (`T-03`) ve düz çizim sınırını 1M yapar (`T-01`) |

---

<a id="cli-and-sdks"></a>

## 💻 Hızlı Kod Örnekleri

### Rust (`rupdf` ve `ruoffice`, Edition 2024, MSRV 1.93)

Beta sürecinde crate'ler henüz crates.io üzerinde yayınlanmadığı için sabitlenmiş Git sürüm etiketine bağlanın:

```toml
[dependencies]
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3" }
# Minimal PDF-only build:
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.3", default-features = false, features = ["pdf"] }
# Lean Office-only crate (no JS, OCR, or barcode deps):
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
| **Java, Android ve iOS** | `rupdf-java-0.1.0-beta.3.jar`, `rupdf-v0.1.0-beta.3-android.aar`, `RuPDF.xcframework` | [Java, Android ve iOS](../reference/java-android.md) |
| **Diğer Araçlardan Geçiş** | Yan yana CLI ve API tabloları | [MuPDF'ten Geçiş](../migration/from-mupdf.md) · [PDFium, Poppler ve qpdf'ten Geçiş](../migration/from-pdfium-poppler-qpdf.md) |

---

<a id="security-and-safety"></a>

## 🔒 Güvenlik ve Emniyet

- **%100 güvenli Rust motoru.** Çalışma alanındaki 20 crate'in tamamı `#![forbid(unsafe_code)]` kuralını uygular ve `cargo deny` çekirdek motor, CLI, MCP ve WebAssembly hedeflerinde `cc`, `cmake` ile `bindgen` kullanımını yasaklar.
- **Sınırlı kaynaklar ve katı uyarılar.** Kesin `Limits`, düz (`1,000,000`) ve iç içe (`4,096`) Form XObject sınırları, `--timeout <secs>`, `--max-form-expansions` ve `--strict-warnings` sunucuları kötü niyetli girdilerden korur.
- **Doğrulanmış redaksiyon ve özel bildirim.** `rupdf redact` içerik akışlarını, pikselleri, bağlantı hedeflerini, akış form değerlerini, OCG adlarını, sayfa etiketlerini, JPEG yorumlarını ve isteğe bağlı `--scrub-attachments` eklerini temizler. Ardından `0` ile çıkmadan önce kaydedilen dosyayı yeniden açıp tarar. Güvenlik açıklarını [`SECURITY.md`](../../SECURITY.md) üzerinden gizlice bildirin ve tam [Güvenlik ve Emniyet Modeli](../reference/security-and-safety.md) belgesini okuyun.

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
