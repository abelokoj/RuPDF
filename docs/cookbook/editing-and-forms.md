# Editing, Forms, Stamps, Redaction & Signing Recipes

All PDF mutations in RuPDF operate on immutable snapshots (`PdfFile` + `Edit`), keeping prior versions valid for undo/redo (`History`) and incremental saves.

---

## Create, Merge, Collate & Split PDFs

### Create a PDF from Text Directives

Write a simple markup file (`page1.txt`):

```text
%%MediaBox 0 0 595 842
%%Font F1 Helvetica
0.85 0.17 0.17 rg
36 760 523 4 re f
0 0 0 rg
BT /F1 20 Tf 36 780 Td (RuPDF Quarterly Memo) Tj ET
```

Compile it to a compressed, deterministic PDF:

```bash
rupdf create --deterministic -o memo.pdf page1.txt
```

### Merge & Duplex Scan Collation

```bash
# Merge specific page ranges from multiple PDFs
rupdf merge -z -gggg -o combined.pdf cover.pdf 1 report.pdf 1-10 appendix.pdf r2-r1

# Collate simplex front scans (odd pages) with reversed back scans (even pages)
rupdf merge --collate --reverse-second -o duplex.pdf fronts.pdf backs.pdf
```

### Split by Count, Bookmarks, or Byte Size

```bash
# Split into 5-page chunks
rupdf split --every 5 --output-dir parts/ --prefix section report.pdf

# Split at top-level bookmarks (depth 1)
rupdf split --bookmarks 1 --output-dir chapters/ book.pdf

# Split so no part exceeds 2 MiB (e.g. email attachment limits)
rupdf split --max-bytes 2M --output-dir chunks/ huge.pdf
```

---

## Clean, Optimize, Subset & Linearize

```bash
# Maximum lossless optimization: dedup streams (-gggg), Flate (-z), object streams,
# re-subset embedded fonts (-S), and linearize for fast web view (-l)
rupdf clean -gggg -z -S -l --object-streams input.pdf optimized.pdf

# Downsample high-res images above 225 DPI to 150 DPI and recompress lossy photos at JPEG Q=82
rupdf clean -gggg -z --downsample-dpi 150 --jpeg-quality 82 \
  --recompress-images-when smaller scan-heavy.pdf web-ready.pdf

# Verify ISO 32000-2 Annex F linearization (exits 0 if linearized, 3 otherwise)
rupdf json --check-linearization optimized.pdf
```

---

## AcroForm Filling, `multifill` & FDF/XFDF Exchange

### Batch-Filling AcroForms from CSV/JSON (`multifill`)

Given a CSV file (`recipients.csv`):

```csv
full_name,account_id,approved_date
Ada Lovelace,ACC-001,2026-12-29
Grace Hopper,ACC-002,2026-12-29
```

Generate flattened, individualized PDFs in one pass:

```bash
rupdf multifill -d recipients.csv -o output/letter-%03d.pdf --flatten --strict template.pdf
```

### Export & Import FDF / XFDF

```bash
# Export AcroForm fields and annotations to XML XFDF
rupdf form --xfdf -e -o form-data.xfdf filled.pdf

# Import XFDF values into a fresh template PDF
rupdf form --xfdf -i form-data.xfdf -o populated.pdf blank-template.pdf

# Flatten filled widgets and annotations permanently into page graphics
rupdf bake -o flattened.pdf populated.pdf
```

---

## Editing Page Objects, Annotations & Links

```bash
# Replace text across pages 1-3
rupdf edit replace-text --find "DRAFT" --replace "FINAL" --pages 1-3 -o final.pdf draft.pdf

# Insert wrapped text or a styled HTML box onto page 1
rupdf edit insert-text --text "Approved by Legal" --x 36 --y 780 --size 10 --page 1 -o noted.pdf final.pdf

# Auto-detect URLs & email addresses and turn them into clickable /Link URI annotations
rupdf edit autolink -o linked.pdf noted.pdf

# Create and toggle Optional Content Group (OCG) layers
rupdf edit layers --create "Confidential Overlay" --hidden -o layered.pdf linked.pdf
```

---

## Removable Stamps, Watermarks & Bates Numbering

RuPDF tags every stamp with a structured identifier so stamps, watermarks, headers/footers, and Bates numbers can be inspected (`--list`) or cleanly removed later (`--remove`) without harming original page content:

```bash
# Diagonal semi-transparent watermark placed behind existing page content
rupdf stamp --text "CONFIDENTIAL" --underlay --opacity 0.18 --rotation 45 \
  --font-size 64 --color "#D92B2B" --anchor center --id wm-conf \
  -o watermarked.pdf contract.pdf

# Add 6-digit sequential Bates numbers in the bottom-right corner
rupdf stamp --bates "PROD-" --bates-digits 6 --bates-start 1001 \
  --anchor bottom-right --font-size 9 \
  -o bates.pdf watermarked.pdf

# Add three-zone header & footer (left|center|right), keeping bottom-right clear for Bates numbers
rupdf stamp --header "Acme Corp||Confidential" --footer "2026|Page {page} of {pages}|" \
  -o paginated.pdf bates.pdf

# List and later remove just the watermark while keeping Bates numbers
rupdf stamp --list paginated.pdf
rupdf stamp --remove wm-conf -o clean-bates.pdf paginated.pdf
```

---

## True Content-Stream Redaction

```bash
# Step 1: Audit matches with --preview (does not modify the PDF)
rupdf redact --pii email,ssn,card --regex "ACCT-[0-9]{8}" --preview --json disclosure.pdf

# Step 2: Permanently scrub matched text/image pixels, remove embedded attachments,
# and burn overlay text (exits 1 if surviving text is detected, 3 on zero matches or uninspected attachments)
rupdf redact --pii email,ssn,card --regex "ACCT-[0-9]{8}" --scrub-attachments \
  --overlay "[REDACTED]" -o disclosure-safe.pdf disclosure.pdf
```

---

## Signing & Archival PDF/A Conversion Pipeline

When producing long-term archival signed records, **convert to PDF/A first**, validate conformance, and **sign last**. Signing appends an incremental update so byte-range digests cover the final archival bytes. Starting in `v0.1.0-beta.3`, visible signature appearances (`--visible`) embed a subsetted font automatically so the signed file stays PDF/A-2b conformant and passes `veraPDF 2b`:

```bash
# 1. Convert to PDF/A-2b and verify zero violations
rupdf pdfa --level 2b --title "Executed MSA" --lang en-US -o msa-pdfa.pdf msa.pdf
rupdf validate --pdfa 2b msa-pdfa.pdf

# 2. Apply a PAdES B-T SHA-256 digital signature with timestamp and visible widget
rupdf sign -s corp-signer.pfx -P "$CERT_PASS" \
  --level b-t --tsa https://tsa.example.org \
  --reason "Contract Execution" --visible "1:36,36,240,90" \
  -o msa-signed.pdf msa-pdfa.pdf

# 3. Verify cryptographic validity and preserved PDF/A-2b conformance
rupdf sign -v --ca corp-ca.pem msa-signed.pdf
rupdf validate --pdfa 2b msa-signed.pdf
```
