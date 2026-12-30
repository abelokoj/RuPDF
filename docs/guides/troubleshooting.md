# Troubleshooting

This guide explains the most common errors, warnings, and platform issues you may see when running RuPDF, along with direct fixes.

---

## `error: limit exceeded: form XObject expansions`

**What it means.** A page placed more Form XObject instances than the configured safety cap. Scientific scatter plots, CAD blueprints, and vector maps often place tens of thousands of repeated point or symbol XObjects.

**How to fix it:**

1. Upgrade to **`v0.1.0-beta.3`** or later, which raises the default flat top-level cap to **`1,000,000`** while keeping nested recursive Form XObjects capped at `4,096`.
2. For extreme CAD or cartographic PDFs exceeding one million flat symbols, pass `--max-form-expansions <N>` on the CLI:

```bash
rupdf --max-form-expansions 2000000 draw -r 150 -o page-%d.png map.pdf
```

3. In Rust, raise `PageOptions::max_form_expansions` directly. Keep `max_nested_form_expansions` low (`4,096`) when processing untrusted files so exponential nested-form bombs still abort immediately.

---

## Redaction Output Not Written or Deleted (Exit Code `3`)

**What it means.** `rupdf redact` refuses to leave behind an unsafe or incomplete redacted file. Exit code `3` happens for one of three reasons:

1. **Zero matches found.** None of your `--text`, `--regex`, or `--pii` patterns matched anything in the document. Verify patterns with `--preview --json`, or pass `--allow-empty` if an unchanged copy is acceptable.
2. **Uninspected attachments present.** The PDF contains embedded files (such as `.docx`, `.zip`, `.pdf`, or `/AF` entries) that RuPDF cannot safely redact in place. Pass `--scrub-attachments` to strip attachment links and nullify `/EF` streams:

```bash
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

3. **Post-save verification detected a surviving term.** After writing the file, RuPDF re-opens the output and scans every string, name, decoded stream, and raw image stream. If a redacted term still appears, RuPDF deletes the output file and exits `3`. Inspect the stderr report to see where the term survived (for example, inside text drawn as vector paths, which requires `--rect` redaction).

---

## Understanding Exit Codes (`0`, `1`, `2`, `3`)

| Code | Meaning | Typical Cause & Next Step |
|---:|---|---|
| `0` | Success | Operation finished cleanly and all checks passed. |
| `1` | Runtime error | Missing file, wrong password, corrupt unrecoverable PDF, limit exceeded, or `--timeout` deadline reached. Check stderr or pass `--json` for structured error details. |
| `2` | Usage error | Unknown flag, missing required option, or invalid page range syntax. Run `rupdf help <subcommand>`. |
| `3` | Check failed | Non-crash negative check result: `compare` found differences, `validate` found conformance errors, `sign -v` failed, `redact` found 0 matches or surviving text, or `--strict-warnings` escalated a warning. |

---

## Blank Pages or Missing Fonts

**Symptom.** A PDF renders with substituted fonts, missing glyphs, or a warning that a damaged page rendered blank.

**How to fix it:**

- **Supply custom fonts:** Pass one or more `--font-dir <dir>` flags (and `--cmap-dir <dir>` for custom CJK CMaps) before the subcommand:

```bash
rupdf --font-dir ./corporate-fonts draw -r 150 -o page-%d.png doc.pdf
```

- **Catch blank damaged recoveries automatically:** Add `--strict-warnings` in server or batch jobs so blank rescued pages fail loudly with exit code `3` instead of passing downstream.
- **Avoid slow font scans on read-only containers:** Upgrade to `v0.1.0-beta.3`, which performs fast lazy per-family lookup and writes no cache files to `$HOME`. Only set `RUPDF_FONT_CACHE_PATH` if you explicitly want a persistent on-disk index.

---

## Linux: `GLIBC_2.35 not found` (or Older Distributions)

**What it means.** Standard Linux desktop packages (`.deb`, `.rpm`, and `gnu` tarballs) target `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10). Older systems such as Debian 11, Ubuntu 20.04, Alpine Linux, or minimal scratch containers lack `glibc 2.35`.

**How to fix it.** Download the self-contained static **`musl`** archive (`rupdf-v0.1.0-beta.3-linux-x86_64-musl.tar.gz` or `aarch64-musl`) from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases). It has zero dynamic library dependencies and runs on any Linux kernel.

---

## Windows SmartScreen Warning

**What it means.** Beta `.exe` and `.msi` files are not Authenticode-signed yet, so Windows SmartScreen may show *"Windows protected your PC"* on first run.

**How to verify and proceed:**

1. Verify the file's SHA-256 hash against `SHA256SUMS.txt` from the GitHub Release page:

```powershell
Get-FileHash .\rupdf-v0.1.0-beta.3-windows-x64.msi -Algorithm SHA256
```

2. If the hash matches `SHA256SUMS.txt`, select **More info**, then **Run anyway** (or build from source with `cargo install --path crates/cli`).

---

## Python & .NET Package Install Errors

### Python: `pip install pyrupdf-*.whl` Fails on Windows

PowerShell and `cmd.exe` do not expand `*` wildcards before passing arguments to `pip`, which causes `pip` to look for a literal filename containing `*`.

Use `--find-links` with `--pre` inside the folder holding your downloaded wheel, or pass the exact wheel filename:

```bash
pip install --find-links . pyrupdf --pre
```

Never run `pip install rupdf`. That name on PyPI belongs to an unrelated project.

### .NET: `dotnet add package RuPDF` Reports "No Stable Versions"

Because `0.1.0-beta.3` is a prerelease NuGet package, `dotnet add package` ignores it unless `--prerelease` is passed:

```bash
dotnet add package RuPDF --prerelease --source ./local-nupkgs
```

---

## Slow or Runaway Untrusted Files on Servers

Hostile files with millions of tiny vector strokes or deeply stacked transparency groups can consume significant CPU time. Always guard server invocations with `--timeout` and `--strict-warnings`:

```bash
rupdf --timeout 15 --strict-warnings draw -r 150 -o page-%d.png untrusted.pdf
```

In Rust, Python, C/C++, Java, or C#, wire a `CancelToken` timer thread and tighten `Limits` (`max_bitmap`, `max_decoded_stream`, `max_depth`). See [Security & Safety Model](../reference/security-and-safety.md) and [Known Limits](../reference/known-limits.md) for full details.
