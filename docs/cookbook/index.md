# Cookbook

Task-oriented recipes covering real-world production workflows across Rust, the `rupdf` CLI, Python, TypeScript/WASM, and sandboxed JavaScript.

<div class="grid cards" markdown>

-   :material-image-filter-hdr:{ .lg .middle } **[Rendering & Color](rendering.md)**

    ---

    High-DPI rendering, CMYK soft-proofing & spot separations, transparent PNGs, sub-area tiles, low-memory banded streaming, Rayon parallel rendering, and cooperative `CancelToken` + `ProgressListener`.

-   :material-file-document-edit-outline:{ .lg .middle } **[Editing, Forms & Signing](editing-and-forms.md)**

    ---

    Creating PDFs, merging & duplex collation, splitting, cleaning & linearizing, filling & batch-filling AcroForms (`multifill`), FDF/XFDF exchange, annotations, removable stamps & Bates numbering, true redaction, PAdES signing, and PDF/A conversion.

-   :material-robot-outline:{ .lg .middle } **[Automation & JavaScript](automation-and-js.md)**

    ---

    Sandboxed `rupdf run` scripting via `globalThis.rupdf`, `ScriptConfig` & `FileAccess`, JSON batch pipelines (`--job` / `rupdf job`), machine-readable `--json` automation, shell completions, and MCP agent workflows.

</div>

## Quick Recipe Finder

| Goal | Primary Tool / API | Guide |
|---|---|---|
| Render 300-DPI transparent PNGs | `RenderConfig` (`AlphaChannel::Premultiplied`, `Background::Transparent`) / `rupdf draw -a` | [Rendering & Color](rendering.md#transparent-pngs) |
| Soft-proof RGB preview of CMYK press output | `RenderConfig::proof_space` / `rupdf draw -e profile.icc` | [Rendering & Color](rendering.md#cmyk-soft-proofing-spot-separations) |
| Render poster-sized pages without blowing RAM | `Page::render_bands` / `rupdf-raster -M 16M` | [Rendering & Color](rendering.md#banded-streaming-for-huge-pages) |
| Render every page across all CPU cores | `rayon` + `Document::page` / `rupdf draw -T 8` | [Rendering & Color](rendering.md#parallel-page-rendering-with-rayon) |
| Fill 1,000 PDF forms from a CSV file | `rupdf multifill -d rows.csv --flatten` | [Editing, Forms & Signing](editing-and-forms.md#batch-filling-acroforms-from-csvjson-multifill) |
| Add removable Bates numbers to discovery PDFs | `rupdf stamp --bates "EXH-" --bates-digits 6` | [Editing, Forms & Signing](editing-and-forms.md#removable-stamps-watermarks-bates-numbering) |
| Scrub PII permanently from content streams | `rupdf redact --pii all` | [Editing, Forms & Signing](editing-and-forms.md#true-content-stream-redaction) |
| Run untrusted JS document transforms safely | `rupdf run --sandbox --max-steps 5000000` | [Automation & JavaScript](automation-and-js.md#sandboxed-javascript-with-rupdf-run) |
| Chain multi-step CLI workflows declaratively | `rupdf --job pipeline.json` | [Automation & JavaScript](automation-and-js.md#batch-json-pipelines-with-job) |
