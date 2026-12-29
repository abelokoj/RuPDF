import { ColorSpace, Document, Matrix, RenderPool, initRuPdf, version } from "@rupdf/wasm";

const THEME_STORAGE_KEY = "rupdf.webviewer.theme";
const MIN_SCALE = 0.25;
const MAX_SCALE = 4.0;
const ZOOM_STEPS = [0.5, 0.75, 1, 1.25, 1.5, 2, 3];

const dom = {
  btnThumbs: document.getElementById("btn-thumbs"),
  btnOpen: document.getElementById("btn-open"),
  btnEmptyOpen: document.getElementById("btn-empty-open"),
  btnSample: document.getElementById("btn-sample"),
  fileInput: document.getElementById("file-input"),
  btnPrev: document.getElementById("btn-prev"),
  btnNext: document.getElementById("btn-next"),
  pageInput: document.getElementById("page-input"),
  pageCount: document.getElementById("page-count"),
  btnZoomOut: document.getElementById("btn-zoom-out"),
  btnZoomIn: document.getElementById("btn-zoom-in"),
  zoomSelect: document.getElementById("zoom-select"),
  btnFitWidth: document.getElementById("btn-fit-width"),
  btnFitPage: document.getElementById("btn-fit-page"),
  searchInput: document.getElementById("search-input"),
  searchStatus: document.getElementById("search-status"),
  btnSearchPrev: document.getElementById("btn-search-prev"),
  btnSearchNext: document.getElementById("btn-search-next"),
  btnCopyText: document.getElementById("btn-copy-text"),
  btnDownloadPng: document.getElementById("btn-download-png"),
  btnInspector: document.getElementById("btn-inspector"),
  btnTheme: document.getElementById("btn-theme"),
  iconThemeDark: document.getElementById("icon-theme-dark"),
  iconThemeLight: document.getElementById("icon-theme-light"),
  thumbRail: document.getElementById("thumb-rail"),
  railBadge: document.getElementById("rail-badge"),
  thumbList: document.getElementById("thumb-list"),
  stage: document.getElementById("stage"),
  dropOverlay: document.getElementById("drop-overlay"),
  emptyState: document.getElementById("empty-state"),
  viewportScroll: document.getElementById("viewport-scroll"),
  pageFrame: document.getElementById("page-frame"),
  pageCanvas: document.getElementById("page-canvas"),
  highlightLayer: document.getElementById("highlight-layer"),
  renderSpinner: document.getElementById("render-spinner"),
  inspectorDrawer: document.getElementById("inspector-drawer"),
  drawerTabs: Array.from(document.querySelectorAll(".drawer-tab")),
  panelMetadata: document.getElementById("panel-metadata"),
  panelOutline: document.getElementById("panel-outline"),
  panelText: document.getElementById("panel-text"),
  metadataList: document.getElementById("metadata-list"),
  outlineTree: document.getElementById("outline-tree"),
  textFormatSelect: document.getElementById("text-format-select"),
  btnDrawerCopy: document.getElementById("btn-drawer-copy"),
  extractedText: document.getElementById("extracted-text"),
  statusFile: document.getElementById("status-file"),
  statusFormat: document.getElementById("status-format"),
  statusDims: document.getElementById("status-dims"),
  statusTiming: document.getElementById("status-timing"),
  statusEngine: document.getElementById("status-engine"),
  passwordDialog: document.getElementById("password-dialog"),
  passwordForm: document.getElementById("password-form"),
  passwordInput: document.getElementById("password-input"),
  passwordError: document.getElementById("password-error"),
  btnPasswordCancel: document.getElementById("btn-password-cancel"),
  toast: document.getElementById("toast"),
};

const state = {
  engineReady: false,
  pool: null,
  poolWorkers: 0,
  doc: null,
  poolDocId: null,
  fileName: "",
  fileSize: 0,
  pageCount: 0,
  currentPage: 0,
  scale: 1.0,
  pageBounds: { width: 612, height: 792, x0: 0, y0: 0 },
  renderSeq: 0,
  thumbToken: 0,
  searchQuery: "",
  searchHits: [], // Array<{ page: number, quads: Quad[] }>
  activeHitIndex: -1,
  activeTab: "metadata",
  toastTimer: null,
  dragDepth: 0,
};

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------

function applyTheme(theme) {
  document.documentElement.dataset.theme = theme;
  const isDark = theme === "dark";
  dom.iconThemeDark.hidden = isDark;
  dom.iconThemeLight.hidden = !isDark;
  dom.btnTheme.setAttribute("aria-pressed", String(isDark));
}

function initTheme() {
  const saved = window.localStorage.getItem(THEME_STORAGE_KEY);
  if (saved === "light" || saved === "dark") {
    applyTheme(saved);
    return;
  }
  const prefersDark = window.matchMedia?.("(prefers-color-scheme: dark)").matches ?? false;
  applyTheme(prefersDark ? "dark" : "light");
}

function toggleTheme() {
  const next = document.documentElement.dataset.theme === "dark" ? "light" : "dark";
  applyTheme(next);
  window.localStorage.setItem(THEME_STORAGE_KEY, next);
}

// ---------------------------------------------------------------------------
// Notifications & Formatting
// ---------------------------------------------------------------------------

function showToast(message) {
  dom.toast.textContent = message;
  dom.toast.hidden = false;
  if (state.toastTimer !== null) {
    window.clearTimeout(state.toastTimer);
  }
  state.toastTimer = window.setTimeout(() => {
    dom.toast.hidden = true;
    state.toastTimer = null;
  }, 2600);
}

function formatBytes(bytes) {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

// ---------------------------------------------------------------------------
// Engine & RenderPool Lifecycle
// ---------------------------------------------------------------------------

async function ensureEngine() {
  if (state.engineReady) return;
  dom.statusEngine.textContent = "Loading WASM…";
  await initRuPdf();
  const ver = version();

  if (typeof Worker !== "undefined") {
    try {
      const threads = Math.max(1, Math.min(4, navigator.hardwareConcurrency || 2));
      const pool = new RenderPool({ concurrency: threads });
      await pool.init();
      state.pool = pool;
      state.poolWorkers = pool.size;
    } catch {
      // Fall back cleanly to main-thread WASM rendering if workers are blocked.
      state.pool = null;
      state.poolWorkers = 0;
    }
  }

  state.engineReady = true;
  dom.statusEngine.textContent =
    state.poolWorkers > 0
      ? `RuPDF ${ver} · ${state.poolWorkers} workers`
      : `RuPDF ${ver} · main thread`;
}

async function closeActiveDocument() {
  state.thumbToken++;
  state.renderSeq++;
  state.searchQuery = "";
  state.searchHits = [];
  state.activeHitIndex = -1;
  dom.searchInput.value = "";
  dom.searchStatus.textContent = "";
  dom.highlightLayer.replaceChildren();
  dom.thumbList.replaceChildren();

  if (state.pool && state.poolDocId) {
    const prevId = state.poolDocId;
    state.poolDocId = null;
    try {
      await state.pool.closeDocument(prevId);
    } catch {
      // Ignore worker cleanup errors during teardown.
    }
  }

  if (state.doc) {
    state.doc.destroy();
    state.doc = null;
  }
}

// ---------------------------------------------------------------------------
// Password Dialog
// ---------------------------------------------------------------------------

function promptForPassword(message = "Enter the password to open this document.") {
  return new Promise((resolve) => {
    dom.passwordInput.value = "";
    dom.passwordError.hidden = true;
    dom.passwordError.textContent = "";
    document.getElementById("password-message").textContent = message;

    const onSubmit = (ev) => {
      ev.preventDefault();
      cleanup();
      dom.passwordDialog.close();
      resolve(dom.passwordInput.value);
    };
    const onCancel = () => {
      cleanup();
      dom.passwordDialog.close();
      resolve(null);
    };
    const cleanup = () => {
      dom.passwordForm.removeEventListener("submit", onSubmit);
      dom.btnPasswordCancel.removeEventListener("click", onCancel);
      dom.passwordDialog.removeEventListener("cancel", onCancel);
    };

    dom.passwordForm.addEventListener("submit", onSubmit);
    dom.btnPasswordCancel.addEventListener("click", onCancel);
    dom.passwordDialog.addEventListener("cancel", onCancel);
    dom.passwordDialog.showModal();
    dom.passwordInput.focus();
  });
}

// ---------------------------------------------------------------------------
// Opening Documents
// ---------------------------------------------------------------------------

function setControlsEnabled(enabled) {
  dom.btnPrev.disabled = !enabled;
  dom.btnNext.disabled = !enabled;
  dom.pageInput.disabled = !enabled;
  dom.btnZoomOut.disabled = !enabled;
  dom.btnZoomIn.disabled = !enabled;
  dom.zoomSelect.disabled = !enabled;
  dom.btnFitWidth.disabled = !enabled;
  dom.btnFitPage.disabled = !enabled;
  dom.searchInput.disabled = !enabled;
  dom.btnCopyText.disabled = !enabled;
  dom.btnDownloadPng.disabled = !enabled;
  dom.btnSearchPrev.disabled = !enabled || state.searchHits.length === 0;
  dom.btnSearchNext.disabled = !enabled || state.searchHits.length === 0;
}

async function openBytes(bytes, fileName) {
  try {
    await ensureEngine();
    await closeActiveDocument();

    const doc = Document.openDocument(bytes, fileName);
    let password;
    if (doc.needsPassword()) {
      let promptMsg = `Enter the password to unlock ${fileName}.`;
      while (true) {
        const candidate = await promptForPassword(promptMsg);
        if (candidate === null) {
          doc.destroy();
          showToast("Document unlock cancelled");
          return;
        }
        if (doc.authenticatePassword(candidate)) {
          password = candidate;
          break;
        }
        promptMsg = "Incorrect password. Try again.";
      }
    }

    state.doc = doc;
    state.fileName = fileName;
    state.fileSize = bytes.byteLength;
    state.pageCount = doc.countPages();
    state.currentPage = 0;

    if (state.pool) {
      const opened = await state.pool.openDocument(bytes, { magic: fileName, password });
      state.poolDocId = opened.docId;
    }

    dom.emptyState.hidden = true;
    dom.viewportScroll.hidden = false;
    dom.pageCount.textContent = String(state.pageCount);
    dom.pageInput.max = String(Math.max(1, state.pageCount));
    dom.railBadge.textContent = String(state.pageCount);
    dom.statusFile.textContent = fileName;
    dom.statusFormat.textContent = doc.getFormat();

    setControlsEnabled(state.pageCount > 0);
    populateMetadata();
    populateOutline();
    buildThumbnailPlaceholders();

    if (state.pageCount > 0) {
      await fitToWidth();
      void renderThumbnailsProgressive(state.thumbToken);
    }
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    showToast(`Could not open ${fileName}: ${msg}`);
  }
}

async function openFile(file) {
  if (!file) return;
  const buf = await file.arrayBuffer();
  await openBytes(new Uint8Array(buf), file.name);
}

// ---------------------------------------------------------------------------
// Rendering
// ---------------------------------------------------------------------------

function syncZoomSelect() {
  const nearest = ZOOM_STEPS.find((z) => Math.abs(z - state.scale) < 0.015);
  let customOpt = dom.zoomSelect.querySelector("option[data-custom='true']");
  if (nearest !== undefined) {
    if (customOpt) customOpt.remove();
    dom.zoomSelect.value = String(nearest);
  } else {
    if (!customOpt) {
      customOpt = document.createElement("option");
      customOpt.dataset.custom = "true";
      dom.zoomSelect.appendChild(customOpt);
    }
    customOpt.value = String(state.scale);
    customOpt.textContent = `${Math.round(state.scale * 100)}%`;
    dom.zoomSelect.value = customOpt.value;
  }
}

function updateNavButtons() {
  dom.pageInput.value = String(state.currentPage + 1);
  dom.btnPrev.disabled = !state.doc || state.currentPage <= 0;
  dom.btnNext.disabled = !state.doc || state.currentPage >= state.pageCount - 1;

  for (const el of dom.thumbList.children) {
    const isActive = Number(el.dataset.page) === state.currentPage;
    el.classList.toggle("is-active", isActive);
    el.setAttribute("aria-selected", String(isActive));
    if (isActive) {
      el.scrollIntoView({ block: "nearest" });
    }
  }
}

function readPageBounds(pageIndex) {
  const page = state.doc.loadPage(pageIndex);
  try {
    const rect = page.getBounds();
    return { x0: rect.x0, y0: rect.y0, width: Math.max(1, rect.width), height: Math.max(1, rect.height) };
  } finally {
    page.destroy();
  }
}

async function renderCurrentPage() {
  if (!state.doc || state.pageCount === 0) return;

  const seq = ++state.renderSeq;
  const pageIndex = state.currentPage;
  const dpr = Math.min(window.devicePixelRatio || 1, 2.5);
  const pixelScale = state.scale * dpr;

  updateNavButtons();
  syncZoomSelect();
  dom.renderSpinner.hidden = false;

  const bounds = readPageBounds(pageIndex);
  state.pageBounds = bounds;
  const mmW = Math.round((bounds.width * 25.4) / 72);
  const mmH = Math.round((bounds.height * 25.4) / 72);
  dom.statusDims.textContent = `${Math.round(bounds.width)}×${Math.round(bounds.height)} pt (${mmW}×${mmH} mm)`;

  const startedAt = performance.now();
  try {
    let imageData;
    let width;
    let height;

    if (state.pool && state.poolDocId) {
      const rendered = await state.pool.renderPage(state.poolDocId, {
        pageIndex,
        scale: pixelScale,
        alpha: false,
        showExtras: true,
      });
      if (seq !== state.renderSeq) return;
      width = rendered.width;
      height = rendered.height;
      imageData = rendered.toImageData();
    } else {
      const page = state.doc.loadPage(pageIndex);
      try {
        const cs = ColorSpace.DeviceRGB;
        try {
          const pix = page.toPixmap(Matrix.scale(pixelScale), cs, false, true);
          try {
            width = pix.getWidth();
            height = pix.getHeight();
            imageData = pix.toImageData();
          } finally {
            pix.destroy();
          }
        } finally {
          cs.destroy();
        }
      } finally {
        page.destroy();
      }
      if (seq !== state.renderSeq) return;
    }

    const cssWidth = Math.max(1, Math.round(width / dpr));
    const cssHeight = Math.max(1, Math.round(height / dpr));

    dom.pageCanvas.width = width;
    dom.pageCanvas.height = height;
    dom.pageCanvas.style.width = `${cssWidth}px`;
    dom.pageCanvas.style.height = `${cssHeight}px`;

    const ctx = dom.pageCanvas.getContext("2d");
    ctx.putImageData(imageData, 0, 0);

    const elapsed = (performance.now() - startedAt).toFixed(1);
    dom.statusTiming.textContent = `Rendered in ${elapsed} ms`;

    renderSearchHighlights(cssWidth, cssHeight);
    if (!dom.inspectorDrawer.hidden && state.activeTab === "text") {
      void refreshTextPanel();
    }
  } catch (err) {
    if (seq === state.renderSeq) {
      showToast(`Render failed: ${err instanceof Error ? err.message : String(err)}`);
    }
  } finally {
    if (seq === state.renderSeq) {
      dom.renderSpinner.hidden = true;
    }
  }
}

async function fitToWidth() {
  if (!state.doc || state.pageCount === 0) return;
  const bounds = readPageBounds(state.currentPage);
  const availWidth = Math.max(240, dom.viewportScroll.clientWidth - 56);
  state.scale = clampScale(availWidth / bounds.width);
  await renderCurrentPage();
}

async function fitToPage() {
  if (!state.doc || state.pageCount === 0) return;
  const bounds = readPageBounds(state.currentPage);
  const availWidth = Math.max(240, dom.viewportScroll.clientWidth - 56);
  const availHeight = Math.max(240, dom.viewportScroll.clientHeight - 56);
  state.scale = clampScale(Math.min(availWidth / bounds.width, availHeight / bounds.height));
  await renderCurrentPage();
}

function clampScale(value) {
  return Math.max(MIN_SCALE, Math.min(MAX_SCALE, value));
}

async function goToPage(index) {
  if (!state.doc || state.pageCount === 0) return;
  const clamped = Math.max(0, Math.min(state.pageCount - 1, index));
  if (clamped === state.currentPage && dom.pageCanvas.width > 0) {
    updateNavButtons();
    return;
  }
  state.currentPage = clamped;
  await renderCurrentPage();
}

// ---------------------------------------------------------------------------
// Thumbnails (Background Worker Pool)
// ---------------------------------------------------------------------------

function buildThumbnailPlaceholders() {
  const frag = document.createDocumentFragment();
  for (let i = 0; i < state.pageCount; i++) {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "thumb-item";
    btn.dataset.page = String(i);
    btn.setAttribute("role", "option");
    btn.setAttribute("aria-selected", String(i === state.currentPage));

    const canvas = document.createElement("canvas");
    canvas.width = 128;
    canvas.height = 166;
    const label = document.createElement("span");
    label.className = "thumb-label";
    label.textContent = String(i + 1);

    btn.append(canvas, label);
    btn.addEventListener("click", () => void goToPage(i));
    frag.appendChild(btn);
  }
  dom.thumbList.replaceChildren(frag);
}

async function renderThumbnailsProgressive(token) {
  const batchSize = Math.max(2, state.poolWorkers || 2);
  for (let start = 0; start < state.pageCount; start += batchSize) {
    if (token !== state.thumbToken || !state.doc) return;
    const indices = [];
    for (let i = start; i < Math.min(state.pageCount, start + batchSize); i++) {
      indices.push(i);
    }

    if (state.pool && state.poolDocId) {
      const results = await state.pool.renderPages(state.poolDocId, indices, {
        scale: 0.24,
        alpha: false,
        showExtras: true,
      });
      if (token !== state.thumbToken) return;
      for (const res of results) {
        paintThumbnailCanvas(res.pageIndex, res.width, res.height, res.toImageData());
      }
    } else {
      for (const pageIndex of indices) {
        if (token !== state.thumbToken || !state.doc) return;
        const page = state.doc.loadPage(pageIndex);
        try {
          const cs = ColorSpace.DeviceRGB;
          try {
            const pix = page.toPixmap(Matrix.scale(0.24), cs, false, true);
            try {
              paintThumbnailCanvas(pageIndex, pix.getWidth(), pix.getHeight(), pix.toImageData());
            } finally {
              pix.destroy();
            }
          } finally {
            cs.destroy();
          }
        } finally {
          page.destroy();
        }
      }
    }
  }
}

function paintThumbnailCanvas(pageIndex, width, height, imageData) {
  const item = dom.thumbList.children[pageIndex];
  if (!item) return;
  const canvas = item.querySelector("canvas");
  if (!canvas) return;
  canvas.width = width;
  canvas.height = height;
  const ctx = canvas.getContext("2d");
  ctx.putImageData(imageData, 0, 0);
}

// ---------------------------------------------------------------------------
// Search & Highlights
// ---------------------------------------------------------------------------

async function runSearch(query) {
  const needle = query.trim();
  state.searchQuery = needle;
  state.searchHits = [];
  state.activeHitIndex = -1;

  if (!state.doc || !needle) {
    dom.searchStatus.textContent = "";
    dom.btnSearchPrev.disabled = true;
    dom.btnSearchNext.disabled = true;
    dom.highlightLayer.replaceChildren();
    return;
  }

  dom.searchStatus.textContent = "…";
  try {
    const flatHits = [];
    if (state.pool && state.poolDocId) {
      const pageHits = await state.pool.searchAll(state.poolDocId, needle);
      for (const entry of pageHits) {
        for (const quadGroup of entry.quads) {
          flatHits.push({ page: entry.page, quads: quadGroup });
        }
      }
    } else {
      const all = state.doc.searchAll(needle, true, false);
      for (const hit of all) {
        flatHits.push({ page: hit.page, quads: hit.quads });
      }
    }

    if (needle !== state.searchQuery) return;
    state.searchHits = flatHits;
    const hasHits = flatHits.length > 0;
    dom.btnSearchPrev.disabled = !hasHits;
    dom.btnSearchNext.disabled = !hasHits;

    if (!hasHits) {
      dom.searchStatus.textContent = "0 / 0";
      dom.highlightLayer.replaceChildren();
      return;
    }

    const firstOnOrAfter = flatHits.findIndex((h) => h.page >= state.currentPage);
    state.activeHitIndex = firstOnOrAfter >= 0 ? firstOnOrAfter : 0;
    await focusActiveSearchHit();
  } catch (err) {
    dom.searchStatus.textContent = "";
    showToast(`Search failed: ${err instanceof Error ? err.message : String(err)}`);
  }
}

async function focusActiveSearchHit() {
  if (state.searchHits.length === 0 || state.activeHitIndex < 0) return;
  dom.searchStatus.textContent = `${state.activeHitIndex + 1} / ${state.searchHits.length}`;
  const hit = state.searchHits[state.activeHitIndex];
  if (hit.page !== state.currentPage) {
    await goToPage(hit.page);
  } else {
    const cssWidth = parseFloat(dom.pageCanvas.style.width) || dom.pageCanvas.clientWidth;
    const cssHeight = parseFloat(dom.pageCanvas.style.height) || dom.pageCanvas.clientHeight;
    renderSearchHighlights(cssWidth, cssHeight);
  }
}

function renderSearchHighlights(cssWidth, cssHeight) {
  dom.highlightLayer.replaceChildren();
  if (!state.searchHits.length || !cssWidth || !cssHeight) return;

  const { x0, y0, width, height } = state.pageBounds;
  const scaleX = cssWidth / width;
  const scaleY = cssHeight / height;
  const frag = document.createDocumentFragment();

  state.searchHits.forEach((hit, idx) => {
    if (hit.page !== state.currentPage) return;
    const isCurrent = idx === state.activeHitIndex;
    for (const quad of hit.quads) {
      const r = quad.toRect();
      const box = document.createElement("div");
      box.className = isCurrent ? "search-hit-rect is-current" : "search-hit-rect";
      box.style.left = `${(r.x0 - x0) * scaleX}px`;
      box.style.top = `${(r.y0 - y0) * scaleY}px`;
      box.style.width = `${Math.max(2, r.width * scaleX)}px`;
      box.style.height = `${Math.max(2, r.height * scaleY)}px`;
      frag.appendChild(box);
    }
  });

  dom.highlightLayer.appendChild(frag);
}

// ---------------------------------------------------------------------------
// Text Extraction, PNG Export, Metadata & Outline Drawer
// ---------------------------------------------------------------------------

async function extractPageText(pageIndex, format = "text") {
  if (!state.doc) return "";
  if (state.pool && state.poolDocId) {
    return state.pool.extractText(state.poolDocId, pageIndex, format);
  }
  const page = state.doc.loadPage(pageIndex);
  try {
    const st = page.toStructuredText();
    try {
      return format === "markdown" ? st.asMarkdown() : st.asText();
    } finally {
      st.destroy();
    }
  } finally {
    page.destroy();
  }
}

async function copyCurrentPageText(format = "text") {
  if (!state.doc) return;
  try {
    const text = await extractPageText(state.currentPage, format);
    if (!text.trim()) {
      showToast("No selectable text on this page");
      return;
    }
    await navigator.clipboard.writeText(text);
    showToast(`Copied page ${state.currentPage + 1} text`);
  } catch (err) {
    showToast(`Copy failed: ${err instanceof Error ? err.message : String(err)}`);
  }
}

async function refreshTextPanel() {
  if (!state.doc || state.pageCount === 0) {
    dom.extractedText.textContent = "";
    return;
  }
  dom.extractedText.textContent = "Extracting text…";
  try {
    const fmt = dom.textFormatSelect.value === "markdown" ? "markdown" : "text";
    const text = await extractPageText(state.currentPage, fmt);
    dom.extractedText.textContent = text.trim() ? text : "(No text detected on this page)";
  } catch (err) {
    dom.extractedText.textContent = `Extraction error: ${err instanceof Error ? err.message : String(err)}`;
  }
}

function downloadCurrentPagePng() {
  if (!state.doc || state.pageCount === 0) return;
  const pageIndex = state.currentPage;
  const exportScale = Math.max(2.0, state.scale);
  const page = state.doc.loadPage(pageIndex);
  try {
    const cs = ColorSpace.DeviceRGB;
    try {
      const pix = page.toPixmap(Matrix.scale(exportScale), cs, false, true);
      try {
        const pngBytes = pix.asPNG();
        const blob = new Blob([pngBytes], { type: "image/png" });
        const url = URL.createObjectURL(blob);
        const baseName = state.fileName.replace(/\.[^.]+$/, "") || "document";
        const outName = `${baseName}-page-${pageIndex + 1}.png`;
        const a = document.createElement("a");
        a.href = url;
        a.download = outName;
        a.click();
        window.setTimeout(() => URL.revokeObjectURL(url), 1000);
        showToast(`Saved ${outName}`);
      } finally {
        pix.destroy();
      }
    } finally {
      cs.destroy();
    }
  } catch (err) {
    showToast(`PNG export failed: ${err instanceof Error ? err.message : String(err)}`);
  } finally {
    page.destroy();
  }
}

function populateMetadata() {
  if (!state.doc) return;
  const entries = [
    ["File name", state.fileName],
    ["File size", formatBytes(state.fileSize)],
    ["Format", state.doc.getFormat()],
    ["Pages", String(state.pageCount)],
    ["Encrypted", state.doc.isEncrypted() ? "Yes" : "No"],
    ["Reflowable", state.doc.isReflowable() ? "Yes" : "No"],
    ["Title", state.doc.getMetaData("info:Title")],
    ["Author", state.doc.getMetaData("info:Author")],
    ["Subject", state.doc.getMetaData("info:Subject")],
    ["Keywords", state.doc.getMetaData("info:Keywords")],
    ["Creator", state.doc.getMetaData("info:Creator")],
    ["Producer", state.doc.getMetaData("info:Producer")],
    ["Created", state.doc.getMetaData("info:CreationDate")],
    ["Modified", state.doc.getMetaData("info:ModDate")],
  ];

  const frag = document.createDocumentFragment();
  for (const [label, value] of entries) {
    if (!value) continue;
    const row = document.createElement("div");
    row.className = "meta-row";
    const dt = document.createElement("dt");
    dt.textContent = label;
    const dd = document.createElement("dd");
    dd.textContent = value;
    if (label === "File size" || label === "Pages" || label === "Format") {
      dd.className = "mono";
    }
    row.append(dt, dd);
    frag.appendChild(row);
  }
  dom.metadataList.replaceChildren(frag);
}

function populateOutline() {
  dom.outlineTree.replaceChildren();
  if (!state.doc) return;

  let items = [];
  try {
    items = state.doc.loadOutline();
  } catch {
    items = [];
  }

  if (!items.length) {
    const empty = document.createElement("p");
    empty.className = "outline-empty";
    empty.textContent = "This document has no table of contents.";
    dom.outlineTree.appendChild(empty);
    return;
  }

  const frag = document.createDocumentFragment();
  const appendItems = (nodes, depth) => {
    for (const node of nodes) {
      const pageIdx = node.target?.page;
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "outline-btn";
      btn.style.paddingLeft = `${8 + depth * 14}px`;

      const title = document.createElement("span");
      title.textContent = node.title || "(Untitled)";
      btn.appendChild(title);

      if (typeof pageIdx === "number" && pageIdx >= 0) {
        const badge = document.createElement("span");
        badge.className = "outline-page";
        badge.textContent = String(pageIdx + 1);
        btn.appendChild(badge);
        btn.addEventListener("click", () => void goToPage(pageIdx));
      } else {
        btn.disabled = true;
      }

      frag.appendChild(btn);
      if (node.down?.length) {
        appendItems(node.down, depth + 1);
      }
    }
  };
  appendItems(items, 0);
  dom.outlineTree.appendChild(frag);
}

function selectDrawerTab(tabName) {
  state.activeTab = tabName;
  for (const tab of dom.drawerTabs) {
    const active = tab.dataset.tab === tabName;
    tab.classList.toggle("is-active", active);
    tab.setAttribute("aria-selected", String(active));
  }
  dom.panelMetadata.hidden = tabName !== "metadata";
  dom.panelOutline.hidden = tabName !== "outline";
  dom.panelText.hidden = tabName !== "text";

  if (tabName === "text" && state.doc) {
    void refreshTextPanel();
  }
}

// ---------------------------------------------------------------------------
// Built-In Sample 2-Page PDF (No external assets required)
// ---------------------------------------------------------------------------

function buildSamplePdfBytes() {
  const enc = new TextEncoder();
  const page1Stream = [
    "q",
    "0.78 0.29 0.19 rg",
    "56 720 500 4 re f",
    "0.09 0.11 0.14 rg",
    "BT /F1 26 Tf 56 680 Td (RuPDF WebViewer) Tj ET",
    "0.34 0.38 0.42 rg",
    "BT /F1 12 Tf 56 654 Td (Pure-Rust WebAssembly document engine with parallel Web Worker rendering.) Tj ET",
    "0.09 0.11 0.14 rg",
    "BT /F1 13 Tf 56 610 Td (Try these interactive controls:) Tj ET",
    "BT /F1 11 Tf 72 586 Td (- Search for 'WebAssembly' or 'RuPDF' in the toolbar search box.) Tj ET",
    "BT /F1 11 Tf 72 566 Td (- Switch between pages with the thumbnail rail or arrow keys.) Tj ET",
    "BT /F1 11 Tf 72 546 Td (- Copy page text, export a crisp PNG, or inspect document metadata.) Tj ET",
    "BT /F1 11 Tf 72 526 Td (- Drop any local PDF, EPUB, XPS, SVG, CBZ, or Office file onto this window.) Tj ET",
    "0.93 0.94 0.96 rg",
    "56 420 500 72 re f",
    "0.09 0.11 0.14 rg",
    "BT /F1 11 Tf 72 464 Td (Privacy note: every file is decoded and rasterized locally inside your browser.) Tj ET",
    "BT /F1 11 Tf 72 444 Td (Zero bytes are uploaded to any server. Page 1 of 2.) Tj ET",
    "Q",
  ].join("\n");

  const page2Stream = [
    "q",
    "0.78 0.29 0.19 rg",
    "56 720 500 4 re f",
    "0.09 0.11 0.14 rg",
    "BT /F1 22 Tf 56 682 Td (Page 2: Multi-Page Search & Export) Tj ET",
    "0.34 0.38 0.42 rg",
    "BT /F1 11.5 Tf 56 650 Td (RenderPool distributes page rendering and text search across dedicated Web Workers.) Tj ET",
    "BT /F1 11.5 Tf 56 628 Td (Search hits highlight in exact PDF coordinate space across every page.) Tj ET",
    "0.16 0.42 0.62 rg",
    "56 540 150 56 re f",
    "0.78 0.29 0.19 rg",
    "226 540 150 56 re f",
    "0.18 0.50 0.36 rg",
    "396 540 160 56 re f",
    "1 1 1 rg",
    "BT /F1 12 Tf 82 564 Td (Vector Paths) Tj ET",
    "BT /F1 12 Tf 252 564 Td (Text Search) Tj ET",
    "BT /F1 12 Tf 430 564 Td (PNG Export) Tj ET",
    "0.09 0.11 0.14 rg",
    "BT /F1 11 Tf 56 490 Td (Source repository: https://github.com/abelokoj/RuPDF) Tj ET",
    "Q",
  ].join("\n");

  const objects = [
    "1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n",
    "2 0 obj\n<< /Type /Pages /Kids [3 0 R 4 0 R] /Count 2 >>\nendobj\n",
    "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 6 0 R >>\nendobj\n",
    "4 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 5 0 R >> >> /Contents 7 0 R >>\nendobj\n",
    "5 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n",
    `6 0 obj\n<< /Length ${enc.encode(page1Stream).length} >>\nstream\n${page1Stream}\nendstream\nendobj\n`,
    `7 0 obj\n<< /Length ${enc.encode(page2Stream).length} >>\nstream\n${page2Stream}\nendstream\nendobj\n`,
    "8 0 obj\n<< /Title (RuPDF WebViewer Sample) /Author (RuPDF) /Subject (Interactive WebAssembly Demo) /Creator (RuPDF WebViewer) >>\nendobj\n",
  ];

  let out = "%PDF-1.4\n";
  const offsets = [0];
  for (const obj of objects) {
    offsets.push(enc.encode(out).length);
    out += obj;
  }
  const xrefPos = enc.encode(out).length;
  out += `xref\n0 ${objects.length + 1}\n0000000000 65535 f \n`;
  for (let i = 1; i < offsets.length; i++) {
    out += `${String(offsets[i]).padStart(10, "0")} 00000 n \n`;
  }
  out += `trailer\n<< /Size ${objects.length + 1} /Root 1 0 R /Info 8 0 R >>\nstartxref\n${xrefPos}\n%%EOF\n`;
  return enc.encode(out);
}

// ---------------------------------------------------------------------------
// Event Wiring
// ---------------------------------------------------------------------------

function bindEvents() {
  const triggerFilePicker = () => dom.fileInput.click();
  dom.btnOpen.addEventListener("click", triggerFilePicker);
  dom.btnEmptyOpen.addEventListener("click", triggerFilePicker);
  dom.fileInput.addEventListener("change", (ev) => {
    const file = ev.target.files?.[0];
    if (file) {
      void openFile(file);
      dom.fileInput.value = "";
    }
  });

  dom.btnSample.addEventListener("click", () => {
    void openBytes(buildSamplePdfBytes(), "rupdf-sample.pdf");
  });

  dom.btnPrev.addEventListener("click", () => void goToPage(state.currentPage - 1));
  dom.btnNext.addEventListener("click", () => void goToPage(state.currentPage + 1));
  dom.pageInput.addEventListener("change", () => {
    const target = Number.parseInt(dom.pageInput.value, 10);
    if (Number.isFinite(target)) {
      void goToPage(target - 1);
    }
  });

  dom.btnZoomOut.addEventListener("click", () => {
    state.scale = clampScale(Math.round((state.scale / 1.2) * 100) / 100);
    void renderCurrentPage();
  });
  dom.btnZoomIn.addEventListener("click", () => {
    state.scale = clampScale(Math.round((state.scale * 1.2) * 100) / 100);
    void renderCurrentPage();
  });
  dom.zoomSelect.addEventListener("change", () => {
    const parsed = Number.parseFloat(dom.zoomSelect.value);
    if (Number.isFinite(parsed)) {
      state.scale = clampScale(parsed);
      void renderCurrentPage();
    }
  });
  dom.btnFitWidth.addEventListener("click", () => void fitToWidth());
  dom.btnFitPage.addEventListener("click", () => void fitToPage());

  let searchDebounce = null;
  dom.searchInput.addEventListener("input", () => {
    if (searchDebounce !== null) window.clearTimeout(searchDebounce);
    searchDebounce = window.setTimeout(() => void runSearch(dom.searchInput.value), 180);
  });
  dom.searchInput.addEventListener("keydown", (ev) => {
    if (ev.key === "Enter" && state.searchHits.length > 0) {
      ev.preventDefault();
      const delta = ev.shiftKey ? -1 : 1;
      state.activeHitIndex = (state.activeHitIndex + delta + state.searchHits.length) % state.searchHits.length;
      void focusActiveSearchHit();
    }
  });
  dom.btnSearchPrev.addEventListener("click", () => {
    if (!state.searchHits.length) return;
    state.activeHitIndex = (state.activeHitIndex - 1 + state.searchHits.length) % state.searchHits.length;
    void focusActiveSearchHit();
  });
  dom.btnSearchNext.addEventListener("click", () => {
    if (!state.searchHits.length) return;
    state.activeHitIndex = (state.activeHitIndex + 1) % state.searchHits.length;
    void focusActiveSearchHit();
  });

  dom.btnCopyText.addEventListener("click", () => void copyCurrentPageText("text"));
  dom.btnDrawerCopy.addEventListener("click", () => {
    const fmt = dom.textFormatSelect.value === "markdown" ? "markdown" : "text";
    void copyCurrentPageText(fmt);
  });
  dom.textFormatSelect.addEventListener("change", () => void refreshTextPanel());
  dom.btnDownloadPng.addEventListener("click", downloadCurrentPagePng);

  dom.btnThumbs.addEventListener("click", () => {
    const nextHidden = !dom.thumbRail.hidden;
    dom.thumbRail.hidden = nextHidden;
    dom.btnThumbs.setAttribute("aria-pressed", String(!nextHidden));
  });

  dom.btnInspector.addEventListener("click", () => {
    const nextHidden = !dom.inspectorDrawer.hidden;
    dom.inspectorDrawer.hidden = nextHidden;
    dom.btnInspector.setAttribute("aria-pressed", String(!nextHidden));
    if (!nextHidden && state.activeTab === "text" && state.doc) {
      void refreshTextPanel();
    }
  });

  for (const tab of dom.drawerTabs) {
    tab.addEventListener("click", () => selectDrawerTab(tab.dataset.tab));
  }

  dom.btnTheme.addEventListener("click", toggleTheme);

  // Drag-and-drop anywhere in the window
  window.addEventListener("dragenter", (ev) => {
    if (!ev.dataTransfer?.types?.includes("Files")) return;
    ev.preventDefault();
    state.dragDepth++;
    dom.dropOverlay.hidden = false;
  });
  window.addEventListener("dragover", (ev) => {
    if (!ev.dataTransfer?.types?.includes("Files")) return;
    ev.preventDefault();
    ev.dataTransfer.dropEffect = "copy";
  });
  window.addEventListener("dragleave", () => {
    state.dragDepth = Math.max(0, state.dragDepth - 1);
    if (state.dragDepth === 0) {
      dom.dropOverlay.hidden = true;
    }
  });
  window.addEventListener("drop", (ev) => {
    ev.preventDefault();
    state.dragDepth = 0;
    dom.dropOverlay.hidden = true;
    const file = ev.dataTransfer?.files?.[0];
    if (file) {
      void openFile(file);
    }
  });

  // Ctrl/Cmd + Wheel zoom on document viewport
  dom.viewportScroll.addEventListener(
    "wheel",
    (ev) => {
      if (!(ev.ctrlKey || ev.metaKey) || !state.doc) return;
      ev.preventDefault();
      const factor = ev.deltaY < 0 ? 1.12 : 1 / 1.12;
      state.scale = clampScale(Math.round(state.scale * factor * 100) / 100);
      void renderCurrentPage();
    },
    { passive: false },
  );

  // Keyboard shortcuts
  window.addEventListener("keydown", (ev) => {
    const tag = document.activeElement?.tagName;
    const typing = tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT";

    if ((ev.ctrlKey || ev.metaKey) && ev.key.toLowerCase() === "f" && state.doc) {
      ev.preventDefault();
      dom.searchInput.focus();
      dom.searchInput.select();
      return;
    }
    if (ev.key === "Escape") {
      if (document.activeElement === dom.searchInput) {
        dom.searchInput.value = "";
        void runSearch("");
        dom.searchInput.blur();
      }
      return;
    }
    if (typing || !state.doc) return;

    if (ev.key === "ArrowLeft" || ev.key === "PageUp") {
      ev.preventDefault();
      void goToPage(state.currentPage - 1);
    } else if (ev.key === "ArrowRight" || ev.key === "PageDown") {
      ev.preventDefault();
      void goToPage(state.currentPage + 1);
    } else if (ev.key === "Home") {
      ev.preventDefault();
      void goToPage(0);
    } else if (ev.key === "End") {
      ev.preventDefault();
      void goToPage(state.pageCount - 1);
    } else if (ev.key === "+" || ev.key === "=") {
      ev.preventDefault();
      state.scale = clampScale(Math.round(state.scale * 1.2 * 100) / 100);
      void renderCurrentPage();
    } else if (ev.key === "-") {
      ev.preventDefault();
      state.scale = clampScale(Math.round((state.scale / 1.2) * 100) / 100);
      void renderCurrentPage();
    } else if (ev.key === "0") {
      ev.preventDefault();
      void fitToPage();
    } else if (ev.key === "/") {
      ev.preventDefault();
      dom.searchInput.focus();
    }
  });

  window.addEventListener("beforeunload", () => {
    if (state.doc) {
      state.doc.destroy();
      state.doc = null;
    }
    if (state.pool) {
      state.pool.destroy();
      state.pool = null;
    }
  });
}

initTheme();
bindEvents();
