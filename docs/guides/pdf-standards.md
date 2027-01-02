# PDF Standards, Signing, Encryption & Redaction

RuPDF's `rupdf-pdf` crate is an independent pure-Rust implementation of **ISO 32000-1 (PDF 1.7)** and **ISO 32000-2 (PDF 2.0)** covering **PDF 1.0 through 2.0**. It includes archival and accessibility standards, prepress output, cryptographic signing, encryption, electronic invoicing, and permanent content-stream redaction.

---

## PDF/A & PDF/UA Validation and Conversion

RuPDF validates and converts documents toward archival **PDF/A** (ISO 19005) and accessible **PDF/UA** (ISO 14289) profiles, plus **WTPDF** and custom declarative JSON compliance policies.

!!! note "Built-In Validator Scope & Beta Writing Status"
    RuPDF's built-in validator checks structural syntax alongside PDF/A (`1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `4`, `4e`, `4f`) and PDF/UA (`1`, `2`) rules. Checks cover glyph widths (`6.2.11.5`, `7.21.5`), XMP schemas (`6.6.2.3.1`, Clause `5`), overprint and ICC profiles (`6.2.4.2`), and `/AP` appearances (`6.3.3`–`6.5.1`). They also cover `.notdef`, `/CIDSet`/`/CharSet`, xref and size limits, table span grids, and PDF/UA-1/UA-2 rules. In `v0.1.0-beta.5` CI (`c06a98e`), RuPDF reached `89.27%` recall (`0` PDF/UA false positives) on 2,475 `veraPDF` files and `37/37` UA-1 plus `37/37` UA-2 writer passes in external `veraPDF 1.30.4`. Always verify critical archival or accessible files with external **[`veraPDF`](https://verapdf.org/)** (and a screen reader or PAC for PDF/UA).

### Supported Profiles

| Standard | Validation Levels | Beta Conversion (`rupdf pdfa` / `pdfua`) & Writer (`PdfWriter`) |
|---|---|---|
| **PDF/A** | `1b`, `1a`, `2b`, `2u`, `2a`, `3b`, `4`, `4e`, `4f` (`--pdfa`), plus `3a`, `3u` (`--level`) | Beta conversion (`rupdf pdfa`) and `PdfWriter` (`1b`–`4f`) with atomic staging. Verify critical archives with external `veraPDF`. |
| **PDF/UA** | `1`, `2` (`--pdfua`) | Beta `PdfWriter` (`PdfUaLevel::Ua1` / `Ua2`), plus `rupdf pdfua` and `rupdf tag --auto` assistive remediation *(requires human alt-text review and `veraPDF` / screen-reader checks)*. |
| **WTPDF** | `wtpdf`, `wtpdf-reuse` (`--level`) | Structural tag tree & metadata remediation |
| **Custom Policy** | `--policy <rules.json>` (`check_policy`) | Declarative organizational checks |

!!! warning "Human Review Required After `rupdf tag --auto` and `rupdf pdfua`"
    Automated tagging cannot invent meaningful descriptions for photographs, charts, or diagrams. `rupdf tag --auto` and `rupdf pdfua` never invent `"Figure"` alt text and mark most decorative lines and borders as `/Artifact` (grouping pages with more than 20 fragmented drawings into one figure in `v0.1.0-beta.6`). They preserve existing author `/Alt` descriptions even under `--force`, tag detected tables and links, normalize heading levels (`H1`–`H6`), and write missing picture items to `--report todo.json`. After a human fills in descriptions or marks decorative items (`mark_artifact: true`), `rupdf pdfua --answers todo.json` applies them and stamps `pdfuaid` only when zero open items remain. Verify finished files with `veraPDF`, PAC, and a screen reader such as NVDA.

### Make an Accessible PDF in Three Steps

```bash
# Step 1: Convert an Office, HTML, or e-book document directly toward PDF/UA-1 (or PDF/UA-2)
# Refuses cleanly with exit code 3 if required alt descriptions or rules remain open.
rupdf convert --pdfua 1 --title "Annual Report" --lang en-US -o report.pdf report.docx

# Step 2: For existing PDFs (or files needing picture descriptions), export the open-items list
rupdf pdfua --level 1 --title "Annual Report" --lang en-US \
  --report todo.json -o tagged.pdf input.pdf

# Step 3: Fill in each figure's "alt" (or "mark_artifact": true) in todo.json, then finalize
rupdf pdfua --level 1 --answers todo.json -o accessible.pdf tagged.pdf
```

### CLI Usage

```bash
# Structural + PDF/A-2b + PDF/UA-1 validation (exits 0 if valid, 3 on violations)
rupdf validate --pdfa 2b --pdfua 1 --json report.pdf

# Synchronize /Info and XMP metadata streams
rupdf validate --fix-metadata -o synced.pdf report.pdf

# Convert an existing PDF to PDF/A-2b with custom ICC profile and report
rupdf pdfa --level 2b --title "Annual Report" --lang en-US -o archive.pdf report.pdf

# Guided PDF/UA remediation workflow (exits 3 with todo.json if human alt text is needed)
rupdf pdfua --level 1 --lang en-US --title "Annual Report" \
  --report todo.json -o tagged.pdf untagged.pdf
rupdf pdfua --level 1 --answers todo.json -o accessible.pdf tagged.pdf

# Inspect or manually edit tags (merge, split, resize, stamp, redact, sign, encrypt keep tags)
rupdf tag --dump accessible.pdf
```

### Rust API

```rust
use rupdf::{Conformance, Document, PdfALevel, PdfUaLevel, validate_pdf_detailed};

let doc = Document::open("archive.pdf")?;
let target = Conformance {
    pdf_a: Some(PdfALevel::A2b),
    pdf_ua: Some(PdfUaLevel::Ua1),
};
let report = validate_pdf_detailed(&doc, target)?;
if !report.is_valid() {
    for v in &report.conformance.violations {
        eprintln!("[{} {}] {}", v.standard, v.clause, v.message);
    }
}
```

---

## PDF/X Prepress Output

Prepare and validate **PDF/X-1a**, **PDF/X-3**, and **PDF/X-4** files with `/OutputIntents` (`GTS_PDFX`), custom CMYK ICC profiles, `/Trapped` flags, and per-page ink-coverage analysis (`rupdf info --ink`):

```bash
# Prepare a PDF/X-4 prepress file with a custom CMYK profile
rupdf pdfx --level 4 --icc FOGRA39.icc --condition "FOGRA39" --trapped false \
  -o press.pdf layout.pdf

# Inspect per-page CMYK ink coverage and peak Total Area Coverage (TAC)
rupdf info --ink --ink-dpi 150 --json press.pdf

# Validate against PDF/X-4
rupdf validate --level pdfx-4 press.pdf
```

---

## Digital Signatures (PAdES / PKCS#7, Ed25519 & LTV)

RuPDF implements pure-Rust cryptographic signing and verification (ISO 32000-2 §12.8 and ETSI EN 319 142-1):

- **Secure defaults:** New signatures default to **SHA-256** (`PAdES B-B`). Legacy SHA-1 signatures are verified with a warning and **refused** for creating new signatures. Visible signature widgets (`--visible`) embed a subsetted font into `/AP /N` so signing a PDF/A-2b file preserves PDF/A-2b conformance. Signing with an expired or not-yet-valid certificate emits a structured warning (and exits `3` when `--strict-warnings` is active).
- **Profiles (`--level`):** `cms`, `b-b` (default), `b-t` (RFC 3161 timestamp), `b-lt` (`/DSS` validation data), and `b-lta` (long-term archival document timestamp).
- **Algorithms & Signers:** PKCS#12 (`.pfx`/`.p12`) RSA/ECDSA, PureEdDSA **Ed25519** (`--ed25519`), or pluggable external HSM/KMS signing helpers (`--external-signer`).
- **Verification & Trust Anchors.** Verify byte-range coverage and certificate chains against PEM roots (`--ca`) or EU Trusted Lists (`--lotl`). Supply offline CRL/OCSP files (`--crl`, `--ocsp-response`) or opt into live fetches (`--aia`, `--revocation`).
- **DocMDP & ISO/TS 32004 `/MAC`:** Apply DocMDP certification levels (`--certify 1|2|3`) and embed/verify ISO/TS 32004 integrity MAC codes (`--mac-embed`, `--mac-verify`).

```bash
# Sign with a PKCS#12 certificate as PAdES B-T with a live TSA and visible widget
rupdf sign -s signer.pfx -P "cert-pass" \
  --level b-t --tsa https://tsa.example.org \
  --field "ApprovalSig" --reason "Approved" --location "Berlin" \
  --visible "1:36,36,220,90" \
  -o signed.pdf contract.pdf

# Verify signatures against trusted CA roots (exits 0 valid, 3 invalid)
rupdf sign -v --ca roots.pem --json signed.pdf
```

---

## Encryption & Permissions

RuPDF reads and writes all standard PDF encryption revisions plus modern PDF 2.0 extensions:

| Method (`-E`) | Specification | Notes |
|---|---|---|
| `rc4-40` | PDF 1.1 (R2) | Legacy compatibility only |
| `rc4-128` | PDF 1.4 (R3) | Legacy 128-bit RC4 |
| `aes-128` | PDF 1.6 (R4) | 128-bit AES-CBC |
| `aes-256` | PDF 2.0 (R6) | **Recommended** password encryption (ISO 32000-2 §7.6.4). Automatic default when `-U` or `-O` is supplied without `-E` |
| `aes-256-gcm` | ISO/TS 32003 | Authenticated AES-256-GCM encryption *(experimental PDF 2.0 extension, see interoperability note below)* |
| `--pubsec-cert` / `--pubsec-key` | ISO 32000-2 `/PubSec` | X.509 public-key certificate encryption & RSA recipient decryption |
| `--protect-password` (`attach`) | `/EFF` (`/AuthEvent /EFOpen`) | Encrypt individual embedded attachments with AES-256-CBC |

!!! warning "`aes-256-gcm` Interoperability Caveat"
    `aes-256-gcm` (ISO/TS 32003) is a newer PDF 2.0 extension that many established third-party PDF engines (including `qpdf`, PDFium, and MuPDF) cannot open yet. Use **`-E aes-256`** (or pass `-U`/`-O` without `-E`, which defaults safely to `aes-256`) whenever files must open across arbitrary viewers.

```bash
# Encrypt with AES-256 (R6), separate passwords, and print-only permissions (keeps screen-reader access)
rupdf clean -E aes-256 -U "reader123" -O "owner456" -P print \
  contract.pdf protected.pdf

# Passing -U/-O without -E automatically defaults to aes-256 (never silently writes an open file)
rupdf clean -U "reader123" contract.pdf protected-default.pdf

# Decrypt a PDF (requires password via -p)
rupdf clean -D -p "owner456" protected.pdf decrypted.pdf
```

---

## True Content-Stream Redaction

Drawing a black rectangle over sensitive text in a PDF does **not** remove the underlying characters. Anyone can still copy or extract them. RuPDF's **`redact`** engine performs **true redaction** (`rupdf_pdf::protect::redact`):

- Parses and rewrites page content streams, splitting text runs (`Tj`/`TJ`) and removing glyph operators that intersect redaction areas.
- Scrubs intersecting pixels inside raster images, blackening redacted regions in the decoded image data rather than merely overlaying vector shapes. It also removes intersecting vector paths and annotations, and warns when a redacted image XObject is shared across pages.
- Normalizes straight/curly apostrophes &amp; quotes (`'`/`’`/`‘`, `"`/`“`/`”`), dash variants (`-`/`–`/`—`/`‐`), wide letter spacing, and soft hyphens (`U+00AD`) during pattern search. Also scrubs signature `/Reason`, article `/Title`, `/URI /Base`, `/Collection` schema/item fields, OCG layer names, page labels, and metadata substrings.
- Inspects and warns loudly about embedded attachments across `/Names/EmbeddedFiles`, `/FileAttachment` annotations, and document or page `/AF` associated files (`uninspected_attachments` in stderr and JSON, naming `rupdf attach --remove <name>`). Pass **`--scrub-attachments`** to remove **every** embedded attachment (text, Word/Office, zip, gzip, PDF, and image files). The CLI returns exit code **`3`** if `0` matches occur (without `--allow-empty`) or if uninspected attachments remain.
- Runs a **mandatory post-save re-open verification scan** (`verify_redacted_bytes`) across every PDF string, every non-standard PDF Name, decoded indirect streams (`UTF-8`, `UTF-16BE/LE`, `Latin-1`), and raw image streams. If any redacted term survives, the CLI deletes the output file and fails with **exit code `1`** (refused). Exit code **`3`** is returned when zero matches occur (without `--allow-empty`) or when uninspected attachments remain without `--scrub-attachments`.
- Supports dry-run previews (`--preview`), literal text (`--text`), regular expressions (`--regex`), built-in **PII detectors** (`--pii email,card,ssn,phone,iban,ipv4,all`), explicit page coordinates (`--rect`), optional overlay text (`--overlay`), and metadata stripping (`strip_metadata`).

```bash
# 1. Preview all matched PII regions without modifying the file
rupdf redact --pii email,ssn,card --preview --json statement.pdf

# 2. Permanently scrub matches, a custom phrase, and embedded attachments
rupdf redact --pii all --text "Project Falcon" --scrub-attachments \
  --overlay "[REDACTED]" -o statement-redacted.pdf statement.pdf
```

---

## Electronic Invoices (Factur-X / ZUGFeRD) & PDF Portfolios

Embed and inspect structured XML invoices compliant with **Factur-X**, **ZUGFeRD 1/2**, **XRechnung**, and **Order-X** (automatically wiring `/Names /EmbeddedFiles`, catalog `/AF` with `/AFRelationship`, and XMP metadata), and manage PDF Portfolios (`/Collection`):

```bash
# Embed a Factur-X EN 16931 invoice XML
rupdf attach --embed-invoice factur-x.xml \
  --invoice-standard factur-x --invoice-profile en16931 \
  -o invoice-fx.pdf invoice.pdf

# Inspect the embedded invoice metadata
rupdf info -Z --json invoice-fx.pdf

# Attach arbitrary supporting data as a catalog /AF Data entry
rupdf attach -a ledger.csv --mime text/csv --af Data --desc "Line items" \
  -o bundle.pdf invoice-fx.pdf

# Configure PDF Portfolio view layout
rupdf attach --portfolio details -o portfolio.pdf bundle.pdf
```
