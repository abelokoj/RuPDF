# Publishing to Read the Docs (and GitHub Pages)

This documentation portal is pre-configured for **Read the Docs (v2)** using **MkDocs** ([mkdocs.org](https://www.mkdocs.org/)) and **Material for MkDocs** ([squidfunk.github.io/mkdocs-material](https://squidfunk.github.io/mkdocs-material/)).

Because RuPDF is open source (`AGPL-3.0-or-later`), you can host unlimited versioned documentation for free on **Read the Docs Community** ([about.readthedocs.com/pricing](https://about.readthedocs.com/pricing/)), or deploy an ad-free static build directly to **GitHub Pages**.

---

## Step 1 — Repository Layout

The Read the Docs portal lives directly at the root of **[github.com/abelokoj/RuPDF](https://github.com/abelokoj/RuPDF)**:

- `.readthedocs.yaml` — Read the Docs v2 build specification (`ubuntu-24.04`, Python `3.12`)
- `mkdocs.yml` — Material for MkDocs configuration (`site_url: https://rupdf.readthedocs.io/`, `repo_url: https://github.com/abelokoj/RuPDF`)
- `docs/` — All 25 Markdown documentation pages, `docs/requirements.txt`, `docs/assets/`, and `docs/stylesheets/extra.css`

---

## Step 2 — Preview Locally with `mkdocs serve`

Install the pinned documentation dependencies (`docs/requirements.txt`) in a Python 3.12 virtual environment and verify the live site locally before pushing:

```bash
python -m venv .venv-docs
# Activate: .venv-docs\Scripts\Activate.ps1 (Windows) or source .venv-docs/bin/activate (Unix)
pip install -r docs/requirements.txt

# Build strictly to catch any broken anchors or config warnings
mkdocs build --strict

# Launch hot-reloading preview at http://127.0.0.1:8000/
mkdocs serve
```

---

## Step 3 — Connect Read the Docs Community (Free for Open Source)

RuPDF's `.readthedocs.yaml` already conforms to the [Read the Docs Configuration File v2 specification](https://docs.readthedocs.com/platform/stable/config-file/v2.html) (`ubuntu-24.04`, Python `3.12`, `mkdocs.yml`, `docs/requirements.txt`):

```yaml
version: 2

build:
  os: ubuntu-24.04
  tools:
    python: "3.12"

mkdocs:
  configuration: mkdocs.yml
  fail_on_warning: false

python:
  install:
    - requirements: docs/requirements.txt
```

### Connecting Your GitHub Repository

1. Push `.readthedocs.yaml`, `mkdocs.yml`, and `docs/` to your public GitHub repository.
2. Sign in to [readthedocs.org](https://readthedocs.org/) with your GitHub account.
3. Click **Add project** &rarr; select the RuPDF GitHub repository &rarr; keep the default branch (`main`).
4. Read the Docs automatically registers a GitHub webhook and triggers the first build using `.readthedocs.yaml`.
5. Once green, your documentation is live at `https://<project-slug>.readthedocs.io/`.

### Recommended Read the Docs Project Settings

- **Pull Request Previews:** Enable **Settings &rarr; Pull request previews** so every documentation PR gets an automatic live preview link in GitHub checks.
- **Versions & Releases:** Activate tagged releases (e.g. `v0.1.0`, `stable`, `latest`) under **Versions** so users can browse docs pinned to their installed RuPDF version.
- **Custom Domain & HTTPS:** Add a custom domain (such as `docs.rupdf.dev`) under **Settings &rarr; Domains** and create the corresponding `CNAME` DNS record pointing to `readthedocs.io` — Read the Docs provisions automatic Let's Encrypt TLS certificates.
- **Search & Redirects:** Read the Docs indexes every MkDocs page automatically and lets you add server-side page redirects under **Settings &rarr; Redirects** if you ever reorganize URLs.

---

## Optional Alternative — Zero-Ad GitHub Pages Workflow

Read the Docs Community is free for open source and displays ethical developer-focused ads ([Read the Docs Pricing](https://about.readthedocs.com/pricing/)). If you prefer completely ad-free static hosting directly on GitHub Pages alongside or instead of Read the Docs, add `.github/workflows/docs.yml`:

```yaml
name: Docs (GitHub Pages)

on:
  push:
    branches: [main]
    paths:
      - "docs/**"
      - "mkdocs.yml"
      - ".github/workflows/docs.yml"
  workflow_dispatch:

permissions:
  contents: read
  pages: write
  id-token: write

concurrency:
  group: pages
  cancel-in-progress: true

jobs:
  build-and-deploy:
    environment:
      name: github-pages
      url: ${{ steps.deployment.outputs.page_url }}
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-python@v5
        with:
          python-version: "3.12"
      - run: pip install -r docs/requirements.txt
      - run: mkdocs build --strict --site-dir site
      - uses: actions/upload-pages-artifact@v3
        with:
          path: site
      - id: deployment
        uses: actions/deploy-pages@v4
```

Then enable **Settings &rarr; Pages &rarr; Source: GitHub Actions** in your GitHub repository.
