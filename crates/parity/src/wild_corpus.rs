//! Three-way real-world PDF corpus runner (`RuPDF` vs `MuPDF` vs `PDFium`) via
//! `rupdf-parity wild-corpus`.
//!
//! Discovers up to `--max-files` PDFs recursively under `--dir`, evaluates every file across
//! `RuPDF` and any detected reference oracles (`MuPDF` / `PDFium`) using a bounded worker pool,
//! classifies bugs vs inter-oracle variance, and writes `wild-corpus.tsv` and `wild-summary.md`
//! into `--out-dir`. Exits non-zero only when `RuPDF` panics or crashes.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use crate::ci_bench::median_ms;
use crate::ci_report::{
    collect_numbered_raw_bytes, compute_psnr_stats, compute_text_stats, first_line, format_psnr,
    page_range_arg, parse_info_pages_line, parse_json_pages, parse_xml_page_count, sanitize_tsv,
};
use crate::program::{self, Ending, Pdfium, Program, Tool};
use crate::run;

/// Default rendering resolution for wild-corpus visual screening.
const DEFAULT_DPI: u32 = 72;
/// Default number of leading pages rendered and text-extracted per PDF.
const DEFAULT_SAMPLE_PAGES: usize = 1;
/// Default maximum number of PDFs processed in one run.
const DEFAULT_MAX_FILES: usize = 1200;
/// Default per-command timeout in seconds.
const DEFAULT_TIMEOUT_SECS: u64 = 15;
/// Default worker thread count.
const DEFAULT_JOBS: usize = 4;
/// Maximum input PDF size included in discovery (25 MiB).
const MAX_PDF_BYTES: u64 = 25 * 1024 * 1024;
/// Minimum `MuPDF` vs `PDFium` PSNR (dB) considered oracle visual agreement.
const ORACLE_VISUAL_AGREE_DB: f64 = 28.0;
/// `RuPDF` PSNR (dB) below which a visual discrepancy against agreeing oracles is a `VISUAL_BUG`.
const RUPDF_VISUAL_BUG_DB: f64 = 22.0;
/// Minimum `MuPDF` vs `PDFium` word similarity (%) considered oracle text agreement.
const ORACLE_TEXT_AGREE_PCT: f64 = 85.0;
/// `RuPDF` word similarity (%) below which a text discrepancy against agreeing oracles is a `TEXT_BUG`.
const RUPDF_TEXT_BUG_PCT: f64 = 65.0;
/// Progress reporting interval (number of files).
const PROGRESS_INTERVAL: usize = 100;

/// Parsed CLI options for `rupdf-parity wild-corpus`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct WildOptions {
    dir: PathBuf,
    out_dir: PathBuf,
    dpi: u32,
    sample_pages: usize,
    max_files: usize,
    timeout_secs: u64,
    jobs: usize,
    max_bugs: Option<usize>,
}

/// One discovered PDF input under `--dir`.
#[derive(Debug, Clone, PartialEq, Eq)]
struct DiscoveredPdf {
    rel_path: String,
    suite: String,
    abs_path: PathBuf,
    bytes: u64,
}

/// Classification bucket assigned to each wild-corpus PDF.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum DocClass {
    Panic,
    Timeout,
    OpenDiff,
    PageCountDiff,
    VisualBug,
    TextBug,
    EngineVariance,
    AllReject,
    Ok,
}

impl DocClass {
    const ALL: [Self; 9] = [
        Self::Panic,
        Self::Timeout,
        Self::OpenDiff,
        Self::PageCountDiff,
        Self::VisualBug,
        Self::TextBug,
        Self::EngineVariance,
        Self::AllReject,
        Self::Ok,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Panic => "PANIC",
            Self::Timeout => "TIMEOUT",
            Self::OpenDiff => "OPEN_DIFF",
            Self::PageCountDiff => "PAGE_COUNT_DIFF",
            Self::VisualBug => "VISUAL_BUG",
            Self::TextBug => "TEXT_BUG",
            Self::EngineVariance => "ENGINE_VARIANCE",
            Self::AllReject => "ALL_REJECT",
            Self::Ok => "OK",
        }
    }

    const fn description(self) -> &'static str {
        match self {
            Self::Panic => "RuPDF crashed or panicked",
            Self::Timeout => "RuPDF exceeded the per-file timeout",
            Self::OpenDiff => "MuPDF and PDFium both opened pages, but RuPDF did not",
            Self::PageCountDiff => "MuPDF and PDFium agreed on page count, but RuPDF disagreed",
            Self::VisualBug => "MuPDF and PDFium visually agreed, but RuPDF diverged",
            Self::TextBug => "MuPDF and PDFium agreed on extracted text, but RuPDF diverged",
            Self::EngineVariance => "MuPDF and PDFium also disagreed (expected engine variance)",
            Self::AllReject => "All 3 engines rejected or returned 0 pages (not a bug)",
            Self::Ok => "RuPDF agreed with both oracles on open, pages, render, and text",
        }
    }
}

/// Raw outcome of running one engine on a single PDF (dropped immediately after scoring).
#[derive(Debug, Default)]
struct EngineOutcome {
    pages: Option<usize>,
    draw_ms: Option<f64>,
    text_ms: Option<f64>,
    panicked: bool,
    timed_out: bool,
    draw_ok: bool,
    ppm: Vec<u8>,
    text: Option<Vec<u8>>,
    note: String,
}

/// Inputs to the pure 3-way document classifier.
#[derive(Debug, Clone, Copy)]
struct ClassifyInput {
    has_mutool: bool,
    has_pdfium: bool,
    rupdf_panicked: bool,
    rupdf_timed_out: bool,
    rupdf_pages: Option<usize>,
    mupdf_pages: Option<usize>,
    pdfium_pages: Option<usize>,
    rupdf_draw_ok: bool,
    mupdf_draw_ok: bool,
    pdfium_draw_ok: bool,
    psnr_ru_mu: Option<Option<f64>>,
    psnr_ru_pf: Option<Option<f64>>,
    psnr_mu_pf: Option<Option<f64>>,
    word_ru_mu: Option<f64>,
    word_ru_pf: Option<f64>,
    word_mu_pf: Option<f64>,
    /// True when `RuPDF`'s extracted text matches the oracles once whitespace is collapsed and
    /// `RuPDF` joined heavily single-letter-spaced (tracked) words that both oracles split apart
    /// (for example `"REASONS AND"` vs `"R E A S O N S A N D"`).
    tracking_improved: bool,
}

/// Compact per-file 3-way measurement record retained for TSV and Markdown summaries.
#[derive(Debug, Clone)]
struct FileMetrics {
    rel_path: String,
    suite: String,
    bytes: u64,
    class: DocClass,
    rupdf_pages: Option<usize>,
    mupdf_pages: Option<usize>,
    pdfium_pages: Option<usize>,
    psnr_ru_mu: Option<Option<f64>>,
    exact_ru_mu: Option<f64>,
    psnr_ru_pf: Option<Option<f64>>,
    exact_ru_pf: Option<f64>,
    psnr_mu_pf: Option<Option<f64>>,
    exact_mu_pf: Option<f64>,
    word_ru_mu: Option<f64>,
    word_ru_pf: Option<f64>,
    word_mu_pf: Option<f64>,
    rupdf_draw_ms: Option<f64>,
    mupdf_draw_ms: Option<f64>,
    pdfium_draw_ms: Option<f64>,
    rupdf_text_ms: Option<f64>,
    mupdf_text_ms: Option<f64>,
    pdfium_text_ms: Option<f64>,
    note: String,
}

struct WildContext<'a> {
    root: &'a Path,
    ours: &'a Tool,
    mutool: Option<&'a Tool>,
    pdfium: Option<&'a Pdfium>,
    dpi: u32,
    sample_pages: usize,
    timeout: Duration,
}

/// Runs `rupdf-parity wild-corpus` across a directory of real-world PDFs.
///
/// # Errors
///
/// Fails if CLI arguments are invalid, `--dir` cannot be read, `rupdf` is missing, outputs
/// cannot be written, or `RuPDF` panicked/crashed on one or more PDFs.
pub(crate) fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let started = Instant::now();
    let options = parse_args(root, args)?;
    fs::create_dir_all(&options.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", options.out_dir.display()))?;

    let ours = program::our_tool(root)?;
    let mutool = program::detect_mutool(root)?;
    let pdfium = program::detect_pdfium(root);

    let files = discover_pdfs(&options.dir, options.max_files)?;
    println!(
        "wild-corpus: discovered {} PDF(s) under {} (dpi={}, sample_pages={}, timeout={}s, jobs={}, rupdf={}, mutool={}, pdfium={})",
        files.len(),
        options.dir.display(),
        options.dpi,
        options.sample_pages,
        options.timeout_secs,
        options.jobs,
        ours.version(),
        mutool.as_ref().map_or("unavailable", Tool::version),
        pdfium.as_ref().map_or("unavailable", Pdfium::version),
    );

    let scratch_root = options.out_dir.join("wild-work");
    let _ = fs::remove_dir_all(&scratch_root);
    fs::create_dir_all(&scratch_root)
        .map_err(|err| format!("cannot create {}: {err}", scratch_root.display()))?;

    let ctx = WildContext {
        root,
        ours: &ours,
        mutool: mutool.as_ref(),
        pdfium: pdfium.as_ref(),
        dpi: options.dpi,
        sample_pages: options.sample_pages,
        timeout: Duration::from_secs(options.timeout_secs),
    };

    let results = evaluate_in_pool(&ctx, &files, &scratch_root, options.jobs);
    let _ = fs::remove_dir_all(&scratch_root);

    let tsv_path = options.out_dir.join("wild-corpus.tsv");
    let summary_path = options.out_dir.join("wild-summary.md");
    write_wild_tsv(&tsv_path, &results)?;
    write_wild_summary(&summary_path, &options, &ctx, started.elapsed(), &results)?;

    let mut counts: BTreeMap<DocClass, usize> = BTreeMap::new();
    for item in &results {
        *counts.entry(item.class).or_insert(0) += 1;
    }
    let panics = counts.get(&DocClass::Panic).copied().unwrap_or(0);
    let timeouts = counts.get(&DocClass::Timeout).copied().unwrap_or(0);
    let open_diffs = counts.get(&DocClass::OpenDiff).copied().unwrap_or(0);
    let page_diffs = counts.get(&DocClass::PageCountDiff).copied().unwrap_or(0);
    let visual_bugs = counts.get(&DocClass::VisualBug).copied().unwrap_or(0);
    let text_bugs = counts.get(&DocClass::TextBug).copied().unwrap_or(0);
    let variance = counts.get(&DocClass::EngineVariance).copied().unwrap_or(0);
    let all_reject = counts.get(&DocClass::AllReject).copied().unwrap_or(0);
    let ok_count = counts.get(&DocClass::Ok).copied().unwrap_or(0);

    println!(
        "wild-corpus finished {} PDF(s) in {:.2}s: OK={ok_count} ENGINE_VARIANCE={variance} \
         ALL_REJECT={all_reject} VISUAL_BUG={visual_bugs} TEXT_BUG={text_bugs} \
         OPEN_DIFF={open_diffs} PAGE_COUNT_DIFF={page_diffs} TIMEOUT={timeouts} PANIC={panics}",
        results.len(),
        started.elapsed().as_secs_f64()
    );
    println!(
        "wild-corpus reports written to {} and {}",
        tsv_path.display(),
        summary_path.display()
    );

    if panics > 0 {
        return Err(format!(
            "wild-corpus detected {panics} RuPDF panic/crash failure(s); see {}",
            summary_path.display()
        ));
    }
    let total_bugs = panics + timeouts + open_diffs + page_diffs + visual_bugs + text_bugs;
    if let Some(limit) = options.max_bugs
        && total_bugs > limit
    {
        return Err(format!(
            "wild-corpus detected {total_bugs} bug(s) (TIMEOUT={timeouts}, OPEN_DIFF={open_diffs}, \
             PAGE_COUNT_DIFF={page_diffs}, VISUAL_BUG={visual_bugs}, TEXT_BUG={text_bugs}), \
             exceeding --max-bugs {limit}; see {}",
            summary_path.display()
        ));
    }
    Ok(())
}

fn parse_args(root: &Path, args: &[&str]) -> Result<WildOptions, String> {
    let mut dir: Option<PathBuf> = None;
    let mut out_dir = root.join("target/wild-corpus");
    let mut dpi = DEFAULT_DPI;
    let mut sample_pages = DEFAULT_SAMPLE_PAGES;
    let mut max_files = DEFAULT_MAX_FILES;
    let mut timeout_secs = DEFAULT_TIMEOUT_SECS;
    let mut jobs = DEFAULT_JOBS;
    let mut max_bugs: Option<usize> = None;

    let mut idx = 0_usize;
    while let Some(&word) = args.get(idx) {
        match word {
            "--dir" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a directory path after --dir".to_owned())?;
                dir = Some(resolve_path(root, raw));
                idx += 2;
            }
            "--out-dir" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a directory path after --out-dir".to_owned())?;
                out_dir = resolve_path(root, raw);
                idx += 2;
            }
            "--dpi" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a resolution after --dpi".to_owned())?;
                dpi = run::parse_dpi(raw)?;
                idx += 2;
            }
            "--sample-pages" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a positive count after --sample-pages".to_owned())?;
                sample_pages = parse_positive_usize(raw, "--sample-pages")?;
                idx += 2;
            }
            "--max-files" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a positive count after --max-files".to_owned())?;
                max_files = parse_positive_usize(raw, "--max-files")?;
                idx += 2;
            }
            "--timeout-secs" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected positive seconds after --timeout-secs".to_owned())?;
                timeout_secs = raw
                    .parse::<u64>()
                    .map_err(|_| format!("invalid --timeout-secs value '{raw}'"))?;
                if timeout_secs == 0 {
                    return Err("--timeout-secs must be at least 1".to_owned());
                }
                idx += 2;
            }
            "--jobs" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a positive worker count after --jobs".to_owned())?;
                jobs = parse_positive_usize(raw, "--jobs")?;
                idx += 2;
            }
            "--max-bugs" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a non-negative count after --max-bugs".to_owned())?;
                let limit = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --max-bugs value '{raw}'"))?;
                max_bugs = Some(limit);
                idx += 2;
            }
            other => return Err(format!("unknown wild-corpus option '{other}'")),
        }
    }

    let dir = dir.ok_or_else(|| "missing required --dir <DIR> option".to_owned())?;
    Ok(WildOptions {
        dir,
        out_dir,
        dpi,
        sample_pages,
        max_files,
        timeout_secs,
        jobs,
        max_bugs,
    })
}

fn resolve_path(root: &Path, raw: &str) -> PathBuf {
    let candidate = Path::new(raw);
    if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    }
}

fn parse_positive_usize(raw: &str, flag: &str) -> Result<usize, String> {
    let val = raw
        .parse::<usize>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))?;
    if val == 0 {
        return Err(format!("{flag} must be at least 1"));
    }
    Ok(val)
}

fn discover_pdfs(dir: &Path, max_files: usize) -> Result<Vec<DiscoveredPdf>, String> {
    if !dir.is_dir() {
        return Err(format!("--dir '{}' is not a directory", dir.display()));
    }
    let mut found = Vec::new();
    walk_pdfs(dir, dir, &mut found);
    found.sort_by(|a, b| a.rel_path.cmp(&b.rel_path));
    found.truncate(max_files);
    Ok(found)
}

fn walk_pdfs(base: &Path, current: &Path, out: &mut Vec<DiscoveredPdf>) {
    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let path = entry.path();
        if ft.is_dir() {
            let hidden = path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|name| name.starts_with('.'));
            if !hidden {
                walk_pdfs(base, &path, out);
            }
        } else if ft.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            && let Ok(meta) = fs::metadata(&path)
            && meta.len() <= MAX_PDF_BYTES
            && let Ok(rel) = path.strip_prefix(base)
        {
            let rel_path = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            let suite = rel_path
                .split_once('/')
                .map_or_else(|| "root".to_owned(), |(first, _)| first.to_owned());
            out.push(DiscoveredPdf {
                rel_path,
                suite,
                abs_path: path,
                bytes: meta.len(),
            });
        }
    }
}

fn evaluate_in_pool(
    ctx: &WildContext<'_>,
    files: &[DiscoveredPdf],
    scratch_root: &Path,
    jobs: usize,
) -> Vec<FileMetrics> {
    if files.is_empty() {
        return Vec::new();
    }
    let total = files.len();
    let workers = jobs.max(1).min(total);
    let next = AtomicUsize::new(0);
    let completed = AtomicUsize::new(0);
    let panic_count = AtomicUsize::new(0);
    let timeout_count = AtomicUsize::new(0);
    let visual_count = AtomicUsize::new(0);
    let text_count = AtomicUsize::new(0);
    let results: Mutex<Vec<(usize, FileMetrics)>> = Mutex::new(Vec::with_capacity(total));

    thread::scope(|scope| {
        for worker_id in 0..workers {
            let worker_dir = scratch_root.join(format!("w-{worker_id}"));
            let next = &next;
            let completed = &completed;
            let panic_count = &panic_count;
            let timeout_count = &timeout_count;
            let visual_count = &visual_count;
            let text_count = &text_count;
            let results = &results;
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(pdf) = files.get(index) else {
                        break;
                    };
                    let metrics = evaluate_single_pdf(ctx, pdf, &worker_dir);
                    match metrics.class {
                        DocClass::Panic => {
                            panic_count.fetch_add(1, Ordering::Relaxed);
                        }
                        DocClass::Timeout => {
                            timeout_count.fetch_add(1, Ordering::Relaxed);
                        }
                        DocClass::VisualBug => {
                            visual_count.fetch_add(1, Ordering::Relaxed);
                        }
                        DocClass::TextBug => {
                            text_count.fetch_add(1, Ordering::Relaxed);
                        }
                        _ => {}
                    }
                    let done = completed.fetch_add(1, Ordering::Relaxed) + 1;
                    if done.is_multiple_of(PROGRESS_INTERVAL) || done == total {
                        println!(
                            "[wild-corpus] {done}/{total} processed (panics={}, timeouts={}, visual_bugs={}, text_bugs={})",
                            panic_count.load(Ordering::Relaxed),
                            timeout_count.load(Ordering::Relaxed),
                            visual_count.load(Ordering::Relaxed),
                            text_count.load(Ordering::Relaxed),
                        );
                    }
                    if let Ok(mut guard) = results.lock() {
                        guard.push((index, metrics));
                    }
                }
            });
        }
    });

    let mut ordered = results.into_inner().unwrap_or_default();
    ordered.sort_unstable_by_key(|(idx, _)| *idx);
    ordered.into_iter().map(|(_, item)| item).collect()
}

fn evaluate_single_pdf(
    ctx: &WildContext<'_>,
    pdf: &DiscoveredPdf,
    worker_dir: &Path,
) -> FileMetrics {
    let _ = fs::remove_dir_all(worker_dir);
    if fs::create_dir_all(worker_dir).is_err() {
        return FileMetrics {
            rel_path: pdf.rel_path.clone(),
            suite: pdf.suite.clone(),
            bytes: pdf.bytes,
            class: DocClass::AllReject,
            rupdf_pages: None,
            mupdf_pages: None,
            pdfium_pages: None,
            psnr_ru_mu: None,
            exact_ru_mu: None,
            psnr_ru_pf: None,
            exact_ru_pf: None,
            psnr_mu_pf: None,
            exact_mu_pf: None,
            word_ru_mu: None,
            word_ru_pf: None,
            word_mu_pf: None,
            rupdf_draw_ms: None,
            mupdf_draw_ms: None,
            pdfium_draw_ms: None,
            rupdf_text_ms: None,
            mupdf_text_ms: None,
            pdfium_text_ms: None,
            note: "cannot create worker scratch directory".to_owned(),
        };
    }

    let pdf_str = pdf.abs_path.to_string_lossy().into_owned();
    let rupdf_out = run_rupdf(ctx, &pdf_str, worker_dir);
    let mupdf_out = ctx
        .mutool
        .map(|tool| run_mutool(ctx, tool, &pdf_str, worker_dir))
        .unwrap_or_default();
    let pdfium_out = ctx
        .pdfium
        .map(|oracle| run_pdfium(ctx, oracle, &pdf_str, worker_dir))
        .unwrap_or_default();

    let (psnr_ru_mu, exact_ru_mu) = compare_ppm_pair(&rupdf_out.ppm, &mupdf_out.ppm);
    let (psnr_ru_pf, exact_ru_pf) = compare_ppm_pair(&rupdf_out.ppm, &pdfium_out.ppm);
    let (psnr_mu_pf, exact_mu_pf) = compare_ppm_pair(&mupdf_out.ppm, &pdfium_out.ppm);

    let word_ru_mu = compare_text_pair(rupdf_out.text.as_deref(), mupdf_out.text.as_deref());
    let word_ru_pf = compare_text_pair(rupdf_out.text.as_deref(), pdfium_out.text.as_deref());
    let word_mu_pf = compare_text_pair(mupdf_out.text.as_deref(), pdfium_out.text.as_deref());
    let tracking_improved = match (
        rupdf_out.text.as_deref(),
        mupdf_out.text.as_deref(),
        pdfium_out.text.as_deref(),
    ) {
        (Some(ru), Some(mu), Some(pf)) => {
            is_tracking_join_improvement(ru, mu) && is_tracking_join_improvement(ru, pf)
        }
        (Some(ru), Some(mu), None) => is_tracking_join_improvement(ru, mu),
        (Some(ru), None, Some(pf)) => is_tracking_join_improvement(ru, pf),
        _ => false,
    };

    let class = classify_file(ClassifyInput {
        has_mutool: ctx.mutool.is_some(),
        has_pdfium: ctx.pdfium.is_some(),
        rupdf_panicked: rupdf_out.panicked,
        rupdf_timed_out: rupdf_out.timed_out,
        rupdf_pages: rupdf_out.pages,
        mupdf_pages: mupdf_out.pages,
        pdfium_pages: pdfium_out.pages,
        rupdf_draw_ok: rupdf_out.draw_ok,
        mupdf_draw_ok: mupdf_out.draw_ok,
        pdfium_draw_ok: pdfium_out.draw_ok,
        psnr_ru_mu,
        psnr_ru_pf,
        psnr_mu_pf,
        word_ru_mu,
        word_ru_pf,
        word_mu_pf,
        tracking_improved,
    });

    let _ = fs::remove_dir_all(worker_dir);

    FileMetrics {
        rel_path: pdf.rel_path.clone(),
        suite: pdf.suite.clone(),
        bytes: pdf.bytes,
        class,
        rupdf_pages: rupdf_out.pages,
        mupdf_pages: mupdf_out.pages,
        pdfium_pages: pdfium_out.pages,
        psnr_ru_mu,
        exact_ru_mu,
        psnr_ru_pf,
        exact_ru_pf,
        psnr_mu_pf,
        exact_mu_pf,
        word_ru_mu,
        word_ru_pf,
        word_mu_pf,
        rupdf_draw_ms: rupdf_out.draw_ms,
        mupdf_draw_ms: mupdf_out.draw_ms,
        pdfium_draw_ms: pdfium_out.draw_ms,
        rupdf_text_ms: rupdf_out.text_ms,
        mupdf_text_ms: mupdf_out.text_ms,
        pdfium_text_ms: pdfium_out.text_ms,
        note: rupdf_out.note,
    }
}

fn compare_ppm_pair(lhs: &[u8], rhs: &[u8]) -> (Option<Option<f64>>, Option<f64>) {
    if lhs.is_empty() || rhs.is_empty() {
        return (None, None);
    }
    match compute_psnr_stats(lhs, rhs) {
        Ok(stats) => (Some(stats.psnr_db), Some(stats.exact_pct())),
        Err(_) => (None, None),
    }
}

fn compare_text_pair(lhs: Option<&[u8]>, rhs: Option<&[u8]>) -> Option<f64> {
    let (a, b) = (lhs?, rhs?);
    Some(compute_text_stats(a, b).word_similarity_pct)
}

/// Returns whether `rupdf` extracted the same non-whitespace characters as `oracle` while
/// rejoining single-letter-spaced (tracked) words that `oracle` emitted as separated 1-char
/// alphabetic tokens (for example `"REASONS AND"` vs `"R E A S O N S A N D"`).
fn is_tracking_join_improvement(rupdf: &[u8], oracle: &[u8]) -> bool {
    let ru_text = String::from_utf8_lossy(rupdf);
    let or_text = String::from_utf8_lossy(oracle);

    let ru_compact: String = ru_text
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let or_compact: String = or_text
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    if ru_compact.is_empty() || ru_compact != or_compact {
        return false;
    }

    let token_stats = |s: &str| -> (usize, usize) {
        let mut total = 0usize;
        let mut single_alpha = 0usize;
        for tok in s.split_whitespace() {
            total += 1;
            let mut chars = tok.chars();
            if let Some(ch) = chars.next()
                && chars.next().is_none()
                && ch.is_alphabetic()
            {
                single_alpha += 1;
            }
        }
        (total, single_alpha)
    };

    let (ru_total, ru_single) = token_stats(&ru_text);
    let (or_total, or_single) = token_stats(&or_text);
    if or_total == 0 || ru_total == 0 || ru_total >= or_total || or_single < 4 {
        return false;
    }

    let or_ratio = or_single as f64 / or_total as f64;
    let ru_ratio = ru_single as f64 / ru_total as f64;
    or_ratio >= 0.35 && ru_ratio + 0.25 <= or_ratio
}

fn run_rupdf(ctx: &WildContext<'_>, pdf_str: &str, work_dir: &Path) -> EngineOutcome {
    let mut out = EngineOutcome::default();
    let info_args = vec!["info".to_owned(), "--json".to_owned(), pdf_str.to_owned()];
    let info_done = match ctx.ours.launcher().run(
        ctx.root,
        &info_args,
        &work_dir.join("rupdf-info"),
        ctx.timeout,
    ) {
        Ok(done) => done,
        Err(err) => {
            out.note = format!("info spawn error: {err}");
            return out;
        }
    };
    match info_done.ending {
        Ending::Crashed => {
            out.panicked = true;
            out.note = format!(
                "info crash (exit {:?}): {}",
                info_done.exit_code,
                first_line(&info_done.stderr)
            );
            return out;
        }
        Ending::TimedOut => {
            out.timed_out = true;
            out.note = "info timeout".to_owned();
            return out;
        }
        Ending::Failed => {
            out.note = format!("info failed: {}", first_line(&info_done.stderr));
            return out;
        }
        Ending::Succeeded => {}
    }

    let pages = parse_json_pages(&info_done.stdout)
        .or_else(|| parse_info_pages_line(&String::from_utf8_lossy(&info_done.stdout)));
    let Some(page_count) = pages.filter(|&n| n > 0) else {
        out.note = "info returned 0 pages".to_owned();
        return out;
    };
    out.pages = Some(page_count);

    let sampled = page_count.min(ctx.sample_pages);
    let range = page_range_arg(sampled);

    let ppm_pattern = work_dir
        .join("rupdf-page-%d.ppm")
        .to_string_lossy()
        .into_owned();
    let draw_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-r".to_owned(),
        ctx.dpi.to_string(),
        "-F".to_owned(),
        "ppm".to_owned(),
        "-T".to_owned(),
        "1".to_owned(),
        "-o".to_owned(),
        ppm_pattern,
        pdf_str.to_owned(),
        range.clone(),
    ];
    let t_draw = Instant::now();
    match ctx.ours.launcher().run(
        ctx.root,
        &draw_args,
        &work_dir.join("rupdf-draw"),
        ctx.timeout,
    ) {
        Ok(done) => {
            let elapsed = t_draw.elapsed().as_secs_f64() * 1000.0;
            match done.ending {
                Ending::Crashed => {
                    out.panicked = true;
                    out.note = format!(
                        "draw crash (exit {:?}): {}",
                        done.exit_code,
                        first_line(&done.stderr)
                    );
                    return out;
                }
                Ending::TimedOut => {
                    out.timed_out = true;
                    out.note = "draw timeout".to_owned();
                    return out;
                }
                Ending::Succeeded => {
                    out.draw_ms = Some(elapsed);
                    out.ppm = collect_numbered_raw_bytes(work_dir, "rupdf-page-", sampled);
                    out.draw_ok = !out.ppm.is_empty();
                    if !out.draw_ok {
                        out.note = "draw produced empty PPM".to_owned();
                    }
                }
                Ending::Failed => {
                    out.note = format!("draw failed: {}", first_line(&done.stderr));
                }
            }
        }
        Err(err) => {
            out.note = format!("draw spawn error: {err}");
            return out;
        }
    }

    let txt_path = work_dir.join("rupdf.txt");
    let txt_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-F".to_owned(),
        "txt".to_owned(),
        "-o".to_owned(),
        txt_path.to_string_lossy().into_owned(),
        pdf_str.to_owned(),
        range,
    ];
    let t_txt = Instant::now();
    if let Ok(done) = ctx.ours.launcher().run(
        ctx.root,
        &txt_args,
        &work_dir.join("rupdf-txt"),
        ctx.timeout,
    ) {
        let elapsed = t_txt.elapsed().as_secs_f64() * 1000.0;
        match done.ending {
            Ending::Crashed => {
                out.panicked = true;
                out.note = format!(
                    "text crash (exit {:?}): {}",
                    done.exit_code,
                    first_line(&done.stderr)
                );
            }
            Ending::TimedOut => {
                out.timed_out = true;
                out.note = "text timeout".to_owned();
            }
            Ending::Succeeded => {
                out.text_ms = Some(elapsed);
                out.text = fs::read(&txt_path).ok();
            }
            Ending::Failed => {
                if out.note.is_empty() {
                    out.note = format!("text failed: {}", first_line(&done.stderr));
                }
            }
        }
    }
    out
}

fn run_mutool(
    ctx: &WildContext<'_>,
    mutool: &Tool,
    pdf_str: &str,
    work_dir: &Path,
) -> EngineOutcome {
    let mut out = EngineOutcome::default();
    let info_args = vec!["info".to_owned(), pdf_str.to_owned()];
    let Ok(info_done) = mutool.launcher().run(
        ctx.root,
        &info_args,
        &work_dir.join("mupdf-info"),
        ctx.timeout,
    ) else {
        return out;
    };
    if info_done.ending != Ending::Succeeded {
        return out;
    }

    let mut pages = parse_info_pages_line(&String::from_utf8_lossy(&info_done.stdout));
    if pages.is_none()
        && let Ok(pages_done) = mutool.launcher().run(
            ctx.root,
            &["pages".to_owned(), pdf_str.to_owned()],
            &work_dir.join("mupdf-pages"),
            ctx.timeout,
        )
        && pages_done.ending == Ending::Succeeded
    {
        let count = parse_xml_page_count(&pages_done.stdout);
        if count > 0 {
            pages = Some(count);
        }
    }
    let Some(page_count) = pages.filter(|&n| n > 0) else {
        return out;
    };
    out.pages = Some(page_count);

    let sampled = page_count.min(ctx.sample_pages);
    let range = page_range_arg(sampled);
    let ppm_pattern = work_dir
        .join("mupdf-page-%d.ppm")
        .to_string_lossy()
        .into_owned();
    let draw_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-r".to_owned(),
        ctx.dpi.to_string(),
        "-F".to_owned(),
        "ppm".to_owned(),
        "-o".to_owned(),
        ppm_pattern,
        pdf_str.to_owned(),
        range.clone(),
    ];
    let t_draw = Instant::now();
    if let Ok(done) = mutool.launcher().run(
        ctx.root,
        &draw_args,
        &work_dir.join("mupdf-draw"),
        ctx.timeout,
    ) && done.ending == Ending::Succeeded
    {
        out.draw_ms = Some(t_draw.elapsed().as_secs_f64() * 1000.0);
        out.ppm = collect_numbered_raw_bytes(work_dir, "mupdf-page-", sampled);
        out.draw_ok = !out.ppm.is_empty();
    }

    let txt_path = work_dir.join("mupdf.txt");
    let txt_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-F".to_owned(),
        "txt".to_owned(),
        "-o".to_owned(),
        txt_path.to_string_lossy().into_owned(),
        pdf_str.to_owned(),
        range,
    ];
    let t_txt = Instant::now();
    if let Ok(done) = mutool.launcher().run(
        ctx.root,
        &txt_args,
        &work_dir.join("mupdf-txt"),
        ctx.timeout,
    ) && done.ending == Ending::Succeeded
    {
        out.text_ms = Some(t_txt.elapsed().as_secs_f64() * 1000.0);
        out.text = fs::read(&txt_path).ok();
    }
    out
}

fn run_pdfium(
    ctx: &WildContext<'_>,
    pdfium: &Pdfium,
    pdf_str: &str,
    work_dir: &Path,
) -> EngineOutcome {
    let mut out = EngineOutcome::default();
    let pages_args = Pdfium::pages_args(pdf_str, None);
    let Ok(pages_done) = pdfium.launcher().run(
        ctx.root,
        &pages_args,
        &work_dir.join("pdfium-pages"),
        ctx.timeout,
    ) else {
        return out;
    };
    if pages_done.ending != Ending::Succeeded {
        return out;
    }
    let pages = String::from_utf8_lossy(&pages_done.stdout)
        .trim()
        .parse::<usize>()
        .ok()
        .filter(|&n| n > 0);
    let Some(page_count) = pages else {
        return out;
    };
    out.pages = Some(page_count);

    let sampled = page_count.min(ctx.sample_pages);
    let pdfium_dir = work_dir.join("pdfium");
    if fs::create_dir_all(&pdfium_dir).is_ok() {
        let draw_args = Pdfium::draw_args(
            pdf_str,
            ctx.dpi,
            sampled,
            &pdfium_dir.to_string_lossy(),
            None,
        );
        let t_draw = Instant::now();
        if let Ok(done) = pdfium.launcher().run(
            ctx.root,
            &draw_args,
            &work_dir.join("pdfium-draw"),
            ctx.timeout,
        ) && done.ending == Ending::Succeeded
        {
            out.draw_ms = Some(t_draw.elapsed().as_secs_f64() * 1000.0);
            out.ppm = collect_numbered_raw_bytes(&pdfium_dir, "page-", sampled);
            out.draw_ok = !out.ppm.is_empty();
        }
    }

    let txt_path = work_dir.join("pdfium.txt");
    let txt_args = Pdfium::text_args(pdf_str, sampled, &txt_path.to_string_lossy(), None);
    let t_txt = Instant::now();
    if let Ok(done) = pdfium.launcher().run(
        ctx.root,
        &txt_args,
        &work_dir.join("pdfium-txt"),
        ctx.timeout,
    ) && done.ending == Ending::Succeeded
    {
        out.text_ms = Some(t_txt.elapsed().as_secs_f64() * 1000.0);
        out.text = fs::read(&txt_path).ok();
    }
    out
}

fn psnr_ge(val: Option<Option<f64>>, threshold: f64) -> bool {
    matches!(val, Some(None)) || matches!(val, Some(Some(db)) if db >= threshold)
}

fn psnr_lt(val: Option<Option<f64>>, threshold: f64) -> bool {
    matches!(val, Some(Some(db)) if db < threshold)
}

fn classify_file(input: ClassifyInput) -> DocClass {
    if input.rupdf_panicked {
        return DocClass::Panic;
    }
    if input.rupdf_timed_out {
        return DocClass::Timeout;
    }

    let ru_ok = input.rupdf_pages.is_some_and(|n| n > 0);
    let mu_ok = input.mupdf_pages.is_some_and(|n| n > 0);
    let pf_ok = input.pdfium_pages.is_some_and(|n| n > 0);

    if !ru_ok {
        let oracles_opened = match (input.has_mutool, input.has_pdfium) {
            (true, true) => mu_ok && pf_ok,
            (true, false) => mu_ok,
            (false, true) => pf_ok,
            (false, false) => false,
        };
        if oracles_opened {
            return DocClass::OpenDiff;
        }
        if !mu_ok && !pf_ok {
            return DocClass::AllReject;
        }
        return DocClass::EngineVariance;
    }

    let page_count_diff = match (input.has_mutool, input.has_pdfium) {
        (true, true) => {
            mu_ok
                && pf_ok
                && input.mupdf_pages == input.pdfium_pages
                && input.rupdf_pages != input.mupdf_pages
        }
        (true, false) => mu_ok && input.rupdf_pages != input.mupdf_pages,
        (false, true) => pf_ok && input.rupdf_pages != input.pdfium_pages,
        (false, false) => false,
    };
    if page_count_diff {
        return DocClass::PageCountDiff;
    }

    let visual_bug = match (input.has_mutool, input.has_pdfium) {
        (true, true) => {
            (input.mupdf_draw_ok && input.pdfium_draw_ok && !input.rupdf_draw_ok)
                || (psnr_ge(input.psnr_mu_pf, ORACLE_VISUAL_AGREE_DB)
                    && psnr_lt(input.psnr_ru_mu, RUPDF_VISUAL_BUG_DB)
                    && psnr_lt(input.psnr_ru_pf, RUPDF_VISUAL_BUG_DB))
        }
        (true, false) => {
            (input.mupdf_draw_ok && !input.rupdf_draw_ok)
                || psnr_lt(input.psnr_ru_mu, RUPDF_VISUAL_BUG_DB)
        }
        (false, true) => {
            (input.pdfium_draw_ok && !input.rupdf_draw_ok)
                || psnr_lt(input.psnr_ru_pf, RUPDF_VISUAL_BUG_DB)
        }
        (false, false) => false,
    };
    if visual_bug {
        return DocClass::VisualBug;
    }

    let text_bug = match (input.has_mutool, input.has_pdfium) {
        (true, true) => {
            input.word_mu_pf.is_some_and(|w| w >= ORACLE_TEXT_AGREE_PCT)
                && input.word_ru_mu.is_some_and(|w| w < RUPDF_TEXT_BUG_PCT)
                && input.word_ru_pf.is_some_and(|w| w < RUPDF_TEXT_BUG_PCT)
        }
        (true, false) => input.word_ru_mu.is_some_and(|w| w < RUPDF_TEXT_BUG_PCT),
        (false, true) => input.word_ru_pf.is_some_and(|w| w < RUPDF_TEXT_BUG_PCT),
        (false, false) => false,
    };
    if text_bug {
        if input.tracking_improved {
            return DocClass::EngineVariance;
        }
        return DocClass::TextBug;
    }

    if input.has_mutool
        && input.has_pdfium
        && (mu_ok != pf_ok
            || (mu_ok && pf_ok && input.mupdf_pages != input.pdfium_pages)
            || psnr_lt(input.psnr_mu_pf, ORACLE_VISUAL_AGREE_DB)
            || input.word_mu_pf.is_some_and(|w| w < ORACLE_TEXT_AGREE_PCT))
    {
        return DocClass::EngineVariance;
    }

    DocClass::Ok
}

fn fmt_opt_usize(v: Option<usize>) -> String {
    v.map_or_else(|| "-".to_owned(), |n| n.to_string())
}

fn fmt_opt_psnr(v: Option<Option<f64>>) -> String {
    match v {
        None => "-".to_owned(),
        Some(inner) => format_psnr(inner),
    }
}

fn fmt_opt_f64(v: Option<f64>) -> String {
    v.map_or_else(|| "-".to_owned(), |n| format!("{n:.2}"))
}

fn write_wild_tsv(path: &Path, rows: &[FileMetrics]) -> Result<(), String> {
    let mut out = String::from(
        "file\tsuite\tbytes\tclass\trupdf_pages\tmupdf_pages\tpdfium_pages\t\
         psnr_ru_mu\texact_ru_mu\tpsnr_ru_pf\texact_ru_pf\tpsnr_mu_pf\texact_mu_pf\t\
         txt_word_ru_mu\ttxt_word_ru_pf\ttxt_word_mu_pf\t\
         rupdf_draw_ms\tmupdf_draw_ms\tpdfium_draw_ms\t\
         rupdf_txt_ms\tmupdf_txt_ms\tpdfium_txt_ms\tnote\n",
    );
    for r in rows {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            sanitize_tsv(&r.rel_path),
            sanitize_tsv(&r.suite),
            r.bytes,
            r.class.label(),
            fmt_opt_usize(r.rupdf_pages),
            fmt_opt_usize(r.mupdf_pages),
            fmt_opt_usize(r.pdfium_pages),
            fmt_opt_psnr(r.psnr_ru_mu),
            fmt_opt_f64(r.exact_ru_mu),
            fmt_opt_psnr(r.psnr_ru_pf),
            fmt_opt_f64(r.exact_ru_pf),
            fmt_opt_psnr(r.psnr_mu_pf),
            fmt_opt_f64(r.exact_mu_pf),
            fmt_opt_f64(r.word_ru_mu),
            fmt_opt_f64(r.word_ru_pf),
            fmt_opt_f64(r.word_mu_pf),
            fmt_opt_f64(r.rupdf_draw_ms),
            fmt_opt_f64(r.mupdf_draw_ms),
            fmt_opt_f64(r.pdfium_draw_ms),
            fmt_opt_f64(r.rupdf_text_ms),
            fmt_opt_f64(r.mupdf_text_ms),
            fmt_opt_f64(r.pdfium_text_ms),
            sanitize_tsv(&r.note),
        );
    }
    fs::write(path, out).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn pct(numer: usize, denom: usize) -> String {
    if denom == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.1}%", (numer as f64 / denom as f64) * 100.0)
    }
}

fn percentile_ms(values: &mut [f64], p: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(f64::total_cmp);
    let idx = (((values.len() - 1) as f64) * p).round() as usize;
    values.get(idx).copied().unwrap_or(0.0)
}

fn psnr_sort_key(val: Option<Option<f64>>) -> f64 {
    match val {
        None => -1.0,
        Some(None) => f64::INFINITY,
        Some(Some(db)) => db,
    }
}

fn summarize_speed_line(label: &str, mut samples: Vec<f64>) -> String {
    if samples.is_empty() {
        return format!("| {label} | 0 | - | - | - |");
    }
    let count = samples.len();
    let total_s = samples.iter().sum::<f64>() / 1000.0;
    let med = median_ms(&mut samples);
    let p95 = percentile_ms(&mut samples, 0.95);
    format!("| {label} | {count} | {total_s:.2}s | {med:.2} ms | {p95:.2} ms |")
}

fn summarize_pair_ratio(label: &str, pairs: &[(f64, f64)]) -> Option<String> {
    if pairs.is_empty() {
        return None;
    }
    let mut ratios: Vec<f64> = pairs
        .iter()
        .filter(|&&(_, b)| b > 0.0)
        .map(|&(a, b)| a / b)
        .collect();
    if ratios.is_empty() {
        return None;
    }
    let med_ratio = median_ms(&mut ratios);
    let sum_a: f64 = pairs.iter().map(|&(a, _)| a).sum();
    let sum_b: f64 = pairs.iter().map(|&(_, b)| b).sum();
    let total_ratio = if sum_b > 0.0 { sum_a / sum_b } else { 0.0 };
    Some(format!(
        "- **{label} ({} shared PDFs):** median `{med_ratio:.2}x`, total `{total_ratio:.2}x` ({:.2}s vs {:.2}s)",
        pairs.len(),
        sum_a / 1000.0,
        sum_b / 1000.0
    ))
}

fn summarize_psnr_row(label: &str, values: &[Option<f64>]) -> String {
    if values.is_empty() {
        return format!("| {label} | 0 | - | - | - |");
    }
    let total = values.len();
    let exact = values.iter().filter(|v| v.is_none()).count();
    let mut finite: Vec<f64> = values.iter().filter_map(|&v| v).collect();
    let ge_28 = values
        .iter()
        .filter(|v| v.is_none_or(|db| db >= 28.0))
        .count();
    let ge_35 = values
        .iter()
        .filter(|v| v.is_none_or(|db| db >= 35.0))
        .count();
    let med_str = if finite.is_empty() {
        "inf".to_owned()
    } else {
        format!("{:.2} dB", median_ms(&mut finite))
    };
    let mean_str = if finite.is_empty() {
        "inf".to_owned()
    } else {
        format!(
            "{:.2} dB ({exact} exact)",
            finite.iter().sum::<f64>() / (finite.len() as f64)
        )
    };
    format!(
        "| {label} | {total} | {med_str} | {mean_str} | {} / {} |",
        pct(ge_28, total),
        pct(ge_35, total)
    )
}

fn summarize_word_row(label: &str, mut values: Vec<f64>) -> String {
    if values.is_empty() {
        return format!("| {label} | 0 | - | - | - |");
    }
    let total = values.len();
    let mean = values.iter().sum::<f64>() / (total as f64);
    let med = median_ms(&mut values);
    let ge_85 = values.iter().filter(|&&w| w >= 85.0).count();
    let ge_95 = values.iter().filter(|&&w| w >= 95.0).count();
    format!(
        "| {label} | {total} | {med:.2}% | {mean:.2}% | {} / {} |",
        pct(ge_85, total),
        pct(ge_95, total)
    )
}

fn write_wild_summary(
    path: &Path,
    options: &WildOptions,
    ctx: &WildContext<'_>,
    elapsed: Duration,
    rows: &[FileMetrics],
) -> Result<(), String> {
    let total = rows.len();
    let mut by_class: BTreeMap<DocClass, usize> = BTreeMap::new();
    let mut by_suite: BTreeMap<&str, BTreeMap<DocClass, usize>> = BTreeMap::new();
    for r in rows {
        *by_class.entry(r.class).or_insert(0) += 1;
        *by_suite
            .entry(r.suite.as_str())
            .or_default()
            .entry(r.class)
            .or_insert(0) += 1;
    }

    let mut md = String::new();
    let _ = writeln!(
        md,
        "## Wild Real-World PDF Corpus Report (`RuPDF` vs `MuPDF` vs `PDFium`)"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "- **Corpus:** {total} PDFs from `{}` (DPI={}, sample pages={}, timeout={}s, jobs={}, wall={:.2}s)",
        options.dir.display(),
        options.dpi,
        options.sample_pages,
        options.timeout_secs,
        options.jobs,
        elapsed.as_secs_f64()
    );
    let _ = writeln!(md, "- **RuPDF:** `{}`", ctx.ours.version());
    let _ = writeln!(
        md,
        "- **MuPDF Oracle:** `{}`",
        ctx.mutool.map_or("unavailable", Tool::version)
    );
    let _ = writeln!(
        md,
        "- **PDFium Oracle:** `{}`",
        ctx.pdfium.map_or("unavailable", Pdfium::version)
    );
    let _ = writeln!(md);

    let _ = writeln!(md, "### Executive Classification Summary");
    let _ = writeln!(md);
    let _ = writeln!(md, "| Classification | Count | Share | Meaning |");
    let _ = writeln!(md, "| --- | ---: | ---: | --- |");
    for cls in DocClass::ALL {
        let count = by_class.get(&cls).copied().unwrap_or(0);
        let _ = writeln!(
            md,
            "| `{}` | {count} | {} | {} |",
            cls.label(),
            pct(count, total),
            cls.description()
        );
    }
    let _ = writeln!(md);

    if !by_suite.is_empty() {
        let _ = writeln!(md, "### Breakdown by Upstream Suite");
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "| Suite | Total | OK | Variance | Reject | Visual Bug | Text Bug | Open Diff | Page Diff | Timeout | Panic |"
        );
        let _ = writeln!(
            md,
            "| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |"
        );
        for (suite, map) in &by_suite {
            let suite_total: usize = map.values().sum();
            let get = |c: DocClass| map.get(&c).copied().unwrap_or(0);
            let _ = writeln!(
                md,
                "| `{suite}` | {suite_total} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                get(DocClass::Ok),
                get(DocClass::EngineVariance),
                get(DocClass::AllReject),
                get(DocClass::VisualBug),
                get(DocClass::TextBug),
                get(DocClass::OpenDiff),
                get(DocClass::PageCountDiff),
                get(DocClass::Timeout),
                get(DocClass::Panic),
            );
        }
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "> **Note on `Reject` (`ALL_REJECT`) and `Variance` (`ENGINE_VARIANCE`):** \
             `ALL_REJECT` is **not** a RuPDF failure — it means RuPDF, MuPDF, and PDFium all \
             unanimously rejected the file or returned 0 pages without crashing (typically \
             password-protected PDFs run without a password, intentionally 0-page documents, or \
             deliberately corrupted negative test fixtures). If MuPDF and PDFium open a file that \
             RuPDF fails to open, it is counted under `Open Diff` as a bug. Likewise, \
             `ENGINE_VARIANCE` marks files where MuPDF and PDFium also disagree with each other \
             (e.g. missing-font substitution, hinting, or damaged-file recovery differences)."
        );
        let _ = writeln!(md);
    }

    // 3-Way Speed Comparison.
    let _ = writeln!(md, "### 3-Way Speed Comparison (Render & Text)");
    let _ = writeln!(md);
    let _ = writeln!(md, "| Engine / Op | Files | Total Wall | Median | P95 |");
    let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: |");
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "RuPDF draw",
            rows.iter().filter_map(|r| r.rupdf_draw_ms).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "MuPDF draw",
            rows.iter().filter_map(|r| r.mupdf_draw_ms).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "PDFium draw",
            rows.iter().filter_map(|r| r.pdfium_draw_ms).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "RuPDF text",
            rows.iter().filter_map(|r| r.rupdf_text_ms).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "MuPDF text",
            rows.iter().filter_map(|r| r.mupdf_text_ms).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_speed_line(
            "PDFium text",
            rows.iter().filter_map(|r| r.pdfium_text_ms).collect()
        )
    );
    let _ = writeln!(md);

    let draw_ru_mu: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.rupdf_draw_ms?, r.mupdf_draw_ms?)))
        .collect();
    let draw_ru_pf: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.rupdf_draw_ms?, r.pdfium_draw_ms?)))
        .collect();
    let txt_ru_mu: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.rupdf_text_ms?, r.mupdf_text_ms?)))
        .collect();
    let txt_ru_pf: Vec<(f64, f64)> = rows
        .iter()
        .filter_map(|r| Some((r.rupdf_text_ms?, r.pdfium_text_ms?)))
        .collect();
    for line in [
        summarize_pair_ratio("Draw ratio RuPDF / MuPDF", &draw_ru_mu),
        summarize_pair_ratio("Draw ratio RuPDF / PDFium", &draw_ru_pf),
        summarize_pair_ratio("Text ratio RuPDF / MuPDF", &txt_ru_mu),
        summarize_pair_ratio("Text ratio RuPDF / PDFium", &txt_ru_pf),
    ]
    .into_iter()
    .flatten()
    {
        let _ = writeln!(md, "{line}");
    }
    let _ = writeln!(md);

    // 3-Way Quality Summary.
    let _ = writeln!(md, "### 3-Way Visual & Text Agreement Summary");
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "| Visual Pair | Files | Median PSNR | Mean Finite PSNR | >=28 dB / >=35 dB |"
    );
    let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: |");
    let _ = writeln!(
        md,
        "{}",
        summarize_psnr_row(
            "RuPDF vs MuPDF",
            &rows.iter().filter_map(|r| r.psnr_ru_mu).collect::<Vec<_>>()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_psnr_row(
            "RuPDF vs PDFium",
            &rows.iter().filter_map(|r| r.psnr_ru_pf).collect::<Vec<_>>()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_psnr_row(
            "MuPDF vs PDFium (inter-oracle)",
            &rows.iter().filter_map(|r| r.psnr_mu_pf).collect::<Vec<_>>()
        )
    );
    let _ = writeln!(md);

    let _ = writeln!(
        md,
        "| Text Pair | Files | Median Word Sim | Mean Word Sim | >=85% / >=95% |"
    );
    let _ = writeln!(md, "| --- | ---: | ---: | ---: | ---: |");
    let _ = writeln!(
        md,
        "{}",
        summarize_word_row(
            "RuPDF vs MuPDF",
            rows.iter().filter_map(|r| r.word_ru_mu).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_word_row(
            "RuPDF vs PDFium",
            rows.iter().filter_map(|r| r.word_ru_pf).collect()
        )
    );
    let _ = writeln!(
        md,
        "{}",
        summarize_word_row(
            "MuPDF vs PDFium (inter-oracle)",
            rows.iter().filter_map(|r| r.word_mu_pf).collect()
        )
    );
    let _ = writeln!(md);

    // Panics & Timeouts.
    let panics_and_timeouts: Vec<&FileMetrics> = rows
        .iter()
        .filter(|r| matches!(r.class, DocClass::Panic | DocClass::Timeout))
        .collect();
    if !panics_and_timeouts.is_empty() {
        let _ = writeln!(md, "### All RuPDF Panics & Timeouts");
        let _ = writeln!(md);
        let _ = writeln!(md, "| Class | Suite | File | Detail |");
        let _ = writeln!(md, "| --- | --- | --- | --- |");
        for r in panics_and_timeouts {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | `{}` | {} |",
                r.class.label(),
                r.suite,
                r.rel_path,
                sanitize_tsv(&r.note)
            );
        }
        let _ = writeln!(md);
    }

    // Open diffs.
    let open_diffs: Vec<&FileMetrics> = rows
        .iter()
        .filter(|r| r.class == DocClass::OpenDiff)
        .collect();
    if !open_diffs.is_empty() {
        let _ = writeln!(md, "### Open Diffs ({})", open_diffs.len());
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "| Suite | File | MuPDF Pages | PDFium Pages | RuPDF Error |"
        );
        let _ = writeln!(md, "| --- | --- | ---: | ---: | --- |");
        for r in open_diffs.iter().take(100) {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {} | {} |",
                r.suite,
                r.rel_path,
                fmt_opt_usize(r.mupdf_pages),
                fmt_opt_usize(r.pdfium_pages),
                sanitize_tsv(&r.note)
            );
        }
        let _ = writeln!(md);
    }

    // Page-count diffs.
    let page_diffs: Vec<&FileMetrics> = rows
        .iter()
        .filter(|r| r.class == DocClass::PageCountDiff)
        .collect();
    if !page_diffs.is_empty() {
        let _ = writeln!(md, "### Page-Count Diffs ({})", page_diffs.len());
        let _ = writeln!(md);
        let _ = writeln!(md, "| Suite | File | RuPDF | MuPDF | PDFium |");
        let _ = writeln!(md, "| --- | --- | ---: | ---: | ---: |");
        for r in page_diffs.iter().take(100) {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {} | {} |",
                r.suite,
                r.rel_path,
                fmt_opt_usize(r.rupdf_pages),
                fmt_opt_usize(r.mupdf_pages),
                fmt_opt_usize(r.pdfium_pages)
            );
        }
        let _ = writeln!(md);
    }

    // Worst 40 Visual Bugs.
    let mut visual_bugs: Vec<&FileMetrics> = rows
        .iter()
        .filter(|r| r.class == DocClass::VisualBug)
        .collect();
    visual_bugs.sort_by(|a, b| {
        let ka = psnr_sort_key(a.psnr_ru_mu).max(psnr_sort_key(a.psnr_ru_pf));
        let kb = psnr_sort_key(b.psnr_ru_mu).max(psnr_sort_key(b.psnr_ru_pf));
        ka.total_cmp(&kb).then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    if !visual_bugs.is_empty() {
        let _ = writeln!(
            md,
            "### Worst 40 Visual Bugs (of {} total)",
            visual_bugs.len()
        );
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "| Suite | File | Ru vs Mu (dB) | Ru vs Pf (dB) | Mu vs Pf (dB) | Exact Ru/Mu % | Exact Ru/Pf % |"
        );
        let _ = writeln!(md, "| --- | --- | ---: | ---: | ---: | ---: | ---: |");
        for r in visual_bugs.into_iter().take(40) {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {} | {} | {} | {} |",
                r.suite,
                r.rel_path,
                fmt_opt_psnr(r.psnr_ru_mu),
                fmt_opt_psnr(r.psnr_ru_pf),
                fmt_opt_psnr(r.psnr_mu_pf),
                fmt_opt_f64(r.exact_ru_mu),
                fmt_opt_f64(r.exact_ru_pf),
            );
        }
        let _ = writeln!(md);
    }

    // Worst 30 Text Bugs.
    let mut text_bugs: Vec<&FileMetrics> = rows
        .iter()
        .filter(|r| r.class == DocClass::TextBug)
        .collect();
    text_bugs.sort_by(|a, b| {
        let ka = a.word_ru_mu.unwrap_or(0.0).max(a.word_ru_pf.unwrap_or(0.0));
        let kb = b.word_ru_mu.unwrap_or(0.0).max(b.word_ru_pf.unwrap_or(0.0));
        ka.total_cmp(&kb).then_with(|| a.rel_path.cmp(&b.rel_path))
    });
    if !text_bugs.is_empty() {
        let _ = writeln!(md, "### Worst 30 Text Bugs (of {} total)", text_bugs.len());
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "| Suite | File | Word Ru/Mu % | Word Ru/Pf % | Word Mu/Pf % | Ru vs Mu (dB) |"
        );
        let _ = writeln!(md, "| --- | --- | ---: | ---: | ---: | ---: |");
        for r in text_bugs.into_iter().take(30) {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {} | {} | {} |",
                r.suite,
                r.rel_path,
                fmt_opt_f64(r.word_ru_mu),
                fmt_opt_f64(r.word_ru_pf),
                fmt_opt_f64(r.word_mu_pf),
                fmt_opt_psnr(r.psnr_ru_mu),
            );
        }
        let _ = writeln!(md);
    }

    fs::write(path, md).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base_input() -> ClassifyInput {
        ClassifyInput {
            has_mutool: true,
            has_pdfium: true,
            rupdf_panicked: false,
            rupdf_timed_out: false,
            rupdf_pages: Some(2),
            mupdf_pages: Some(2),
            pdfium_pages: Some(2),
            rupdf_draw_ok: true,
            mupdf_draw_ok: true,
            pdfium_draw_ok: true,
            psnr_ru_mu: Some(Some(38.0)),
            psnr_ru_pf: Some(Some(35.0)),
            psnr_mu_pf: Some(Some(36.0)),
            word_ru_mu: Some(98.0),
            word_ru_pf: Some(97.0),
            word_mu_pf: Some(99.0),
            tracking_improved: false,
        }
    }

    #[test]
    fn parses_wild_corpus_cli_options() {
        let root = Path::new("/repo");
        assert!(parse_args(root, &[]).is_err());

        let defaults = parse_args(root, &["--dir", "/tmp/pdfs"]).expect("defaults");
        assert_eq!(defaults.dir, PathBuf::from("/tmp/pdfs"));
        assert_eq!(defaults.out_dir, root.join("target/wild-corpus"));
        assert_eq!(defaults.dpi, 72);
        assert_eq!(defaults.sample_pages, 1);
        assert_eq!(defaults.max_files, 1200);
        assert_eq!(defaults.timeout_secs, 15);
        assert_eq!(defaults.jobs, 4);
        assert_eq!(defaults.max_bugs, None);

        let custom = parse_args(
            root,
            &[
                "--dir",
                "corpus",
                "--out-dir",
                "out/wild",
                "--dpi",
                "150",
                "--sample-pages",
                "3",
                "--max-files",
                "500",
                "--timeout-secs",
                "20",
                "--jobs",
                "8",
                "--max-bugs",
                "0",
            ],
        )
        .expect("custom options");
        assert_eq!(custom.max_bugs, Some(0));
        assert_eq!(custom.dir, root.join("corpus"));
        assert_eq!(custom.out_dir, root.join("out/wild"));
        assert_eq!(custom.dpi, 150);
        assert_eq!(custom.sample_pages, 3);
        assert_eq!(custom.max_files, 500);
        assert_eq!(custom.timeout_secs, 20);
        assert_eq!(custom.jobs, 8);

        assert!(parse_args(root, &["--dir", "/tmp/x", "--jobs", "0"]).is_err());
        assert!(parse_args(root, &["--dir", "/tmp/x", "--timeout-secs", "0"]).is_err());
        assert!(parse_args(root, &["--dir", "/tmp/x", "--unknown"]).is_err());
    }

    #[test]
    fn classifies_all_wild_corpus_buckets() {
        assert_eq!(classify_file(base_input()), DocClass::Ok);

        let mut panic_case = base_input();
        panic_case.rupdf_panicked = true;
        assert_eq!(classify_file(panic_case), DocClass::Panic);

        let mut timeout_case = base_input();
        timeout_case.rupdf_timed_out = true;
        assert_eq!(classify_file(timeout_case), DocClass::Timeout);

        let mut open_diff = base_input();
        open_diff.rupdf_pages = None;
        assert_eq!(classify_file(open_diff), DocClass::OpenDiff);

        let mut all_reject = base_input();
        all_reject.rupdf_pages = None;
        all_reject.mupdf_pages = None;
        all_reject.pdfium_pages = None;
        assert_eq!(classify_file(all_reject), DocClass::AllReject);

        let mut page_diff = base_input();
        page_diff.rupdf_pages = Some(1);
        assert_eq!(classify_file(page_diff), DocClass::PageCountDiff);

        let mut visual_bug = base_input();
        visual_bug.psnr_ru_mu = Some(Some(14.5));
        visual_bug.psnr_ru_pf = Some(Some(15.2));
        visual_bug.psnr_mu_pf = Some(Some(32.0));
        assert_eq!(classify_file(visual_bug), DocClass::VisualBug);

        let mut text_bug = base_input();
        text_bug.word_ru_mu = Some(40.0);
        text_bug.word_ru_pf = Some(45.0);
        text_bug.word_mu_pf = Some(92.0);
        assert_eq!(classify_file(text_bug), DocClass::TextBug);

        let mut tracking_variance = text_bug;
        tracking_variance.tracking_improved = true;
        assert_eq!(classify_file(tracking_variance), DocClass::EngineVariance);

        assert!(is_tracking_join_improvement(
            b"REASONS AND\n",
            b"R E A S O N S A N D\n"
        ));
        assert!(is_tracking_join_improvement(
            b"TRACK TACK",
            b"T R A C K T A C K"
        ));
        assert!(!is_tracking_join_improvement(
            b"WRONG TEXT",
            b"R E A S O N S A N D"
        ));
        assert!(!is_tracking_join_improvement(
            b"REASONS AND",
            b"REASONS AND"
        ));

        let mut variance = base_input();
        variance.psnr_ru_mu = Some(Some(18.0));
        variance.psnr_ru_pf = Some(Some(19.0));
        variance.psnr_mu_pf = Some(Some(20.0));
        assert_eq!(classify_file(variance), DocClass::EngineVariance);

        for cls in DocClass::ALL {
            assert!(!cls.label().is_empty());
            assert!(!cls.description().is_empty());
        }
    }

    #[test]
    fn discovers_pdfs_sorted_and_capped() {
        let unique = std::process::id();
        let base = std::env::temp_dir().join(format!("rupdf-wild-discover-{unique}"));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(base.join("b_suite")).expect("create b_suite");
        fs::create_dir_all(base.join("a_suite")).expect("create a_suite");
        fs::write(base.join("b_suite/z.pdf"), b"%PDF-1.4\n").expect("write z");
        fs::write(base.join("a_suite/a.PDF"), b"%PDF-1.4\n").expect("write a");
        fs::write(base.join("a_suite/ignore.txt"), b"hello").expect("write txt");

        let all = discover_pdfs(&base, 10).expect("discover all");
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].rel_path, "a_suite/a.PDF");
        assert_eq!(all[0].suite, "a_suite");
        assert_eq!(all[1].rel_path, "b_suite/z.pdf");
        assert_eq!(all[1].suite, "b_suite");

        let capped = discover_pdfs(&base, 1).expect("discover capped");
        assert_eq!(capped.len(), 1);
        assert_eq!(capped[0].rel_path, "a_suite/a.PDF");

        let _ = fs::remove_dir_all(&base);
    }
}
