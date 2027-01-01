# Reflow, HTML Stories, Templates & XFA Forms

RuPDF's `rupdf-reflow` crate handles **reading reflowable formats**, including EPUB, MOBI/KF8, FB2, CHM, RTF, Markdown, HTML/XHTML, and Office suites. It also **creates paginated PDFs and documents** from HTML/CSS via `Story`, Mustache templates, and XFA forms.

---

## The HTML5 / CSS / Taffy `Story` Pagination Engine

`Story` (`rupdf::Story`) lays out HTML5 and CSS into caller-supplied rectangles one box at a time. This supports multi-column magazine layouts, running headers and footers, callout boxes, dynamically sized cards, and automated report generation.

### CSS Layout Capabilities & `-rupdf-leading`
- Block, inline, table, flexbox, and grid box layout backed by Taffy + HarfRust text shaping (including BiDi, vertical CJK writing modes, hyphenation, CSS counters, and `@page` rules).
- Supports **`-rupdf-leading`** as a custom CSS property for precise line-leading control alongside standard `line-height`.
- Supports live DOM manipulation (`Story::dom`, `append_element`) before layout begins.
- Supports iterative box fitting via `Fit::Scale`, `Fit::Width`, and `Fit::Height` (16-step binary search per box).

### Paginating an HTML `Story` to PDF in Rust

```rust
use rupdf::{
    DocumentWriter, Matrix, OpenOptions, OutputFormat, Rect, Sink, Story,
    create_writer,
};
use rupdf::reflow::{OpenOptions as ReflowOpenOptions, html::HtmlSource};
use rupdf::output::WriterOptions;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let html = r#"
        <h1>Quarterly Summary</h1>
        <p>Rendered directly from HTML5 and CSS into vector PDF.</p>
        <table>
          <tr><th>Region</th><th>Revenue</th></tr>
          <tr><td>EMEA</td><td>$4.2M</td></tr>
          <tr><td>APAC</td><td>$3.8M</td></tr>
        </table>
    "#;
    let css = r#"
        body { font-family: sans-serif; font-size: 11pt; -rupdf-leading: 1.35; }
        h1 { color: #D92B2B; border-bottom: 1pt solid #111111; }
        table { width: 100%; border-collapse: collapse; margin-top: 12pt; }
        th, td { border: 0.5pt solid #cccccc; padding: 4pt 8pt; }
    "#;

    let mut source = HtmlSource::new(html, "");
    source.css.push(css.to_owned());
    let mut story = Story::new(source, &ReflowOpenOptions::default());

    let page_box = Rect::new(0.0, 0.0, 595.0, 842.0); // A4 in points
    let content_box = Rect::new(48.0, 48.0, 547.0, 794.0);

    let mut writer = create_writer(
        OutputFormat::Pdf,
        WriterOptions::default(),
        Sink::path("quarterly.pdf"),
    )?;

    loop {
        let placement = story.place(content_box)?;
        let device = writer.begin_page(page_box)?;
        story.draw(device, Matrix::IDENTITY)?;
        writer.end_page()?;
        if !placement.more {
            break;
        }
        story.advance();
    }
    writer.finish()?;
    Ok(())
}
```

You can also graft an HTML/CSS box directly onto an **existing** PDF page in one call with `rupdf::insert_htmlbox` or `rupdf edit insert-html`:

```bash
rupdf edit insert-html \
  --html "<h3>Stamp Notice</h3><p>Verified on <b>2026-12-29</b>.</p>" \
  --css "h3 { color: #D92B2B; margin: 0; } p { font-size: 9pt; -rupdf-leading: 1.2; }" \
  --rect 36,36,240,110 --page 1 -o stamped.pdf input.pdf
```

---

## E-Book, Markup & Office Reflow

All reflowable e-book, markup, and Office formats honor `Layout` (`width`, `height`, `font_size`, `user_css`, `document_css`) and can be re-paginated at any time with `Document::with_layout(&new_layout)`. This covers `EPUB`, `MOBI`/`KF8`, `FB2`, `CHM`, `RTF`, `EML`, `HTML`/`XHTML`, `Markdown`, `Text`, `DOCX`/`XLSX`/`PPTX`, `ODT`/`ODS`/`ODP`, `HWPX`, and `DOC`/`XLS`/`PPT`.

### Controlling Office Rendering (`OfficeOptions`)

| Setting | CLI Flag | Values |
|---|---|---|
| Presentation speaker notes (`PPTX`, `ODP`) | `--notes <m>` | `after` (append notes pages), `slide` (inline with slide), `omit` |
| Tracked revisions (`DOCX`, `ODT`) | `--tracked-changes <m>` | `accept` *(default)*, `reject`, `markup` (underline insertions, strike deletions) |
| Review comments | `--include-comments` | Appends document comments as an end-of-document notes section |
| Hidden slides / sheets | `--include-hidden` | Includes hidden presentation slides (`show="0"`) and hidden spreadsheet tabs |

```bash
# Convert a DOCX showing tracked changes & comments to PDF/A-2b
rupdf convert --tracked-changes markup --include-comments \
  --pdfa 2b -o reviewed.pdf proposal.docx
```

---

## Fixed-to-Reflow Conversion (`reflow_document`)

Turn any fixed-layout PDF, XPS, or image document into a flowing HTML `Book` that adapts cleanly to e-reader or mobile screen widths. Choose `ReflowMode::PerPage` for lazy `O(1)` opening or `ReflowMode::Continuous` for one seamless flow:

```rust
use rupdf::{
    Document, Layout, OpenOptions, ReflowMode, ReflowOptions, reflow_document_with,
};

let pdf = Document::open("two-column-paper.pdf")?;
let mobile_layout = Layout {
    width: 320.0,
    height: 540.0,
    font_size: 13.0,
    ..Layout::default()
};
let mut reflow_opts = ReflowOptions::default();
reflow_opts.mode = ReflowMode::Continuous;

let book = reflow_document_with(&pdf, &mobile_layout, &OpenOptions::default(), &reflow_opts)?;
println!("Reflowed into {} mobile pages", book.page_count());
```

---

## Data-Driven HTML & DOCX Templates (`rupdf template`)

Generate personalized HTML, DOCX, or PDF documents from Mustache-style templates and JSON data (`rupdf_reflow::render_html_template` & `render_docx_template`):

- **Placeholders:** `{{customer.name}}` (HTML/XML-escaped) and `{{{raw_html}}}` (unescaped).
- **Loops & conditionals:** `{{#each items}}...{{this}} {{@index}} {{@first}} {{@last}} {{@key}} {{../currency}}{{else}}...{{/each}}`, `{{#if approved}}...{{else}}...{{/if}}`, `{{#unless draft}}...{{/unless}}`, and `{{! comment }}`.
- **Smart DOCX run merging:** Automatically heals Word `<w:t>` XML runs split across `{{...}}` delimiters in `word/document.xml`, headers, and footers before substituting data and repacking a valid `.docx` ZIP archive.

```bash
# Render an HTML template directly to PDF
rupdf template --html invoice.html --data order.json -o invoice.pdf

# Fill a Word DOCX template from inline JSON
rupdf template --docx offer-letter.docx \
  --data-json '{"candidate":{"name":"Ada Lovelace"},"role":"Principal Engineer"}' \
  -o offer-ada.docx
```

---

## XFA Forms (`rupdf xfa`)

Inspect, populate, export `<xfa:datasets>` XML from, and visually render **XML Forms Architecture (XFA)** packets embedded inside PDF forms (`XfaDocument`):

```bash
# List all XFA fields, types, and bound values as JSON
rupdf xfa list --json tax-form.pdf

# Update fields and export updated <xfa:datasets> XML
rupdf xfa export --set "form1.header.taxpayer=Ada Lovelace" \
  --set "form1.totals.amount=12500.00" \
  -o datasets.xml tax-form.pdf

# Render the filled XFA form to a standalone PDF or HTML
rupdf xfa render --set "form1.header.taxpayer=Ada Lovelace" \
  -o filled-tax-form.pdf tax-form.pdf
```
