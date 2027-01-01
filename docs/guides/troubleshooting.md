# Troubleshooting

This guide explains the most common errors, warnings, and platform issues you may see when running RuPDF, along with direct fixes.

---

## `error: limit exceeded: form XObject expansions` or `nested form XObject expansions`

**What it means.** A page placed more Form XObject instances than the configured safety cap, or triggered the exponential nested-form bomb guard. Scientific scatter plots embedded inside LaTeX (`\includegraphics`) or Typst figures wrap tens of thousands of plot markers inside one or two outer Form XObjects. In `v0.1.0-beta.3`, those nested plots hit the `4,096` nested limit even when standalone plots worked.

**How to fix it:**

1. Upgrade to **`v0.1.0-beta.4`** or later. Both flat and nested Form XObject limits now default to **`1,000,000`** (with `10,000,000` display events and `5,000,000` page characters). Exponential repeated-ancestor recursion stays capped at **`4,096`** (`exponential nested form XObject expansions`) so 3 KB nested bombs still stop in milliseconds.
2. For extreme CAD or cartographic PDFs exceeding one million symbols, pass `--max-form-expansions <N>` on the CLI. Starting in `v0.1.0-beta.4`, this flag adjusts **both** flat and nested limits and scales the display-event budget automatically:

```bash
rupdf --max-form-expansions 2000000 draw -r 150 -o page-%d.png map.pdf
```

3. In Rust, raise `PageOptions::max_form_expansions`, `PageOptions::max_nested_form_expansions`, and `PageOptions::max_events` together. Avoid disabling limits (`None`) when processing untrusted files so exponential nested-form bombs still abort immediately.

---

## Redaction Output Not Written or Deleted (Exit Code `1` or `3`)

**What it means.** `rupdf redact` refuses to leave behind an unsafe or incomplete redacted file. Non-zero exit codes happen for three distinct reasons:

1. **Zero matches found (exit code `3`).** None of your `--text`, `--regex`, or `--pii` patterns matched anything in the document. Verify patterns with `--preview --json`, or pass `--allow-empty` if an unchanged copy is acceptable.
2. **Uninspected attachments present (exit code `3`).** The PDF contains embedded files (such as `.docx`, `.zip`, `.gz`, `.pdf`, images, or `/AF` entries) that RuPDF cannot redact in place. Remove a single file with `rupdf attach --remove <name>`, or pass `--scrub-attachments` to remove **every** embedded attachment (text, Office, archive, PDF, and image files):

```bash
rupdf redact --pii all --scrub-attachments --overlay "[REDACTED]" -o safe.pdf secret.pdf
```

3. **Post-save verification detected a surviving term (exit code `1`).** After writing the file, RuPDF re-opens the output and scans every string, decoded indirect stream, and raw image stream. It also checks every non-standard PDF Name across dictionaries, arrays, and content streams. If a redacted term still appears, RuPDF deletes the output file and fails with **exit code `1`** (refused). Inspect the stderr report to see where the term survived (for example, inside text drawn as vector paths, which requires `--rect` redaction).

---

## Understanding Exit Codes (`0`, `1`, `2`, `3`)

| Code | Meaning | Typical Cause & Next Step |
|---:|---|---|
| `0` | Success | Operation finished cleanly and all checks passed. |
| `1` | Runtime error / refused | Missing file, wrong password, corrupt unrecoverable PDF, limit exceeded, `--timeout` reached, or `redact` detected surviving leaked text. Check stderr or pass `--json` for structured details. |
| `2` | Usage error | Unknown flag, missing required option, or invalid page range syntax. Run `rupdf help <subcommand>`. |
| `3` | Check failed | Non-crash negative check result. Returned when `compare` finds differences, `validate` finds conformance errors, `sign -v` fails, `redact` finds `0` matches or uninspected attachments, or `--strict-warnings` escalates a warning. |

---

## Blank Pages or Missing Fonts

**Symptom.** A PDF renders with substituted fonts, missing glyphs, or a warning that a damaged page rendered blank.

**How to fix it:**

- **Supply custom fonts:** Pass one or more `--font-dir <dir>` flags (and `--cmap-dir <dir>` for custom CJK CMaps) before the subcommand:

```bash
rupdf --font-dir ./corporate-fonts draw -r 150 -o page-%d.png doc.pdf
```

- **Catch blank damaged recoveries automatically:** Add `--strict-warnings` in server or batch jobs so blank rescued pages fail loudly with exit code `3` instead of passing downstream.
- **Avoid unnecessary system font lookups while preserving installed Office fonts:** Upgrade to `v0.1.0-beta.5`. Base 14 aliases (`Arial`, `Times New Roman`, `Courier New`, `Helvetica`, `Symbol`) resolve from bundled Base 35 fonts without OS scans. Installed Office families (`Calibri`, `Cambria`, `Verdana`, `Georgia`, `Segoe UI`) are preferred when drawing or exporting PDF. Text extraction skips OS font scans completely, and nothing is written to `$HOME`. Only set `RUPDF_FONT_CACHE_PATH` if you explicitly want a persistent on-disk index.

---

## Linux Package Upgrades & `GLIBC_2.35 not found`

### Upgrading Debian `.deb` from `v0.1.0-beta.2`

Starting with `v0.1.0-beta.3`, package metadata uses tilde prerelease sorting (`0.1.0~beta.5`) so final `0.1.0` upgrades cleanly. Uploaded filenames use dots (`rupdf_0.1.0.beta.5_amd64.deb`, `rupdf-0.1.0.beta.5-1.x86_64.rpm`) to match `SHA256SUMS.txt`. Because `dpkg` sorts `0.1.0~beta.5` before the older `0.1.0-beta.2` label, upgrade once with `--allow-downgrades`:

```bash
sudo apt install --allow-downgrades ./rupdf_0.1.0.beta.5_amd64.deb
```

### `GLIBC_2.35 not found` (Older Distributions & Alpine)

**What it means.** Standard Linux desktop packages (`.deb`, `.rpm`, and `gnu` tarballs) target `glibc 2.35+` (Debian 12/13, Ubuntu 22.04+, RHEL 9/10). Older systems such as Debian 11, Ubuntu 20.04, Alpine Linux, or minimal scratch containers lack `glibc 2.35`.

**How to fix it.** Download the self-contained static **`musl`** archive (`rupdf-v0.1.0-beta.5-linux-x86_64-musl.tar.gz` or `aarch64-musl`) from [GitHub Releases](https://github.com/abelokoj/RuPDF/releases). It has zero dynamic library dependencies and runs on any Linux kernel.

---

## Windows SmartScreen Warning

**What it means.** Beta `.exe` and `.msi` files are not Authenticode-signed yet, so Windows SmartScreen may show *"Windows protected your PC"* on first run.

**How to verify and proceed:**

1. Verify the file's SHA-256 hash against `SHA256SUMS.txt` from the GitHub Release page:

```powershell
Get-FileHash .\rupdf-v0.1.0-beta.5-windows-x64.msi -Algorithm SHA256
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

Because `0.1.0-beta.5` is a prerelease NuGet package, `dotnet add package` ignores it unless `--prerelease` is passed:

```bash
dotnet add package RuPDF --prerelease --source ./local-nupkgs
```

---

## Slow or Runaway Untrusted Files on Servers

Hostile files with millions of full-page crossing vector lines or deeply stacked transparency groups can still consume CPU time before resource budgets trip. Always guard server invocations with `--timeout` and `--strict-warnings`:

```bash
rupdf --timeout 15 --strict-warnings draw -r 150 -o page-%d.png untrusted.pdf
```

In Rust, Python, C/C++, Java, or C#, wire a `CancelToken` timer thread and tighten `Limits` (`max_bitmap`, `max_decoded_stream`, `max_depth`). See [Security & Safety Model](../reference/security-and-safety.md) and [Known Limits](../reference/known-limits.md) for full details.
