<div align="center">

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="../images/banner-dark.svg">
  <source media="(prefers-color-scheme: light)" srcset="../images/banner-light.svg">
  <img alt="RuPDF" src="../images/banner-dark.svg" width="960">
</picture>

<p align="center"><strong>Dil:</strong> <a href="../../README.md">English</a> | <a href="../ar/README.md">العربية</a> | <a href="../pt-BR/README.md">Português (Brasil)</a> | <a href="../../README.zh-CN.md">简体中文</a> | <a href="../zh-TW/README.md">繁體中文</a> | <a href="../ja-JP/README.md">日本語</a> | <a href="../ko-KR/README.md">한국어</a> | <a href="../tr/README.md">Türkçe</a> | <a href="../ru/README.md">Русский</a> | <a href="../vi-VN/README.md">Tiếng Việt</a> | <a href="../th/README.md">ไทย</a> | <a href="../de-DE/README.md">Deutsch</a> | <a href="../es/README.md">Español</a> | <a href="../uk-UA/README.md">Українська</a> | <a href="../pl/README.md">Polski</a> | <a href="../bn/README.md">বাংলা</a> | <a href="../it-IT/README.md">Italiano</a> | <a href="../fr-FR/README.md">Français</a></p>

### Hızlı. Güvenli. Saf Rust.

Sıfır C/C++ motor bağımlılığıyla Saf Rust dilinde sıfırdan geliştirilmiş bağımsız ve %100 bellek güvenli (`#![forbid(unsafe_code)]`) belge motoru. Modüler `rupdf` ve `ruoffice` crate'leri üzerinden PDF, Office, e-kitap, EPS, SVG, OCR, barkod, kalıcı redaksiyon, dijital imzalama ve RAG süreçlerini kapsar. Çalışma alanı 43 alt komutlu bir CLI, GPU destekli masaüstü görüntüleyici, tarayıcı WebViewer, izole MCP sunucusu ve altı yerel dil bağlaması sunar.

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Release-v0.1.0--beta.2-168349?style=flat-square&logo=github&logoColor=white" alt="Sürüm v0.1.0-beta.2"></a>
<a href="#download"><img src="https://img.shields.io/badge/Platforms-Windows_%7C_macOS_%7C_Linux_%7C_iOS_%7C_Android_%7C_WASM-2563EB?style=flat-square" alt="Windows, macOS, Linux, iOS, Android ve WASM"></a>
<a href="https://github.com/abelokoj/RuPDF/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/abelokoj/RuPDF/ci.yml?branch=main&style=flat-square&label=CI&logo=githubactions&logoColor=white" alt="CI Durumu"></a>
<a href="#security-and-safety"><img src="https://img.shields.io/badge/unsafe__code-forbid-10B981?style=flat-square" alt="unsafe_code yasak"></a>
<a href="../getting-started/supported-formats.md"><img src="https://img.shields.io/badge/Formats-29%2B_In_%2F_35%2B_Out-0F766E?style=flat-square" alt="29+ Girdi ve 35+ Çıktı Biçimi"></a>
<a href="#build-it-yourself"><img src="https://img.shields.io/badge/Rust-1.93%2B_(2024)-DEA584?style=flat-square&logo=rust&logoColor=black" alt="Rust 1.93+ (Edition 2024)"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Docs-GitHub_Pages-DC2626?style=flat-square&logo=materialformkdocs&logoColor=white" alt="GitHub Pages Belgeleri"></a>
<a href="../../LICENSE"><img src="https://img.shields.io/badge/License-AGPL--3.0--or--later-1F6FEB?style=flat-square&logo=spdx&logoColor=white" alt="Lisans AGPL-3.0-or-later"></a>

<a href="#why-it-exists">Neden geliştirildi</a> · <a href="#overview">Genel bakış</a> · <a href="#independent-benchmarks">Kıyaslamalar</a> · <a href="#download">İndir</a> · <a href="#the-tour">Özellik turu</a> · <a href="#security-and-safety">Güvenlik</a> · <a href="#cli-and-sdks">CLI ve SDK'lar</a> · <a href="#faq">SSS</a> · <a href="#build-it-yourself">Derle</a>

<a href="https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2"><img src="https://img.shields.io/badge/Download-v0.1.0--beta.2-168349?style=for-the-badge&logo=github&logoColor=white" alt="v0.1.0-beta.2 İndir"></a>
<a href="https://abelokoj.github.io/RuPDF/"><img src="https://img.shields.io/badge/Read_Docs-abelokoj.github.io%2FRuPDF-1E293B?style=for-the-badge&logo=materialformkdocs&logoColor=white" alt="Belgeleri Oku"></a>

</div>

---

<a id="why-it-exists"></a>

## 💡 Neden geliştirildi

Güvenilmeyen PDF'ler, Office belgeleri, yazı tipleri ve gömülü görseller modern yazılımlardaki en yüksek riskli ayrıştırıcı (parser) yüzeylerinden biridir. Buna rağmen çoğu belge işleme hattı hâlâ görüntüleme için on yıllardır kullanılan C ve C++ kütüphanelerini Office dönüştürme ve OCR için ayrı çalışma zamanlarıyla bir araya getirir. Ayrıca karartma için kırılgan görsel kaplamalara ve çok çekirdekli sunucular ile WebAssembly'ye ters düşen iş parçacığı başına bağlam kilitlerine dayanır.

**RuPDF** sıfırdan temiz bir yol izler. Her ayrıştırıcı, görüntü kod çözücü, ICC renk hattı, OpenType şekillendirici, yazılım rasterleştirici, Office/e-kitap yerleşim motoru, barkod kod çözücü, OCR çalışma zamanı ve kriptografik imzalayıcı tek bir `#![forbid(unsafe_code)]` Saf Rust çalışma alanında yer alır. Motorun hiçbir C/C++ bağımlılığı yoktur ve `Send + Sync` değişmez belge anlık görüntüleri sunar. Tek bir motor, 43 alt komutlu çok çağrılı CLI'ı, yerel GPU masaüstü görüntüleyiciyi, tarayıcı WebViewer'ı, izole MCP sunucusunu, modüler Rust crate'lerini (`rupdf` ve `ruoffice`) ve altı yerel dil bağlamasını güçlendirir.

> **Beta Durumu (`v0.1.0-beta.2`):** RuPDF'in görüntü oluşturucusu, bozuk dosya kurtarma sistemi, redaksiyon motoru ve imza doğrulayıcısı 28–29 Aralık 2026 tarihlerinde MuPDF, PDFium, Poppler, Xpdf, hayro, Ghostscript, pdf.js, PDFBox, PyMuPDF, qpdf ve pyHanko karşısında bağımsız olarak denetlenmiştir. Genel API'ler ve PDF/A uyumluluk kontrolleri olgunlaşmaya devam etmektedir ve crates.io, PyPI (`pyrupdf`), npm ile NuGet paketleri henüz yayınlanmamıştır. Hukuken bağlayıcı PDF/A arşiv sertifikasyonu için RuPDF'in yanında harici [`veraPDF`](https://verapdf.org/) aracını çalıştırın.

---

<a id="overview"></a>

## 🚀 Genel bakış

RuPDF, sabit yerleşimli belgeleri, akışkan e-kitapları, modern ve eski Office paketlerini, vektör grafikleri ve raster görselleri tek bir iş parçacığı güvenli Saf Rust hattı altında birleştirir. Her şey sıfır C/C++ derleme aracı ve sıfır sessiz ağ çağrısıyla tamamen çevrimdışı çalışır.

<table>
<tr>
<td width="33%" valign="top"><h3>⚡ C/C++ Sınıfında Güvenli Hız</h3><p>572 PDF üzerinde yalnızca <b>%0.21</b> bağımsız görsel sapma oranıyla PDFium ve hayro ile eşitlenir, 5.000 bozuk dosyada <b>0 çökme</b> verir. 1.200 kitap sayfasında MuPDF ve PDFium ile berabere kalır (<code>27.7 s</code>, yalnızca çalışma) ve 8 iş parçacığında MuPDF CLI'dan <b>~2.5&times; daha hızlı</b> çalışır.</p></td>
<td width="33%" valign="top"><h3>🔐 Güvenlik ve Gerçek Redaksiyon</h3><p>Çalışma alanı genelinde <code>#![forbid(unsafe_code)]</code> ve sıfır C/C++ motor politikası, yorumlama zamanı <code>Limits</code>/<code>--timeout</code> sınırları, varsayılan modda <b>36/39</b> gizli nokta temizliği (<code>beta.2</code> içinde <code>/AF</code> temizliği ve kayıt sonrası tarama ile) ve <b>16/16</b> imza tahrifat saldırısının yakalanması.</p></td>
<td width="33%" valign="top"><h3>🖥️ Tek Motor, Her Yerde</h3><p><b>29+</b> girdiden <b>35+</b> çıktıya (PDF, Office, EPS, e-kitap, OCR, 21 barkod), modüler <code>rupdf</code> ve yalın <code>ruoffice</code> crate'leri, 43 alt komutlu CLI, GPU masaüstü görüntüleyici, tarayıcı WebViewer, MCP sunucusu ve 6 yerel SDK.</p></td>
</tr>
</table>

### ✨ RuPDF neler içerir

| Alan | Öne çıkanlar |
| :--- | :--- |
| 🖼️ **Görüntüleme ve Çizim** | Kesin kapsama alanlı yazılım rasterleştirici, ICC v2/v4 renk yönetimi, CMYK ve spot üst baskı (overprint), 600+ DPI şeritli akış (`rupdf raster`), yerel `wgpu` + `winit` + `AccessKit` GPU masaüstü görüntüleyici (`rupdf-viewer`) ve başlangıç tarayıcı WebViewer (`apps/webviewer/`). |
| 🔄 **Evrensel Dönüştürme** | **29+ girdi biçimi** (PDF 1.0–2.0, EPS, DOCX/XLSX/PPTX, ODT/ODS/ODP, eski DOC/XLS/PPT, HWPX, EPUB, MOBI/AZW3, FB2, CHM, RTF, EML, HTML/XHTML, Markdown, XPS, SVG, DjVu, OFD, çizgi romanlar, 15+ görüntü kodlayıcı) ile tek bayraklı ön ayarlar (`--preset archive\|print\|web\|rag\|editable`) kullanarak **35+ çıktı biçimi**. |
| ✍️ **Düzenleme, İmzalama ve Redaksiyon** | Değişmez anlık görüntü `Edit`/`History`, AcroForms ve XFDF/FDF/`multifill`, kaldırılabilir damgalar ve Bates numaralandırma, PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`) ve Ed25519 imzalama, Factur-X/ZUGFeRD e-faturaları ve `--scrub-attachments` ile gerçek içerik akışı redaksiyonu. |
| 🔍 **Metin, Tablolar ve RAG** | Okuma sırası ve içerik akışı sırası (`--order stream`) metin çıkarma, 5 stratejili puanlı tablo tespiti, başlık bağlamlı RAG parçalama (`rupdf chunks` artı `tsv`, `hocr`, `alto`, `exact-html`), trigram ve OCR-bulanık arama ile MathML/grafik/anahtar-değer `rupdf intel`. |
| 🏷️ **OCR ve 21 Barkod** | Aranabilir `ocr.pdf` katmanları üreten Saf Rust çevrimdışı sinir ağı (`ocrs`/`rten` ve Safetensors) seçici OCR, ayrıca otomatik eğiklik ve gürültü yedekleriyle 21 ISO/IEC ve SMPTE 1B/2B barkod standardının tamamında Saf Rust kodlama/çözme. |
| 🧩 **Modüler Crate'ler ve SDK'lar** | `rupdf` üzerinde 7 eklemeli Cargo özelliği + yalın `ruoffice` Office crate'i, 43 alt komutlu çok çağrılı CLI, 11 araçlı izole MCP sunucusu (`rupdf-mcp`), ayrıca C11, C++20, .NET 8, Python (`pyrupdf` `abi3-py39`), Java, 4-ABI Android AAR, Apple iOS/macOS XCFramework ve `@rupdf/wasm`. |

---

<a id="independent-benchmarks"></a>

## 📊 Bağımsız kıyaslamalar

Bağımsız bir denetim 29 Aralık 2026'da `v0.1.0-beta.1` sürüm ikililerini ölçtü (AMD Ryzen 7 6800H, Ubuntu 26.04/WSL, 150 DPI sıkıştırılmamış çıktı, 3 çalıştırmanın medyanı, uzun kitaplar için 2 çalıştırma). Aşağıda hem **yalnızca çalışma** (başlatma çıkarılmış) hem de **dosya başına bir başlatma** süreleri sunulmaktadır. Bu dosyalar 28 Aralık'ta görülmemişti ve o tarihten sonraki bulgular `v0.1.0-beta.2` düzeltmelerine yön verdi, dolayısıyla gelecek sürümler ayrı tutulan taze bir derlemde değerlendirilecektir. Güven aralıkları, uyarılar ve CI kapıları için [Kıyaslamalar ve Doğrulama](../benchmarks/index.md) sayfasına bakın.

| Kıyaslama | RuPDF `beta` | MuPDF `1.28.7` | PDFium `162.0` | Diğer Motorlar |
|---|---|---|---|---|
| **Görsel doğruluk** (572 GovDocs1 + SafeDocs PDF, 1.031 sayfa, bağımsız sapma oranı, düşük daha iyi) | **`0.21%`** (2/952 sayfa, MuPDF ile **%98.9** uyum) | `0.41%` (4/965 sayfa) | `0.21%` (2/967 sayfa) | Xpdf `0.00%`, hayro `0.21%`, Poppler `1.54%` (15/973 sayfa) |
| **Uzun kitaplar** (12 &times; 100 sayfa = 1.200 sayfa, yalnızca çalışma) | `27.7 s` (berabere) | `27.8 s` | `28.1 s` | hayro `39.8 s`, Poppler `50.3 s`, Xpdf `57.9 s` |
| **Karışık dosyalar, yalnızca çalışma** (40 dosya &le;8 s., başlatma hariç) | `11.7 s` (`1.13x` MuPDF, `1.04x` PDFium) | `11.0 s` | **`10.7 s`** | hayro `13.3 s`, Xpdf `17.7 s`, Poppler `19.8 s` |
| **Karışık dosyalar, dosya başına 1 başlatma** (40 dosya &le;8 s., başlatma dahil) | `12.0 s` (`1.13x` MuPDF, `0.82x` PDFium) | **`11.2 s`** | `13.4 s` | hayro `13.4 s`, Xpdf `19.2 s`, Poppler `21.7 s` |
| **Başlatma** (boş sayfa / gömülmemiş yazı tipi taraması) | `5 ms` / `9 ms` | `5 ms` / `13 ms` | **`3 ms`** / `94 ms` | hayro `4 ms` / **`4 ms`**, Poppler `21 ms` / `48 ms`, Xpdf `37 ms` / `38 ms` |
| **Çok iş parçacıklı** (8 iş parçacığı, 300 sayfa, 3 çalıştırma medyanı, yalnızca CLI) | **`3.7 s`** (MuPDF CLI'dan **~2.5&times; daha hızlı**) | `9.0 s` | Tek iş parçacıklı | 1 iş parçacığı `9.6 s` vs MuPDF CLI `13.0 s` (MuPDF kütüphane çağırıcıları sayfaları doğrudan paralelleştirebilir) |
| **Bozuk PDF'ler** (5.000 rastgele bozulmuş dosya) | **`0` çökme / `0` donma** (`4,330` açıldı, `670` reddedildi) | `0` çökme (`2,919` açıldı) | `0` çökme (`2,892` açıldı, `1` &gt;15 s) | Poppler `1` çökme (`2` &gt;15 s), hayro `986` çökme. Yalnızca RuPDF'in açtığı 260 dosyanın %37'si uyarıyla boş çizildi |
| **Kötü niyetli DoS tepe çizim RAM'i** (16 saldırı dosyası) | **`532 MB`** | — | `5.1 GB` | Tipik 40 dosya RAM tüketimi RuPDF `31 MB`, MuPDF/PDFium `24 MB` ve Xpdf `20 MB` |
| **Redaksiyon kapsamı** (39 gizleme noktası, varsayılan mod) | **`36 / 39`** temizlendi *(`--scrub-attachments` olmadan)* | — | — | PyMuPDF varsayılan `19 / 39`, ek `25 / 39`. `beta.2` sürümü `/AF` temizliğini düzeltir ve kayıt sonrası doğrulama ekler |
| **İmza tahrifatı** (16 sahte/değiştirilmiş saldırı) | **`16 / 16`** yakalandı | — | — | `pyHanko 0.38.2` (`21/21` geçerli + tahrif edilmiş) ile aynı |

---

<a id="download"></a><a id="install"></a>

## 📥 İndirme ve Kurulum

Otomatik GitHub Actions derlemeleri ([`release.yml`](../../.github/workflows/release.yml)), temiz Debian 12, Node 22, JVM 17 ve Python tüketici duman testlerinden geçirilen doğrulanmış **`v0.1.0-beta.2`** yapıtlarını ve `SHA256SUMS.txt` dosyasını **[GitHub Releases](https://github.com/abelokoj/RuPDF/releases/tag/v0.1.0-beta.2)** üzerinde yayınlar:

| Platform / Hedef | Paket Biçimleri (`v0.1.0-beta.2`) | Notlar |
|---|---|---|
| **Windows** (`x64`, `x86`, `arm64`) | CLI `.msi` ve `.zip`, özel `RuPDF-Viewer-*.msi`/`.zip`, paylaşımlı `rupdf-c-sdk-*.zip` ve statik `rupdf-c-static-*.zip` | Gömülü `VERSIONINFO` ve sürüm tarihleriyle çok çağrılı `rupdf.exe` + `rupdf-raster.cmd` ara katmanı + `rupdf-mcp.exe`. Winget ve Scoop şablonları dahil |
| **macOS** (`arm64`, `x86_64`, `Universal2`) | CLI `.tar.gz`, `RuPDF-Viewer-*.dmg`, paylaşımlı ve statik C/C++ SDK `.tar.gz` | Yerel Apple Silicon, Intel ve Universal2 derlemeleri. `packaging/homebrew/` altında Homebrew formula ve cask şablonları bulunur |
| **Linux** (`x86_64`, `aarch64`, statik `musl`, `i686`, `armv7`) | CLI ve özel `rupdf-viewer` `.tar.gz`, `.deb`, `.rpm`, paylaşımlı ve statik C/C++ SDK `.tar.gz` | Masaüstü derlemeleri `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10) hedefler ve yanında sıfır bağımlılıklı statik `musl` derlemeleri sunulur. AppImage ve Flatpak şablonları dahil |
| **Apple iOS ve macOS SDK** | `rupdf-v0.1.0-beta.2-apple-xcframework.zip` | SwiftPM paketi (iOS, Simulator, macOS için `Package.swift`, `RuPDF.xcframework`, `opt-level = "s"`), Swift sarmalayıcı ve SwiftUI örneği |
| **Android SDK** (API 24+) | `rupdf-v0.1.0-beta.2-android.aar` | Tüm 4 ABI'yi paketler (`arm64-v8a`, `armeabi-v7a`, `x86_64`, `x86`, `opt-level = "s"`) + sıfır kopyalı `AndroidDrawDevice` + Jetpack Compose örneği |
| **Dil Paketleri** | Python `pyrupdf` `cp39-abi3` wheel + temiz sdist, `.NET 8` çoklu RID `RuPDF.0.1.0.nupkg`, Java `rupdf-java-0.1.0.jar` (gömülü yerel kütüphaneleri otomatik çıkarır) + `-sources.jar`, `rupdf-wasm-*.tar.gz` | Linux/macOS/Windows için önceden derlenmiş. Her indirmeyi `SHA256SUMS.txt` ile doğrulayın |

### Rust (Cargo, Edition 2024, MSRV 1.93)

Beta sürecinde crate'ler henüz crates.io üzerinde yayınlanmadığı için şimdilik sabitlenmiş Git sürüm etiketine bağlanın:

```toml
[dependencies]
# Tam motor (varsayılan özellikler: pdf, ebooks, office, ocr, barcode, js, sevenz)
rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }

# Minimal yalnızca-PDF derlemesi (eklemeli özellikler, ihtiyaç duymadıklarınızı çıkarın):
# rupdf = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2", default-features = false, features = ["pdf"] }

# Yalın yalnızca-Office kardeş crate (JS, OCR veya barkod bağımlılığı olmadan):
# ruoffice = { git = "https://github.com/abelokoj/RuPDF", tag = "v0.1.0-beta.2" }
```

Çapraz derleme bayrakları, Android `cargo-ndk` derlemeleri ve `packaging/` altındaki paket yöneticisi şablonları için tam [Kurulum Kılavuzu](../getting-started/installation.md) sayfasına bakın.

---

<a id="the-tour"></a>

## 🧭 Özellik turu

### 📄 Görüntüleme, Düzenleme ve Standartlar

- **Güvenli Rust ile C/C++ sınıfında görüntüleme.** Sabit noktalı DDA tarama çizgisi adımlaması, kilitsiz `OnceLock` yazı tipi başına kontur önbelleği, 2.048 yuvalı L1 glif önbelleği ve doğrudan tam sayfa akışı (`PdfDocument::interpret_into`) çizimi hızlı tutar. Hat, 8-bit/16-bit RGB, Gray, CMYK, ICC yazılım provası (soft-proofing), üst baskı, yumuşak maskeler ve OpenType SVG/COLR renkli glifleri destekler.
- **Anlık görüntü geçmişiyle değişmez PDF düzenleme.** Değişmez anlık görüntüler aracılığıyla oluşturma, birleştirme, çift yönlü harmanlama, bölme, kırpma, posterleştirme, doğrusallaştırma (`clean -l`), yazı tipi alt kümeleme ve düzleştirme (`bake`) işlemlerini yürütün. AcroForm bileşenlerini düzenleyin, CSV/JSON'dan toplu doldurun (`multifill`), FDF/XFDF aktarın ve kaldırılabilir etiketli damgalar, filigranlar, üstbilgi/altbilgi ile Bates numaraları uygulayın.
- **Standartlar, e-faturalar ve kriptografik imzalama.** PDF/A (`1b`–`4f`), PDF/UA (`1`/`2`) ve PDF/X (`1a`/`3`/`4`) için doğrulama ve dönüştürme yapın, ayrıca Factur-X, ZUGFeRD veya XRechnung XML faturaları ile `/Collection` portföyleri gömün. SHA-256 PAdES (`B-B`/`B-T`/`B-LT`/`B-LTA`), Ed25519, RFC 3161 TSA, OCSP/CRL LTV, DocMDP ve ISO/TS 32004 `/MAC` imzalarını uygulayın veya doğrulayın.

### 🔄 Evrensel Dönüştürme, Office ve EPS

- **29+ girdi biçiminden 35+ çıktıya.** Sabit yerleşimli, akışkan, arşiv, görsel ve Office biçimlerini tek bir `Document` API'si arkasında açın. PDF, EPS, SVG, PNG, JPEG, JP2, çok sayfalı TIFF, PSD, PWG/URF/PCL/PCLm/PostScript, Markdown, HTML/XHTML, CSV, DOCX/ODT, XLSX/ODS, PPTX veya EPUB olarak dışa aktarın, ya da `rupdf convert --preset <archive|print|web|rag|editable>` ile hedefe yönelik varsayılanları seçin.
- **Sınırlı Saf Rust EPS okuma ve yazma.** `DocumentFormat::Eps`, sınırlı bir PostScript grafik alt kümesiyle (`copy` ile adım ve derinlik sınırlı akış kontrolü, desteklenmeyen herhangi bir operatörü adlandırarak) ASCII `%!PS-Adobe-` EPSF ve ikili DOS EPS üstbilgilerini çözer. `OutputFormat::Eps` ise kesin `%%BoundingBox` ve `%%HiResBoundingBox` değerleriyle temiz `%!PS-Adobe-3.0 EPSF-3.0` çıktısı üretir.
- **Yalın `ruoffice` crate'i, HTML `Story` ve Mustache şablonları.** Yalnızca JS, OCR veya barkod bağımlılığı olmadan DOCX/XLSX/PPTX/ODT/ODS/ODP/HWPX ya da eski Office gerektiğinde `ruoffice`'e bağlanın. `Story` ile HTML5/CSS/Taffy'den sayfalandırılmış PDF'ler oluşturun veya `rupdf template` ile Mustache HTML ve Word `.docx` şablonlarını doldurun.

### 🔍 Metin Çıkarma, OCR ve Barkodlar

- **Seçilebilir sıralamalı yapısal metin.** `ReadingOrder::Automatic`, `Layout`, `Tags` veya ham içerik akışı sırasıyla (`--order <auto|stream|layout|visual|tags>`) anlamsal metin, stiller ve hassas karakter dörtgenlerini çıkarın. `0.1.0-beta.2` sürümü boşluk-ve-nokta glif koruması, harf aralığı izleme, taban çizgisi satır birleştirme ve sayfa başına düz metin sıralaması ekler.
- **Tablolar, RAG parçaları ve belge zekâsı.** 5 stratejili puanlı tablo çıkarma (`Auto`, `Lattice`, `Stream`, `Grid`, `Hybrid`) ve başlık bağlamlı RAG parçalama (`rupdf chunks` artı `tsv`, `hocr`, `alto`, `exact-html`) çalıştırın. Kalıcı trigram veya OCR-duyarlı bulanık arama (`rupdf grep`) ile yerleşim, grafikten-tabloya, anahtar-değer ve MathML çıkarma (`rupdf intel`) ekleyin.
- **Çevrimdışı Saf Rust OCR ve 21 barkod standardı.** Otomatik indirme yapmadan yerel `.rten` (`ocrs`/`rten`) veya Safetensors sinir ağı ağırlıklarını kullanarak taranmış sayfaları ya da yalnızca görsel içeren bölgeleri aranabilir `ocr.pdf` dosyalarına dönüştürün. Eğik veya gürültülü taramalar için otomatik eğiklik düzeltme ve gürültü temizleme yedekleriyle 21 ISO/IEC ve SMPTE 1B/2B barkod standardının tamamını kodlayın veya çözün.

### 🖥️ Masaüstü Görüntüleyici, WebViewer ve MCP

- **Yerel GPU masaüstü görüntüleyici (`rupdf-viewer`).** Bu çapraz platform `wgpu`, `winit` ve `AccessKit` çok sekmeli görüntüleyici, sınırlı LRU karo önbelleği, fotoğraf koruyan koyu mod, çift tonlu renklendirme ve Gece Işığı sunar. Ayrıca SyncTeX ileri/geri arama, aşamalı HTTPS aralık yüklemesi, etkileşimli yazdırma seçenekleri (`PrintOptions`), açıklamalar, AcroForms ve özelleştirilebilir JSON kısayol haritaları ekler.
- **Çerçevesiz tarayıcı WebViewer (`apps/webviewer/`).** `@rupdf/wasm` ve Web Worker `RenderPool` ile çalışan, sürükle-bırak, küçük resimler, yakınlaştırma, arama vurguları, metin kopyalama, PNG dışa aktarma ve üstveri/içindekiler çekmecelerine sahip tak-çalıştır koyu/açık tarayıcı görüntüleyici.
- **İzole MCP sunucusu (`rupdf-mcp`) ve çok çağrılı CLI (`rupdf`).** Sıkı biçimde kanonikleştirilmiş `AllowedRoot` kum havuzları içinde JSON-RPC 2.0 stdio üzerinden 11 belge aracı sunun. `rupdf raster` ve izole `rupdf run` JS betik çalıştırma dahil 43 alt komutlu çok çağrılı `rupdf` ikilisiyle iş akışlarını otomatikleştirin.

<a id="security-and-safety"></a>

### 🔒 Güvenlik ve Emniyet

Güvenilmeyen belgeler çalışma alanının her katmanında düşmanca girdi olarak ele alınır.

- **Derleme zamanı güvenliği ve sıfır C/C++ motor politikası.** Tüm 20 çalışma alanı crate'i `#![forbid(unsafe_code)]` ve `#![forbid(unsafe_op_in_unsafe_fn)]` kurallarını uygular. `cargo deny` ise çekirdek motor, CLI, MCP ve WebAssembly hedeflerinde `cc`, `cmake` ve `bindgen` kullanımını yasaklar.
- **Katı kaynak sınırları, zaman aşımları ve sıkı uyarılar.** `Limits` ve `CancelToken`, çözülmüş akışları, bellek ayırma öncesi görüntü boyutlarını ve sıkıştırma oranlarını, yorumlama zamanı Form XObject genişlemelerini, görüntüleme olaylarını, karakter sayılarını, özyineleme derinliğini ve JS yürütmesini sınırlar. CLI ayrıca işbirlikçi iptal için küresel `--timeout <secs>` gözcüsü ve boş veya bozuk sayfalar, boş `.xlsx` çıktıları, süresi dolmuş imza sertifikaları ve desteklenmeyen kod çözücülerin (AVIF gibi) sessizce geçmemesi için `--strict-warnings` ekler.
- **Gerçek redaksiyon ve güvenli şifreleme varsayılanları.** `rupdf redact` içerik akışlarını yeniden yazar, raster piksellerini temizler ve düz ya da kıvrık tırnaklarla tireleri normalleştirir. `uninspected_attachments` konusunda uyarır (belge ve sayfa `/AF` dosyaları dahil) ve `--scrub-attachments` ile ek bağlantılarını ve alttaki `/EF` akışlarını temizler. Zorunlu kayıt sonrası yeniden açma taraması, redakte edilen herhangi bir terim kalırsa çıktıyı siler ve çıkış kodu `3` ile sonlanır. `rupdf clean` komutuna `-E` olmadan `-U` veya `-O` verildiğinde varsayılan olarak güvenli `aes-256` seçilir (`aes-256-gcm`, sınırlı üçüncü taraf görüntüleyici desteğine sahip deneysel bir ISO/TS 32003 uzantısı olarak belgelenmiştir).
- **Sürekli fuzzing, dayanıklılık testleri ve güvenlik açığı bildirimi.** `fuzz/fuzz_targets/` altında 13 libFuzzer hedefi, 2.500 yinelemeli CI fuzz-smoke kapısı, 1.000 belgelik soak kapısı ve 5.000 rastgele bozulmuş PDF'te `0` çökme. Tam [Güvenlik ve Emniyet Modeli](../reference/security-and-safety.md) belgesini okuyun veya güvenlik açıklarını [`SECURITY.md`](../../SECURITY.md) üzerinden gizlice bildirin.

<details>
<summary><b>Sayılarla görmek isterseniz, 20 çalışma alanı crate'i</b></summary>

<br>

Yirmi adet `#![forbid(unsafe_code)]` Saf Rust crate'i (Edition 2024, MSRV 1.93) tek bir temiz ve denetlenebilir çalışma alanı oluşturur:

| Crate | Sorumluluk |
|---|---|
| `crates/rupdf` | 7 eklemeli Cargo özelliğine sahip birleşik `Send + Sync` çok biçimli cephe (`Document`, `Page`, `RenderConfig`, `ConversionPreset`, yazıcılar, karşılaştırma, doğrulama, yeniden akış) |
| `crates/ruoffice` | JS, OCR veya barkod bağımlılığı olmadan yalın Saf Rust Office cephesi (`OfficeDocument`, `OfficePage`, şablonlar, isteğe bağlı `pdf-export`) |
| `crates/core` | Geometri (`Point`, `Rect`, `IntRect`, `Quad`, `Matrix`), `Path`, `Limits`, `CancelToken`, `Diagnostics`, `DocumentFormat` (29+), arşivler (`ZIP`/`TAR`/`RAR`/`7z`/`CFB`) |
| `crates/codec` | Akış filtreleri (Flate/Zopfli, Brotli, LZW, ASCII85/Hex, RunLength, CCITT G3/G4, JBIG2, öngörücüler), 15+ görüntü kod çözücü, Saf Rust AES/RC4/SHA/RSA/ECDSA/Ed25519/CMS |
| `crates/color` | ICC v2/v4 profil yönetimi, Device/Calibrated/Lab/Indexed/Separation/DeviceN renk uzayları, yazılım provası, üst baskı |
| `crates/font` | OpenType/TrueType/CFF/Type 1 ayrıştırma, HarfRust şekillendirme, Adobe CJK CMap'ler, yazı tipi alt kümeleme, renkli glifler (`COLR`/`SVG`/`CBDT`), `FontLibrary` |
| `crates/js` | Adım, bellek ve özyineleme bütçeli ölçülü ve izole JavaScript çalışma zamanı (`boa_engine`) |
| `crates/display` | Biçimden bağımsız `Device` protokolü, `DisplayList` kaydı/tekrarı, `PagedDocument`, `Layout`, `OutlineItem`, `Link`, `MetadataKey` |
| `crates/pdf` | Bağımsız PDF 1.0–2.0 ayrıştırıcı, XRef onarımı, değişmez `Edit`/`History`, yorumlayıcı, AcroForms, redaksiyon, PAdES imzalama, PDF/A, PDF/UA, PDF/X, `PdfWriter` |
| `crates/reflow` | HTML5/CSS/Taffy `Story` ve `Book` sayfalandırma, e-kitaplar (EPUB/MOBI/FB2/CHM/RTF/MD/TXT), Office paketleri, sabit biçimler (XPS/SVG/EPS/DjVu/OFD/CBZ/Image), şablonlar, XFA |
| `crates/render` | Kesin alan kapsama yazılımsal rasterleştirici, `Pixmap`, şeritli akış, yoğun glif/kontur önbelleği, karo bölme |
| `crates/stext` | Yapısal metin çıkarma (`TextPage`), okuma sırası yeniden oluşturma, 5 stratejili puanlı tablolar, tam/regex/bulanık arama, trigram `SearchIndex`, MathML |
| `crates/output` | 34 PDF dışı yazıcı (raster, çok sayfalı TIFF, PWG/URF/PCL/PCLm/PS/EPS, SVG, HTML/XHTML, Markdown, CSV, JSON/XML, DOCX/ODT/XLSX/ODS/PPTX/EPUB) + RAG/hOCR/ALTO/TSV |
| `crates/barcode` | Radon eğiklik düzeltme ve medyan gürültü giderme yedekleriyle 21 1B/2B barkod standardı için Saf Rust kodlayıcı ve çözücü |
| `crates/ocr` | Saf Rust seçici OCR (`ocrs`/`rten` + Safetensors), eğiklik düzeltme/ikileştirme, `ocr.*` çıktıları ve yerleşim/grafik/KV belge zekâsı |
| `crates/cli` | 43 alt komutlu çok çağrılı `rupdf` CLI (`rupdf raster` ve `rupdf run` JS barındırıcısı dahil) artı bağımsız `rupdf-raster` ikilisi |
| `crates/viewer` | Sekmeler, koyu mod, SyncTeX, HTTPS akışı ve yazdırma iletişim kutusuna sahip çapraz platform GPU masaüstü görüntüleyici (`wgpu` + `winit` + `AccessKit`) |
| `crates/mcp` | `AllowedRoot` kum havuzunda 11 araç sunan Model Context Protocol (MCP) JSON-RPC 2.0 stdio sunucusu |
| `crates/parity` | Farklılık paritesi düzeneği, 1.017 PDF'lik saha derlemi çalıştırıcısı, `verapdf-accuracy`, `qpdf --check-linearization`, fuzz-smoke, soak ve CI kıyaslamaları |
| `crates/xtask` | Çalışma alanı doğrulaması, harici test derlemi indirme ve otomasyon görevleri |

</details>

---

<a id="cli-and-sdks"></a>

## 💻 CLI ve SDK'lar

### CLI (`rupdf` ve `rupdf raster`)

```bash
# Üstverileri inceleyin ve 1-3. sayfaları 150 DPI ile görüntüleyin
rupdf info report.pdf
rupdf draw -r 150 -o page-%03d.png report.pdf 1-3

# Tek bayraklı ön ayarlarla (archive | print | web | rag | editable) veya EPS'ye/EPS'den dönüştürün
rupdf convert --preset archive -o archive.pdf report.docx
rupdf convert -F eps -o chart.eps report.pdf 1

# İşbirlikçi zaman aşımı ve sıkı uyarılarla akış sırasında sunucu-güvenli metin çıkarma
rupdf --timeout 15 --strict-warnings draw -F txt --order stream -o out.txt untrusted.pdf

# Kalıcı PII redaksiyonu + gömülü ekleri temizleme (0 eşleşme veya incelenmemiş dosyada kod 3 döner)
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf

# Çok çağrılı `rupdf raster` ile şeritli 600-DPI yazıcı rasterleştirme
rupdf raster -r 600 -M 16M -F pwg -o spool.pwg brochure.pdf 1-4
```

### Rust (`rupdf` ve `ruoffice`)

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

RuPDF'in resmi Python paketi **`pyrupdf`** adındadır (PyPI üzerindeki ilişkisiz bir projeye ait olan `rupdf` değildir). GitHub Releases üzerinden bir sürüm wheel paketi kurun (veya PyPI yayını açıldığında `pip install pyrupdf` kullanın):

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
<summary><b>Tüm 6 dil bağlaması ve WebViewer hızlı başvuru tablosu</b></summary>

<br>

| Ekosistem | Yol ve Paket | Hızlı Derleme / Kurulum | Kılavuz |
|---|---|---|---|
| **Python 3.9+** | `bindings/python` (`pyrupdf`, GIL serbest bırakan `abi3-py39`) | `pip install pyrupdf-*.whl` veya `cd bindings/python && maturin develop --release` | [Python Başvurusu](../reference/python.md) |
| **WASM / TypeScript** | `bindings/wasm` (`@rupdf/wasm`, Web Worker `RenderPool`) | `cd bindings/wasm && npm install && npm run build:wasm && npm run build:ts` | [WASM ve TS Başvurusu](../reference/wasm-typescript.md) |
| **Tarayıcı WebViewer** | `apps/webviewer/` (çerçevesiz başlangıç görüntüleyici) | `cd apps/webviewer && npm install && npm start` | [WASM ve TS Başvurusu](../reference/wasm-typescript.md) |
| **Apple iOS ve macOS** | `bindings/ios` (`RuPDF.xcframework`, SwiftPM + SwiftUI örneği) | Açılan `rupdf-*-apple-xcframework` paketini Swift Package bağımlılığı olarak ekleyin | [Java, Android ve iOS](../reference/java-android.md) |
| **Android ve JVM 17+** | `bindings/java` (`org.rupdf`, `org.rupdf.android` 4-ABI AAR) | `rupdf-*-android.aar` dosyasını `app/libs/` içine bırakın veya `cd bindings/java && ./gradlew test` çalıştırın | [Java, Android ve iOS](../reference/java-android.md) |
| **.NET 8 (C#)** | `bindings/csharp` (`RuPDF.csproj`, Native AOT) | `dotnet add package RuPDF --source ./local-nupkgs` | [C, C++ ve C# Başvurusu](../reference/c-cpp-csharp.md) |
| **C11 / C++20** | `bindings/cpp` (`rupdf.h`, yalnızca başlık `rupdf.hpp`) | `cmake -S bindings/cpp -B bindings/cpp/build && cmake --build bindings/cpp/build` | [C, C++ ve C# Başvurusu](../reference/c-cpp-csharp.md) |

</details>

---

<a id="faq"></a>

## ❓ Sıkça Sorulan Sorular (SSS)

<details>
<summary><b>RuPDF herhangi bir C veya C++ kütüphanesine bağlanır mı?</b></summary>
<br>
Çekirdek motor, CLI, MCP sunucusu veya WebAssembly derlemelerinin hiçbir yerinde C ya da C++ kütüphanesi derlenmez veya bağlanmaz. Her gönderimde CI, masaüstü ve <code>wasm32-unknown-unknown</code> hedeflerinde <code>cmake</code>, <code>bindgen</code> ve <code>cc</code> kullanımını yasaklayan <code>deny.toml</code> politikasıyla <code>cargo deny</code> çalıştırır ve yalnızca <code>rupdf-viewer</code> içindeki Linux Wayland pencereleme için tek bir kapsamlı istisnaya izin verir.
</details>

<details>
<summary><b>Cargo özellikleri veya <code>ruoffice</code> ile bağımlılıkları azaltabilir miyim?</b></summary>
<br>
Evet. Üst düzey <code>rupdf</code> crate'i yedi eklemeli özellik bayrağı (<code>pdf</code>, <code>ebooks</code>, <code>office</code>, <code>ocr</code>, <code>barcode</code>, <code>js</code>, <code>sevenz</code>) sunar ve bunların tümü varsayılan olarak etkin olup CI'da <code>--no-default-features</code> ile doğrulanır. JS, OCR veya barkod olmadan yalnızca Office belgelerine ve şablonlara ihtiyacınız varsa doğrudan yalın <code>ruoffice</code> crate'ine (isteğe bağlı <code>pdf-export</code> ile) bağlanın. Bu crate DOCX, XLSX, PPTX, ODT, ODS, ODP, HWPX ve eski DOC/XLS/PPT biçimlerini kapsar.
</details>

<details>
<summary><b>RuPDF, MuPDF, PDFium ve Poppler ile nasıl kıyaslanır?</b></summary>
<br>
572 GovDocs1 ve SafeDocs web PDF'i (1.031 sayfa) üzerinde RuPDF <code>0.21%</code> bağımsız görsel sapma oranına ve MuPDF ile <code>98.9%</code> uyuma ulaştı. Bu sonuç PDFium ve hayro ile eşitlenirken MuPDF 1.28.7 (<code>0.41%</code>) ve Poppler'ı (<code>1.54%</code>) geride bırakır. 12 &times; 100 sayfalık kitaplarda (yalnızca çalışma) RuPDF, MuPDF ve PDFium ile berabere kaldı (<code>27.7 s</code> vs <code>27.8 s</code> ve <code>28.1 s</code>). 40 karışık dosyada yalnızca çalışma süresinde MuPDF ve PDFium hafifçe öndeyken (<code>11.0 s</code> ve <code>10.7 s</code> vs RuPDF <code>11.7 s</code>), dosya başına sürede RuPDF PDFium'un önüne geçti (<code>12.0 s</code> vs <code>13.4 s</code>). 8 iş parçacığında RuPDF, MuPDF CLI'dan ~2.5&times; daha hızlı çalıştı (<code>3.7 s</code> vs <code>9.0 s</code>, yalnızca CLI) ve 5.000 bozuk PDF'te <code>0</code> çökme kaydetti. Tüm veriler ve uyarılar için <a href="../benchmarks/index.md">Kıyaslamalar ve Doğrulama</a> sayfasına bakın.
</details>

<details>
<summary><b>RuPDF'in PDF/A doğrulayıcısı hukuken bağlayıcı arşiv sertifikasyonu için tek başına yeterli mi?</b></summary>
<br>
Bugün tek başına yeterli değildir. RuPDF yapısal sözdiziminin yanı sıra XMP özellik değer türleri ve RDF kapsayıcı türleri dahil PDF/A (<code>1b</code>, <code>1a</code>, <code>2b</code>, <code>2u</code>, <code>2a</code>, <code>3b</code>, <code>4</code>, <code>4e</code>, <code>4f</code>) ve PDF/UA kurallarını doğrular. CI, doğruluğu tam açık <code>veraPDF</code> derlemi üzerinde sürekli izler. Sorunsuzsa <i>"no issues detected by RuPDF's built-in checks"</i> bildirir. Hukuken bağlayıcı arşiv uyumluluğu için RuPDF'in yanında harici <a href="https://verapdf.org/"><code>veraPDF</code></a> çalıştırın.
</details>

<details>
<summary><b>RuPDF, sunucuları kötü niyetli PDF'lerden ve eksik redaksiyonlardan nasıl korur?</b></summary>
<br>
20 çalışma alanı crate'inin tamamı <code>unsafe</code> kodu yasaklar ve <code>Limits</code> ile işbirlikçi <code>CancelToken</code> bütçelerini uygular. Bunlar, bellek ayırma öncesi görüntü piksel ve sıkıştırma oranlarını, yorumlama zamanı Form XObject'leri, görüntüleme olaylarını ve sayfa başına karakterleri sınırlar, yanında CLI <code>--timeout &lt;secs&gt;</code> ve <code>--strict-warnings</code> yer alır. 16 kötü niyetli DoS dosyasında RuPDF çizim belleğinde en fazla <code>532 MB</code> tüketti (PDFium'da <code>5.1 GB</code>). Gizlilik iş akışlarında <code>rupdf redact</code> varsayılan modda <code>36/39</code> gizleme noktasını temizledi, <code>--scrub-attachments</code> ile <code>/AF</code> ve <code>/EF</code> eklerini kaldırır ve zorunlu kayıt sonrası yeniden açma taraması yapar. Redakte edilen bir terim kalırsa, sıfır eşleşme olursa veya incelenmemiş ek kalırsa çıkış kodu <code>3</code> döndürür.
</details>

<details>
<summary><b>Hangi platformlar ve dil bağlamaları için önceden derlenmiş ikililer sunuluyor?</b></summary>
<br>
Her GitHub Release, Windows (<code>x64</code>, <code>x86</code>, <code>arm64</code>), macOS (<code>arm64</code>, <code>x86_64</code>, <code>Universal2</code>) ve Linux (<code>x86_64</code>/<code>aarch64</code>/<code>i686</code>/<code>armv7</code> için <code>glibc 2.35+</code> artı statik <code>musl</code>) için önceden derlenmiş CLI, MCP ve Viewer arşivleri ile yükleyicileri sunar. Sürümler ayrıca paylaşımlı ve statik C/C++ SDK'ları, Python <code>pyrupdf</code> <code>cp39-abi3</code> wheel'ları, 4-ABI Android AAR ve Apple iOS/macOS <code>RuPDF.xcframework</code> Swift Paketini içerir. Çoklu RID .NET 8 NuGet paketi, gömülü JNI yerellerini otomatik çıkaran Java JAR ve web/bundler/Node için <code>@rupdf/wasm</code> tar arşivi matrisi tamamlar.
</details>

<details>
<summary><b>RuPDF nasıl lisanslanmıştır?</b></summary>
<br>
RuPDF, birlikte gelen URW Base 35 yazı tipleriyle (standart PostScript/PDF gömme istisnasını taşır) uyumlu olarak <b>GNU Affero General Public License v3.0 or later (<code>AGPL-3.0-or-later</code>)</b> ile lisanslanmıştır. Tüm üçüncü taraf Rust bağımlılıkları <code>deny.toml</code> içindeki açık SPDX izin listesine göre doğrulanır ve <a href="../../THIRD_PARTY_NOTICES.md"><code>THIRD_PARTY_NOTICES.md</code></a> dosyasında belgelenir.
</details>

---

<a id="build-it-yourself"></a>

## ⚙️ Kendiniz derleyin

Rust `1.93+` gerektirir ([`rust-toolchain.toml`](../../rust-toolchain.toml) içinde `stable` kanalı, Edition 2024). Rust kütüphaneleri, CLI, MCP sunucusu veya WebAssembly derlemeleri için C ya da C++ derleyicisi gerekmez. Linux masaüstünde `rupdf-viewer` derlerken sistem pencereleme başlıklarını kurun (`pkg-config libgtk-3-dev libxkbcommon-dev libwayland-dev libx11-dev libxcursor-dev libxi-dev libxrandr-dev`).

```bash
# Çok çağrılı CLI, GPU masaüstü görüntüleyici veya izole MCP sunucusunu kurun
cargo install --path crates/cli
cargo install --path crates/viewer
cargo install --path crates/mcp
```

```bash
# Tam çalışma alanı doğrulaması: biçimlendirme, clippy (-D warnings), testler, lisans/politika kontrolleri ve belgeler
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

<details>
<summary><b>Proje yerleşimi</b></summary>

<br>

```text
RuPDF/
├── .cargo/                     # Cargo yapılandırması ve takma adlar
├── .github/
│   └── workflows/              # CI, GitHub Pages belgeleri, wild-corpus (1.017 PDF), fuzz ve sürüm hatları
├── apps/
│   └── webviewer/              # Çerçevesiz etkileşimli tarayıcı WebViewer (@rupdf/wasm + RenderPool)
├── assets/                     # Folded-Forge R marka logosu SVG ve kimlik kartı
├── bindings/
│   ├── cpp/                    # C11 ABI (`rupdf_c`) + yalnızca başlık C++20 RAII sarmalayıcı (`rupdf.hpp`)
│   ├── csharp/                 # NativeAOT hazır .NET 8 C# bağlaması (`RuPDF.csproj`)
│   ├── ios/                    # SwiftPM paketi (`Package.swift`), Swift sarmalayıcı ve SwiftUI örneği
│   ├── java/                   # JVM 17+ JNI bağlaması, 4-ABI Android AAR ve Jetpack Compose örneği
│   ├── python/                 # Saf Rust `abi3-py39` PyO3 wheel (`pyrupdf`)
│   └── wasm/                   # WebAssembly + TypeScript SDK (`@rupdf/wasm`) ve Web Worker `RenderPool`
├── crates/                     # 20 adet `#![forbid(unsafe_code)]` Saf Rust çalışma alanı crate'i
│   ├── barcode/                # 21 Saf Rust 1B/2B barkod kodlayıcı/çözücü + eğiklik/gürültü giderme
│   ├── cli/                    # 43 alt komutlu çok çağrılı `rupdf` CLI + `rupdf-raster`
│   ├── codec/                  # Akış filtreleri, 15+ görüntü kodlayıcı ve Saf Rust kriptografi
│   ├── color/                  # ICC v2/v4 renk yönetimi, CMYK/spot ayrımları ve üst baskı
│   ├── core/                   # Geometri, sınırlar, iptal, arşivler ve 29+ biçim tespiti
│   ├── display/                # Biçimden bağımsız `Device`, `DisplayList`, `PagedDocument`
│   ├── font/                   # OpenType/CFF/Type 1, HarfRust şekillendirme, Adobe CMap'ler ve alt kümeleme
│   ├── js/                     # Ölçülü ve izole JavaScript motoru (`boa_engine`)
│   ├── mcp/                    # İzole Model Context Protocol JSON-RPC 2.0 sunucusu (11 araç)
│   ├── ocr/                    # Saf Rust `ocrs`/`rten` ve Safetensors OCR + yerleşim/grafik/KV zekâsı
│   ├── output/                 # 34 PDF dışı yazıcı (raster, TIFF, yazdırma, EPS, SVG, Office, RAG)
│   ├── parity/                 # Farklılık paritesi, wild-corpus, veraPDF ve doğrusallaştırma kapıları
│   ├── pdf/                    # Bağımsız PDF 1.0-2.0 motoru, düzenleyici, redaksiyon, imzalama, PDF/A/UA/X
│   ├── reflow/                 # HTML5/CSS/Taffy `Story`, e-kitaplar, Office, XPS/SVG/EPS/DjVu/OFD, XFA
│   ├── render/                 # Kesin kapsama alanlı yazılım rasterleştirici, `Pixmap`, şeritler ve karolar
│   ├── ruoffice/               # Yalın Saf Rust Office cephesi (`OfficeDocument`, şablonlar, PDF dışa aktarma)
│   ├── rupdf/                  # 7 modüler Cargo özellikli birleşik `Send + Sync` çatı cephesi
│   ├── stext/                  # Yapısal metin, okuma sırası, 5 stratejili tablolar, trigram/bulanık arama
│   ├── viewer/                 # Çapraz platform `wgpu` + `winit` + `AccessKit` masaüstü görüntüleyici
│   └── xtask/                  # Çalışma alanı doğrulaması ve harici derlem otomasyonu
├── docs/
│   ├── images/                 # Uyarlanabilir koyu/açık Folded-Forge SVG ana sayfa afişleri
│   └── ...                     # 25 sayfalık GitHub Pages / Material for MkDocs portalı ve yerelleştirilmiş README'ler
├── fuzz/                       # 13 izole libFuzzer düzeneği
├── packaging/                  # Windows WiX MSI, macOS Info.plist, Linux RPM/AppImage/Flatpak, Homebrew, Winget, Scoop
├── parity/                     # Sabitlenmiş SHA-256 harici parite derlemi bildirimi ve örnekleri
├── tools/                      # Farklılık kahini (oracle) yardımcıları
├── .readthedocs.yaml           # İsteğe bağlı Read the Docs v2 ayna yapılandırması
├── Cargo.toml                  # 20 crate'lik çalışma alanı bildirimi ve forbid(unsafe_code) kuralları
├── CONTRIBUTING.md             # Bağımsız uygulama kuralları ve PR kontrol listesi
├── LICENSE                     # GNU Affero General Public License v3.0 or later
├── SECURITY.md                 # Güvenlik açığı bildirim politikası ve desteklenen sürümler
├── THIRD_PARTY_NOTICES.md      # Tam bağımlılık, yazı tipi, CMap ve glif listesi atıfları
├── deny.toml                   # Sıfır C/C++ derleme politikası ve SPDX lisans izin listesi
├── mkdocs.yml                  # Material for MkDocs yapılandırması (https://abelokoj.github.io/RuPDF/)
└── rust-toolchain.toml         # Sabitlenmiş kararlı Rust araç zinciri + rustfmt/clippy bileşenleri
```

</details>

---

<a id="credits"></a>

## 📜 Teşekkürler ve Lisans

RuPDF bağımsız bir uygulamadır. Katkıda bulunanlar kod kopyalamadan açık standartları ve köklü motorları inceler. Tam katkı kuralları [`CONTRIBUTING.md`](../../CONTRIBUTING.md) dosyasında, güvenlik bildirimi [`SECURITY.md`](../../SECURITY.md) dosyasında ve üçüncü taraf crate, yazı tipi, CMap ile glif listesi atıfları [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md) dosyasında yer alır. Tam kullanıcı ve API belge portalı **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** adresinde barındırılır (kaynak [`docs/index.md`](../index.md)).

- Saf Rust OpenType şekillendirme, kontur çözme ve sistem yazı tipi keşfi için **[HarfRust](https://github.com/harfbuzz/harfrust)**, **[read-fonts ve skrifa](https://github.com/googlefonts/fontations)** ve **[fontique](https://github.com/linebender/parley)**.
- HTML5, CSS Flexbox/Grid ve CommonMark yerleşimi için **[html5ever](https://github.com/servo/html5ever)**, **[Taffy](https://github.com/DioxusLabs/taffy)** ve **[comrak](https://github.com/kivikakk/comrak)**.
- Saf Rust çevrimdışı sinir ağı OCR için **[ocrs ve rten](https://github.com/robertknight/ocrs)**, yerel GPU görüntüleme ve işletim sistemi ekran okuyucu erişilebilirliği için **[wgpu](https://github.com/gfx-rs/wgpu)** / **[winit](https://github.com/rust-windowing/winit)** / **[AccessKit](https://github.com/AccessKit/accesskit)**.
- **URW Base 35 Yazı Tipleri** (Font İstisnası ile `AGPL-3.0-or-later`) ve **Adobe CMap Kaynakları ve Glif Listesi** (3-Clause BSD).

**GNU Affero General Public License v3.0 or later (`AGPL-3.0-or-later`)** kapsamında lisanslanmıştır. Tam metin için [`LICENSE`](../../LICENSE) dosyasına bakın.
