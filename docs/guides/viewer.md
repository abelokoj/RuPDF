# Native Desktop Viewer (`rupdf-viewer`)

**`rupdf-viewer`** is RuPDF's cross-platform, 100% pure-Rust desktop document viewer. It builds on **`wgpu`** for GPU presentation, **`winit`** for native windowing and HiDPI, and **`accesskit`** for screen-reader accessibility trees on Windows UIA, macOS NSAccessibility, and Linux AT-SPI.

It opens every format RuPDF supports, including PDF, EPUB, MOBI, Office documents, SVG, comic archives, images, and remote HTTP/HTTPS URLs. A multi-tab interface provides bounded LRU tile caching, smooth zoom and pan, photo-preserving dark mode, interactive annotation, form, and redaction panels, SyncTeX support, and customizable JSON keymaps.

<p align="center">
  <img src="../assets/viewer-preview.svg" alt="RuPDF GPU Desktop Viewer preview displaying a scientific PDF with an embedded vector scatter plot" width="960">
</p>
<p align="center"><em><strong>RuPDF Native GPU Desktop Viewer (<code>rupdf-viewer</code>).</strong> Multi-tab rendering, search, ICC color management, annotations, AcroForms, and redaction.</em></p>

---

## Launching `rupdf-viewer`

```bash
rupdf-viewer [OPTIONS] <document | http(s)://url>[#page] [page]
rupdf-viewer [OPTIONS] --tabs <doc1> <doc2> ...
```

### Command-Line Flags

| Flag | Description |
|---|---|
| `-p <password>` | Password for encrypted PDF documents (redacted from debug logs). |
| `-c <profile.icc>` | Display ICC color profile path (defaults to sRGB). |
| `-r <dpi>` | Initial zoom resolution in DPI (`18`–`1200`, default `72`). |
| `-Z <mode>` | Initial zoom mode: `W`/`fit-width`, `H`/`fit-height`, `Z`/`fit-page`, `actual`/`100%`, or numeric DPI. |
| `-W <pt>` / `-H <pt>` | Reflowable page width and height in points (defaults `420` × `595`). |
| `-S <pt>` | Reflowable base font size in points (default `12`). |
| `-U <style.css>` | User CSS stylesheet for reflowable documents. |
| `-X` | Disable publisher/document CSS styles. |
| `-J` | Disable PDF JavaScript execution. |
| `-A <0..10>` | Anti-aliasing: `0` off, `1..7` bits, `8` full, `9` center-of-pixel, `10` any-part-of-pixel. |
| `-I` | Start in full channel-inversion mode. |
| `-B <RRGGBB>` | Black-end tint color for tint mode (default `#303030`). |
| `-C <RRGGBB>` | White-end tint color (default `#FFFFF0`) and start in tint mode. |
| `-G <gamma>` | Display gamma correction exponent (default `1.0`). |
| `-T` | Start directly in fullscreen presentation mode (honors PDF `/Trans` page transitions). |
| `-Y [factor]` | Explicit UI scaling factor (`0.5..4.0`). Bare `-Y` enables photo-preserving dark mode. |
| `--ui-scale <factor>` | Explicit UI scaling factor (`0.5..4.0`, defaults to native display DPI scale). |
| `--dark-mode`, `--invert-luminance` | Start in photo-preserving dark mode (dark paper, crisp light text/vectors, natural photographs). |
| `--keymap <file.json>` | Load a custom JSON keybinding file. |
| `--tabs <files...>` | Open multiple local paths or HTTP(S) URLs as tabs in one window. |
| `-h` / `--help`, `-V` / `--version` | Display CLI help or version information. |

---

## Core Viewer Features

### Multi-Tab Reading & Bounded Tile Caching
- Open multiple documents simultaneously via `--tabs`, `Ctrl+T`, or `Ctrl+O`, switching with `Ctrl+Tab` / `Ctrl+Shift+Tab` and closing with `Ctrl+W`.
- Visible page regions are rendered asynchronously off the UI thread (`AsyncTileWorker`) into a bounded LRU `TileCache` alongside fast low-resolution page previews and sidebar thumbnails.
- View modes (`v`) cycle single-page, continuous scroll, and two-up spread layouts, with automatic margin cropping (`Ctrl+Shift+M`).

### Color Modes, Dark Mode & Night Light
- **Normal.** Color-managed sRGB or custom display ICC profile (`E` toggles ICC, `e` toggles overprint simulation).
- **Photo-Preserving Dark Mode (`Y` / `--dark-mode`).** Inverts paper and vector/text luminance for low-glare reading while detecting raster photograph regions (`detect_photo_regions`) and keeping photos in natural color.
- **Invert (`I` / `-I`).** Full RGB channel inversion.
- **Dual-Tone Tint (`C` / `-B` / `-C`).** Remaps black to `black_tint` and white to `white_tint` (warm ivory `#FFFFF0` on charcoal `#303030` by default).
- **Night Light (`Ctrl+Shift+N`).** Applies Kelvin color-temperature warmth filtering (`NightLight`).

### Interactive Panels, Forms, Annotations & Redaction
- **Outline (`o`)**, **Thumbnails (`Ctrl+Shift+T`)**, **Layers/OCG (`y`)**, **Search (`/` / `?` / `Ctrl+F`)**, **History (`Ctrl+Shift+H`)**, and **Color Panel (`Ctrl+Shift+C`)**.
- **Annotations (`a`) & Canvas Tools (`Ctrl+Shift+K`).** Inspect, create, edit, and draw ink/measurement overlays with full snapshot `Undo` (`u` / `Ctrl+Z`) and `Redo` (`U` / `Ctrl+Y`).
- **AcroForm Editing (`Ctrl+Shift+F`).** Open the AcroForm Fields panel (or press `F` to highlight form fields on the page), tab through widgets (`Tab` / `Shift+Tab`), fill values, and save (`S` / `Ctrl+S` / `Ctrl+Shift+S`).
- **Redaction (`R`).** Mark redaction regions and permanently apply content-stream scrubbing.
- **Digital Signatures (`Ctrl+Shift+G`).** Inspect signature fields and verification status.
- **Sandboxed JS Console (`` ` `` / `F12`).** Opt-in developer console with explicit user consent (`JsConsentState`).

### SyncTeX & Progressive HTTP(S) Loading
- **SyncTeX (`SyncTeXIndex`).** Supports forward search (TeX source file + line &rarr; PDF page coordinates) and inverse search (PDF click &rarr; source file + line) for live LaTeX/Typst editing workflows.
- **Progressive HTTP/HTTPS Streaming (`HttpRangeSource`).** Opens linearized remote PDFs directly from `http://` or `https://` URLs via pure-Rust `ureq` + `rustls` + `rustls-pure` HTTP `Range` requests, rendering page 1 before the full file finishes downloading.

### Accessibility, Printing & Media
- **Configurable OS Printing (`Ctrl+P` / `PrintOptions`).** Supports selecting printer name, page range, copy count, duplex mode, orientation, and fit-to-page. Structured print options are passed directly to platform print spoolers (`lp`/`lpr` on Unix/macOS and Windows print APIs).
- **AccessKit Screen-Reader Tree (`AccessibilityTreeBuilder`).** Exposes document pages, semantic text blocks, links, and interactive controls to OS screen readers.
- **Alt-Text Inspector (`Ctrl+Shift+A`)**, **Read Aloud (`Ctrl+Shift+R`)**, **On-Demand Viewer OCR**, and **Embedded Media Panel (`Ctrl+Shift+E`)**.
- **Standalone Desktop Installers.** Shipped separately from the CLI in [GitHub Releases](https://github.com/abelokoj/RuPDF/releases) (`RuPDF-Viewer-*.msi`/`.zip` on Windows, `RuPDF-Viewer-*.dmg` on macOS, `rupdf-viewer-*.tar.gz` on Linux).

---

## Default Keyboard Shortcuts (`Keymap::standard_defaults()`)

The default keymap is built by `Keymap::standard_defaults()` and powers the dynamic `F1` help overlay. Numeric prefixes work vim-style. Type `12g` to jump to page 12, `150z` to zoom to 150 DPI, `3m` to save bookmark slot 3, and `'3` or `3t` to jump back to slot 3.

| Category | Key(s) | Action |
|---|---|---|
| **General** | `F1`, `i`, `r`, `q`, `Esc` | Help overlay, Document info, Reload, Quit, Cancel |
| **Save / Print** | `S` / `Ctrl+S`, `Ctrl+Shift+S`, `Ctrl+P` | Save, Save As, Print |
| **Tabs** | `Ctrl+T` / `Ctrl+O`, `Ctrl+W`, `Ctrl+Tab`, `Ctrl+Shift+Tab` | Open tab, Close tab, Next/Previous tab |
| **Paging** | `Space` / `PageDown`, `b` / `Backspace` / `PageUp`, `.` / `,` | Scroll page down/up, Next/Previous page |
| **Pan & Jump** | `h`/`j`/`k`/`l` or Arrows, `g`/`Home`, `<N>g`, `G`/`End` | Pan, First page, Go to page *N*, Last page |
| **Bookmarks** | `m` / `<0-9>m`, `t` / `T`, `'0`..`'9` | Push history / set slot, History back/forward, Jump to slot |
| **Zoom & Fit** | `+`/`=`, `-`, `z`/`*`, `<N>z`, `W`, `H`, `Z`, `w` | Zoom in/out, Reset/DPI, Fit width/height/page, Shrinkwrap |
| **Rotate / Mode** | `[` / `]`, `f` / `F11`, `p`, `v` | Rotate CCW/CW, Fullscreen, Presentation, Cycle view mode |
| **Search** | `/`, `?`, `Ctrl+F`, `n`, `N` | Search forward/backward, Focus search, Next/Previous match |
| **Display** | `I`, `Y`, `C`, `E`, `e`, `A`, `L`, `F` | Invert, Dark mode, Tint, Toggle ICC, Overprint, AA, Highlight links/forms |
| **Reflow** | `<` / `>`, `Ctrl+R` | Decrease/increase font size, Toggle PDF reflow |
| **Editing** | `o`, `a`, `R`, `y`, `u`/`Ctrl+Z`, `U`/`Ctrl+Y`, `Ctrl+C` | Outline, Annotations, Redaction, Layers, Undo, Redo, Copy |
| **Extended Panels** | `Ctrl+Shift+T/F/G/H/C/N/M/A/E/R/K`, `` ` `` / `F12` | Thumbnails, Forms, Signatures, History, Color, Night Light, Margin Crop, Alt Text, Media, Read Aloud, Canvas Tool, JS Console |

### Custom Keymap JSON (`--keymap`)

Create a JSON file overriding individual chords (or set `"replace_defaults": true` to define a clean slate). Duplicate chords within the file are automatically surfaced as `KeymapConflict` diagnostics:

```json
{
  "replace_defaults": false,
  "bindings": [
    {
      "chord": { "key": { "char": "d" }, "modifiers": { "ctrl": true } },
      "action": "toggle_dark_mode"
    },
    {
      "chord": { "key": "f11" },
      "action": "toggle_fullscreen"
    }
  ]
}
```
