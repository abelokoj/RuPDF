# Model Context Protocol Server (`rupdf-mcp`)

**`rupdf-mcp`** is a standalone, pure-Rust [Model Context Protocol (MCP)](https://modelcontextprotocol.io/) server speaking newline-delimited **JSON-RPC 2.0 over `stdin`/`stdout`** (protocol revision `2024-11-05`). It lets AI coding assistants, document agents, and RAG orchestrators inspect, search, extract tables/chunks from, render, validate, edit, template, and analyze local documents inside a strict filesystem sandbox.

---

## Starting `rupdf-mcp`

```bash
rupdf-mcp [--root <dir>]... [--max-dpi <dpi>] [--max-pages <N>]
```

| Flag / Environment Variable | Default | Description |
|---|---|---|
| `--root <dir>` | *(repeatable)* | Canonicalized directory from which tools may read or write files (`AllowedRoot`). |
| `RUPDF_MCP_ROOTS` | *(OS path list)* | Fallback list of allowed root directories (separated by `:` on Unix, `;` on Windows) when no `--root` is given. If neither is set, the current working directory is used. |
| `--max-dpi <dpi>` | `300.0` | Maximum DPI allowed for `rupdf_render_page` (`>= 18.0`). |
| `--max-pages <N>` | `200` | Maximum number of pages processed in any single multi-page tool call (`> 0`). |

---

## Security & `AllowedRoot` Sandboxing

Every file path passed to any tool call is validated by `McpServer::resolve_path` (inputs) or `McpServer::resolve_output_path` (outputs):

- **Canonicalization & containment:** Every input path is canonicalized via `fs::canonicalize` and verified with `starts_with` against at least one configured `AllowedRoot`. Directory traversal (`..`) and symlink escapes outside the root are immediately rejected with `McpError::AccessDenied`.
- **Safe write validation:** Output paths (used by `rupdf_edit` and `rupdf_template`) reject any `..` component, walk upward to the deepest existing canonical ancestor, and verify root containment. They refuse to write through any live or dangling symbolic link, re-checking immediately before writing (`prepare_output_parent`).
- **Empty roots fail closed:** Constructing `McpConfig::default()` programmatically with `allowed_roots: vec![]` denies **all** file access.
- **Resource bounds:** `McpConfig` caps render DPI (`max_render_dpi = 300.0`) and multi-page batches (`max_pages_per_call = 200`), on top of RuPDF's internal `Limits`.

---

## All 11 MCP Tools

| # | Tool Name | Purpose | Required Args | Key Optional Args |
|---:|---|---|---|---|
| 1 | `rupdf_info` | Format, page count, page sizes, encryption status, outline count, and metadata | `path` | `password` |
| 2 | `rupdf_extract_text` | Extract `text`, `markdown`, `tsv`, `bbox-layout`, `hocr`, `alto`, or `exact_html` | `path` | `pages` (0-based array or `"1-3,5"`), `password`, `clip` (`"x0,y0,x1,y1"` or `[x0,y0,x1,y1]`), `strip_headers`, `format` |
| 3 | `rupdf_extract_tables` | Multi-strategy table detection with normalized quality scores (`overall`, `alignment`, `completeness`, `ruling_support`, `regularity`) | `path` | `pages`, `password`, `strategy` (`auto`, `lattice`, `stream`, `grid`, `hybrid`) |
| 4 | `rupdf_extract_chunks` | Heading-aware RAG document chunks with `page_start`/`page_end`, `heading_path`, `token_estimate`, and `bboxes` | `path` | `pages`, `password`, `max_tokens` (512), `overlap_tokens` (64), `fixed_size`, `strip_headers` |
| 5 | `rupdf_search` | Search text using `text`, `exact`, `regex`, or OCR-aware `fuzzy` matching, returning quads | `path`, `query` | `mode`, `pages`, `password`, `case_sensitive`, `max_distance` (2), `min_similarity` (0.7) |
| 6 | `rupdf_render_page` | Render one 0-based page to a Base64 PNG (`type: "image"`, `mimeType: "image/png"`) + dimensions JSON | `path` | `page` (0), `dpi` (144.0, clamped to `max_render_dpi`), `password` |
| 7 | `rupdf_validate` | Validate PDF syntax plus optional PDF/A (`1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `4`, `4e`, `4f`) and PDF/UA (`1`, `2`) profiles (see [Supported Profiles](pdf-standards.md#supported-profiles)) | `path` | `pdfa`, `pdfua`, `password` |
| 8 | `rupdf_list_forms` | List AcroForm fields, `has_xfa`, kinds, current/default values, read-only/required flags, choice options, and widget counts | `path` | `password` |
| 9 | `rupdf_edit` | Inspect painted page objects (`objects`), replace text (`replace_text`), insert text (`insert_text`), lay out an HTML/CSS box (`insert_html`), or add auto-detected web links (`autolink`) | `path`, `operation` | `page`, `output_path`, `find`, `replace`, `ignore_case`, `text`, `x`, `y`, `font_size`, `html`, `css`, `rect`, `password` |
| 10 | `rupdf_template` | Render Mustache-style HTML (`mode: "html"`) or DOCX (`mode: "docx"`) templates from JSON `data` | *(mode-dependent)* | `mode`, `path`, `template` (inline HTML), `data`, `output_path` |
| 11 | `rupdf_intel` | Document intelligence per page: semantic layout blocks, vector chart-to-table extraction, key-value pairs, and MathML formulas | `path` | `pages`, `password` |

---

## Client Configuration Examples

=== "Claude Desktop (`claude_desktop_config.json`)"

    ```json
    {
      "mcpServers": {
        "rupdf": {
          "command": "rupdf-mcp",
          "args": [
            "--root", "/Users/you/Documents/pdfs",
            "--max-dpi", "200",
            "--max-pages", "100"
          ]
        }
      }
    }
    ```

=== "Cursor (`.cursor/mcp.json`)"

    ```json
    {
      "mcpServers": {
        "rupdf": {
          "command": "rupdf-mcp",
          "args": [
            "--root", "${workspaceFolder}",
            "--max-dpi", "200"
          ]
        }
      }
    }
    ```

=== "Generic MCP Client (`mcp_config.json`, Windows)"

    ```json
    {
      "mcpServers": {
        "rupdf": {
          "command": "rupdf-mcp",
          "args": [
            "--root", "C:\\dev\\documents",
            "--max-dpi", "200",
            "--max-pages", "150"
          ]
        }
      }
    }
    ```

---

## Embedding `McpServer` in Rust

Because `rupdf-mcp` also exposes a library crate (`McpServer`, `McpConfig`, `AllowedRoot`, `McpError`), you can embed the exact same JSON-RPC 2.0 handler in custom transports or integration tests:

```rust
use rupdf_mcp::{AllowedRoot, McpConfig, McpServer};

let mut config = McpConfig::default();
config.allowed_roots.push(AllowedRoot::new("./docs_sandbox")?);
config.max_render_dpi = 200.0;
config.max_pages_per_call = 100;

let mut server = McpServer::new(config);
let reply = server.handle_message(
    r#"{"jsonrpc":"2.0","id":1,"method":"tools/list","params":{}}"#,
);
println!("{}", reply.unwrap_or_default());
```
