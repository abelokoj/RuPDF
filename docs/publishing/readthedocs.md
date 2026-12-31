# Documentation Hosting (GitHub Pages & Read the Docs)

RuPDF's live documentation portal is hosted ad-free on **GitHub Pages** at **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)**. It is built automatically from `mkdocs.yml` using **MkDocs** ([mkdocs.org](https://www.mkdocs.org/)) and **Material for MkDocs** ([squidfunk.github.io/mkdocs-material](https://squidfunk.github.io/mkdocs-material/)).

The repository also retains a v2 `.readthedocs.yaml` configuration so forks or downstream maintainers can mirror the portal on **Read the Docs Community** ([about.readthedocs.com/pricing](https://about.readthedocs.com/pricing/)) if desired.

---

## Step 1: Repository Layout

The documentation site lives at the root of **[github.com/abelokoj/RuPDF](https://github.com/abelokoj/RuPDF)**:

- **`.github/workflows/docs.yml`.** Automated GitHub Pages build and deployment workflow (deploys on push to `main` and `workflow_dispatch`).
- **`mkdocs.yml`.** Material for MkDocs configuration (`site_url: https://abelokoj.github.io/RuPDF/`, `repo_url: https://github.com/abelokoj/RuPDF`).
- **`.readthedocs.yaml`.** Optional Read the Docs v2 mirror configuration (`ubuntu-24.04`, Python `3.12`).
- **`docs/`.** All 25 Markdown documentation pages, `docs/requirements.txt`, `docs/assets/`, and `docs/stylesheets/extra.css`.

---

## Step 2: Preview Locally with `mkdocs serve`

Install the pinned documentation dependencies (`docs/requirements.txt`) in a Python 3.12 virtual environment and verify the site locally before pushing:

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

## Step 3: Primary Deployment on GitHub Pages (`.github/workflows/docs.yml`)

RuPDF publishes directly to **[https://abelokoj.github.io/RuPDF/](https://abelokoj.github.io/RuPDF/)** via GitHub Actions with least-privilege permissions (`contents: read`, `pages: write`, `id-token: write`) and commit-pinned actions:

1. Push documentation updates under `docs/**` or `mkdocs.yml` to `main` (or trigger **Docs (GitHub Pages)** manually via **Actions &rarr; Run workflow**).
2. GitHub Actions installs `docs/requirements.txt`, runs `mkdocs build --strict --site-dir site`, uploads the static site artifact, and deploys to GitHub Pages.
3. In repository **Settings &rarr; Pages**, keep **Source** set to **GitHub Actions**.

---

## Optional Mirror: Read the Docs Community (`.readthedocs.yaml`)

RuPDF's `.readthedocs.yaml` conforms to the [Read the Docs Configuration File v2 specification](https://docs.readthedocs.com/platform/stable/config-file/v2.html) (`ubuntu-24.04`, Python `3.12`, `mkdocs.yml`, `docs/requirements.txt`):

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

To mirror RuPDF or a fork on Read the Docs:

1. Sign in to [readthedocs.org](https://readthedocs.org/) with your GitHub account.
2. Click **Add project**, select the repository, and keep the default branch (`main`).
3. Read the Docs registers a webhook and builds automatically from `.readthedocs.yaml`.
4. Optionally enable **Pull request previews**, tagged release versions (`v0.1.0-beta.5`, `stable`, `latest`), or a custom `CNAME` domain under **Settings**.
