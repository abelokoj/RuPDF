# Contributing to RuPDF

RuPDF is an independent, pure-Rust (`#![forbid(unsafe_code)]`) document engine hosted at [https://github.com/abelokoj/RuPDF](https://github.com/abelokoj/RuPDF) and licensed under **`AGPL-3.0-or-later`**.

## Studying Other Libraries Without Copying Them

1. **Study.** Read the relevant standard first (ISO 32000, ISO 19005, ISO 14289, OpenType, ICC, OOXML, ODF, etc.). Then study how established engines such as MuPDF, PDFium, pdf.js, Poppler, and hayro solve the problem.
2. **Write a design note** in your own words covering the problem, the known approaches, where each one is slow or wrong, and what RuPDF will do instead. Link the specifications and sources consulted.
3. **Close the source.** Write the Rust code and unit tests cleanly from the specification and design note.
4. **Never copy or translate** code, comments, error text, default stylesheets, scripts, or hand-made tables, and do not mirror file or function structure line by line.
5. **Obtain data from its original publisher:** Unicode, the Adobe Glyph List, Adobe's CMap resources, ICC, Noto, URW, and SIL fonts, and TeX hyphenation patterns. Keep each original license notice in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
6. **To reuse code,** depend on a published crate whose license is allowed in `deny.toml` (and requires zero C/C++ build toolchains in core engine crates). Copying a snippet from a permissive project (PDFium, pdf.js, hayro) requires maintainer approval and full attribution. Poppler and MuPDF are for study only.

Reviewers verify rule 4 on every pull request.

## Engineering Standards

- **Zero unsafe code:** All 20 workspace crates enforce `#![forbid(unsafe_code)]` and `#![forbid(unsafe_op_in_unsafe_fn)]` (Edition 2024, MSRV 1.93).
- **Additive Cargo features:** New features on `rupdf` and `ruoffice` must stay additive so `--no-default-features` and `--all-features` both compile cleanly with zero warnings.
- **No silent panics in libraries:** Return typed `Result` errors rather than calling `unwrap()`/`expect()` on untrusted input, and enforce `Limits` + `CancelToken` bounds on parsers and decoders.
- **Tests & documentation:** Include focused unit tests for every bug fix or feature, and update the relevant page under `docs/` when adding CLI flags, formats, or public APIs.

## Before Opening a Pull Request

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo deny check
cargo doc --workspace --no-deps
```

If you edit documentation under `docs/` or `mkdocs.yml`, also verify the portal builds cleanly:

```bash
pip install -r docs/requirements.txt
mkdocs build --strict
```
