# Automation, Batch Jobs & JavaScript Scripting

RuPDF offers four automation layers depending on your workflow. Choose sandboxed JavaScript (`rupdf run`), declarative JSON batch pipelines (`--job`), shell scripting with `--json`, or AI agent integration via `rupdf-mcp`.

---

## Sandboxed JavaScript with `rupdf run`

`rupdf run` executes JavaScript inside `rupdf-js`, a pure-Rust metered JS engine exposing RuPDF's document classes on both global scope and the **`rupdf`** namespace (**`globalThis.rupdf`**).

### Available Classes & Functions on `globalThis.rupdf`

- **Document & PDF:** `Document`, `Page`, `PDFDocument`, `PDFObject`, `PDFPage`, `PDFAnnotation`, `PDFWidget`, `PDFGraftMap`, `PDFPKCS7Signer`, `DocumentWriter`, `Outline`, `OutlineIterator`, `Link`.
- **Graphics & Geometry:** `Matrix`, `Rect`, `Quad`, `Path`, `StrokeState`, `ColorSpace`, `DefaultColorSpaces`, `Font`, `Text`, `Pixmap`, `Image`, `Shade`, `DisplayList`, `Device`, `DrawDevice`, `DisplayListDevice`.
- **Text, Layout & Archives:** `StructuredText`, `Search`, `DOM`, `Story`, `Buffer`, `Archive`, `MultiArchive`, `TreeArchive`.
- **Utility Functions:** `validate`, `enableICC`, `isICCEnabled`, `setAA`, `getAA`, `setTextAA`, `getTextAA`, `setGraphicsAA`, `getGraphicsAA`, `installLoadFontFunction`, `encodeBarcode`, `decodeBarcode`, `readFile`, `writeFile`, `gc`, plus `scriptArgs`, `print()`, and `quit(code)`.

### Example Script (`stamp_and_render.js`)

```javascript
// Access constructors via `globalThis.rupdf` (or directly in global scope)
const { PDFDocument, Document, Matrix, ColorSpace, Pixmap, DrawDevice, Path } = globalThis.rupdf;

const outPdf = scriptArgs[0] || "generated.pdf";
const outPng = scriptArgs[1] || "preview.png";

const doc = new PDFDocument();
const font = doc.addSimpleFont("Helvetica");
const res = doc.newDictionary();
const fonts = doc.newDictionary();
fonts.put("F1", font);
res.put("Font", fonts);

const content = "BT /F1 18 Tf 24 140 Td (Automated via globalThis.rupdf) Tj ET";
const pageObj = doc.addPage([0, 0, 320, 200], 0, res, content);
doc.insertPage(-1, pageObj);
doc.save(outPdf, "compress");

// Re-open, extract text, and render a quick thumbnail
const loaded = Document.openDocument(outPdf);
const page = loaded.loadPage(0);
print("Pages:", loaded.countPages());
print("Text:", page.toStructuredText().asText().trim());

const pm = new Pixmap(ColorSpace.DeviceRGB, [0, 0, 160, 100], false);
pm.clear(255);
const dev = new DrawDevice(Matrix.scale(0.5, 0.5), pm);
page.run(dev, Matrix.identity);
dev.close();
pm.saveAsPNG(outPng);
```

### Running Safely with Sandbox & Execution Caps

```bash
# Restrict file I/O strictly to ./work and cap execution steps & memory
rupdf run \
  --allow-dir ./work \
  --max-steps 20000000 \
  --max-memory 128 \
  --max-depth 64 \
  stamp_and_render.js ./work/out.pdf ./work/out.png

# Full sandbox (denies all host filesystem access) + inline eval
rupdf run --sandbox -e 'print(globalThis.rupdf.Matrix.scale(2, 2))'

# Interactive REPL
rupdf run -i --allow-dir ./work
```

### Embedding `rupdf_cli::script` from Rust (`ScriptConfig` & `FileAccess`)

```rust
use std::path::PathBuf;
use rupdf_cli::script::{FileAccess, ScriptConfig, run_script};

let mut config = ScriptConfig::default();
config.file_access = FileAccess::AllowedDirs(vec![PathBuf::from("./sandbox")]);
config.limits.max_script_steps = 10_000_000;
config.limits.max_script_memory = 64 * 1024 * 1024;
config.script_args = vec!["./sandbox/out.pdf".into()];

let outcome = run_script("job.js", "print('ok');", config)?;
assert_eq!(outcome.exit_code, 0);
println!("{}", outcome.stdout);
```

`FileAccess` supports three policies:

- `FileAccess::Denied`. Refuses all host filesystem reads/writes (`--sandbox`).
- `FileAccess::AllowedDirs(Vec<PathBuf>)`. Restricts reads/writes strictly within the listed canonicalized directories (`--allow-dir`).
- `FileAccess::Unrestricted`. Default when neither `--sandbox` nor `--allow-dir` is passed on the CLI.

---

## Batch JSON Pipelines with `--job`

Chain multiple `rupdf` subcommands in a single declarative JSON file using `rupdf --job pipeline.json` (or `rupdf job pipeline.json`):

```json
{
  "continue_on_error": false,
  "steps": [
    {
      "name": "redact-pii",
      "command": "redact",
      "args": ["--pii", "email,ssn", "-o", "work/redacted.pdf", "input/raw.pdf"]
    },
    {
      "name": "optimize-linearize",
      "command": "clean",
      "args": ["-gggg", "-z", "-l", "work/redacted.pdf", "work/final.pdf"]
    },
    {
      "name": "validate-structure",
      "command": "validate",
      "args": ["work/final.pdf"]
    },
    {
      "name": "extract-rag-chunks",
      "command": "chunks",
      "args": ["--strip-headers", "-o", "work/chunks.json", "work/final.pdf"]
    }
  ]
}
```

Run with `--json` to capture a structured per-step execution summary (`succeeded`, `failed`, exit codes):

```bash
rupdf --json --job pipeline.json
```

---

## Scripting with `--json` and Exit Codes

Every `rupdf` command honors `--json`, making CI gates and shell pipelines straightforward:

```bash
# CI regression gate: compare rendered appearance & text (exit 3 on diff)
rupdf compare --dpi 150 --diff-dir ./diffs --json baseline.pdf candidate.pdf

# Check PDF/A-2b conformance in CI and inspect violations with jq
rupdf validate --pdfa 2b --json archive.pdf | jq '{valid, violations: (.violations | length)}'

# Decode every barcode on all pages of a shipping packet
rupdf barcode -d --json packet.pdf | jq '.barcodes[] | {page, format, text}'
```

---

## Shell Completions

Generate native tab completions for `bash`, `zsh`, `fish`, or `powershell`:

=== "Bash"

    ```bash
    rupdf completions bash > ~/.local/share/bash-completion/completions/rupdf
    ```

=== "Zsh"

    ```bash
    rupdf completions zsh > ~/.zfunc/_rupdf
    ```

=== "Fish"

    ```bash
    rupdf completions fish > ~/.config/fish/completions/rupdf.fish
    ```

=== "PowerShell"

    ```powershell
    rupdf completions powershell | Out-String | Invoke-Expression
    ```

---

## AI Agent Automation via MCP

For LLM and IDE agent pipelines (Claude Desktop, Cursor, or any custom stdio JSON-RPC MCP orchestrator), run `rupdf-mcp --root <dir>`. The server exposes document inspection, table extraction, RAG chunking, rendering, editing, templating, and document intelligence over stdio without shell-escaping pitfalls. See the [MCP Server Guide](../guides/mcp-server.md).
