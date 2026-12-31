//! Self-contained CI benchmark runner (`rupdf-parity ci-bench`, gate `C-30`).
//!
//! Synthesizes representative multi-page benchmark PDFs (plus up to 3 real PDFs from
//! `parity/files` when present) and benchmarks `rupdf` (binary when built, otherwise in-process
//! `rupdf::Document`), `mutool` (when available), and optional `PDFium` (`PDFIUM_BIN`) across
//! `info`, `draw` (`150 DPI`), text extraction, and `clean`, computing median wall-clock
//! milliseconds over 5 runs and writing `ci-bench.tsv` to `--out-dir`.

use std::env;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use rupdf::{Document, OpenOptions, RenderConfig, WriteOptions};
use rupdf_codec::{encode_ccitt_g4, encode_flate};
use rupdf_core::CancelToken;
use rupdf_display::{Event, MetadataKey, PageError, PageOptions, PagedDocument};
use rupdf_font::FontLibrary;
use rupdf_pdf::PdfDocument;
use rupdf_stext::StextOptions;

use crate::cases::FILES;
use crate::program::{self, Pdfium};
use crate::tsv;

/// Default number of measured runs per `(fixture, operation)` cell.
const DEFAULT_RUNS: usize = 5;
/// DPI used for the `draw` benchmark operation.
const BENCH_DPI: u32 = 150;
/// Maximum number of leading pages rendered or text-extracted per fixture.
const MAX_BENCH_PAGES: usize = 3;
/// Maximum real corpus PDFs included alongside the synthetic fixtures.
const MAX_CORPUS_PDFS: usize = 3;
/// Maximum corpus PDF size included in the CI benchmark (10 MiB).
const MAX_CORPUS_PDF_BYTES: u64 = 10 * 1024 * 1024;
/// Cooldown before re-measuring a single-cell outlier so 100 ms Linux CFS quota windows clear.
const CFS_COOLDOWN_MS: u64 = 250;
/// Per-operation median `rupdf / mutool` ratio caps enforced when `--max-median-ratio` is set.
const PER_OP_MEDIAN_CAPS: [(&str, f64); 4] = [
    ("info", 1.5),
    ("clean", 2.0),
    ("text", 2.0),
    ("draw-150dpi", 4.5),
];

/// Parsed CLI options for `rupdf-parity ci-bench`.
#[derive(Debug, Clone, PartialEq)]
struct BenchOptions {
    out_dir: PathBuf,
    runs: usize,
    max_median_ratio: Option<f64>,
    max_single_ratio: Option<f64>,
}

/// One benchmark PDF fixture on disk.
#[derive(Debug, Clone)]
struct BenchFixture {
    name: String,
    path: PathBuf,
}

/// How `rupdf` is executed during this benchmark run.
#[derive(Debug, Clone)]
enum RupdfRunner {
    Binary(PathBuf),
    InProcess,
}

impl RupdfRunner {
    fn label(&self) -> &'static str {
        match self {
            Self::Binary(_) => "cli",
            Self::InProcess => "in-process",
        }
    }
}

/// One measured benchmark row written to `ci-bench.tsv`.
#[derive(Debug, Clone)]
struct BenchRow {
    fixture: String,
    operation: &'static str,
    rupdf_mode: &'static str,
    runs: usize,
    rupdf_median_ms: f64,
    mutool_median_ms: Option<f64>,
    pdfium_median_ms: Option<f64>,
}

/// Runs the CI benchmark suite (`rupdf-parity ci-bench [--out-dir DIR]`).
///
/// # Errors
///
/// Fails if arguments are invalid, benchmark fixtures cannot be written, a benchmarked `rupdf`
/// operation fails, or `ci-bench.tsv` cannot be saved.
pub(crate) fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let options = parse_args(root, args)?;
    run_with_options(root, &options)
}

fn parse_args(root: &Path, args: &[&str]) -> Result<BenchOptions, String> {
    let mut out_dir = root.join("target/parity");
    let mut runs = DEFAULT_RUNS;
    let mut max_median_ratio: Option<f64> = None;
    let mut max_single_ratio: Option<f64> = None;
    let mut idx = 0_usize;
    while let Some(&word) = args.get(idx) {
        match word {
            "--out-dir" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a directory path after --out-dir".to_owned())?;
                let candidate = Path::new(raw);
                out_dir = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    root.join(candidate)
                };
                idx += 2;
            }
            "--runs" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a run count after --runs".to_owned())?;
                runs = raw
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --runs value '{raw}'"))?;
                if runs == 0 {
                    return Err("--runs must be at least 1".to_owned());
                }
                idx += 2;
            }
            "--max-median-ratio" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a ratio after --max-median-ratio".to_owned())?;
                max_median_ratio = Some(parse_positive_ratio(raw, "--max-median-ratio")?);
                idx += 2;
            }
            "--max-single-ratio" => {
                let raw = args
                    .get(idx + 1)
                    .ok_or_else(|| "expected a ratio after --max-single-ratio".to_owned())?;
                max_single_ratio = Some(parse_positive_ratio(raw, "--max-single-ratio")?);
                idx += 2;
            }
            other => {
                if let Some(raw) = other.strip_prefix("--max-median-ratio=") {
                    max_median_ratio = Some(parse_positive_ratio(raw, "--max-median-ratio")?);
                    idx += 1;
                } else if let Some(raw) = other.strip_prefix("--max-single-ratio=") {
                    max_single_ratio = Some(parse_positive_ratio(raw, "--max-single-ratio")?);
                    idx += 1;
                } else {
                    return Err(format!("unknown ci-bench option '{other}'"));
                }
            }
        }
    }
    Ok(BenchOptions {
        out_dir,
        runs,
        max_median_ratio,
        max_single_ratio,
    })
}

fn parse_positive_ratio(raw: &str, flag: &str) -> Result<f64, String> {
    let ratio = raw
        .parse::<f64>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))?;
    if !ratio.is_finite() || ratio <= 0.0 {
        return Err(format!("{flag} must be a positive finite number"));
    }
    Ok(ratio)
}

fn run_with_options(root: &Path, options: &BenchOptions) -> Result<(), String> {
    fs::create_dir_all(&options.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", options.out_dir.display()))?;
    let work_dir_guard = WorkDirGuard::create(&options.out_dir)?;
    let work_dir = work_dir_guard.path();

    let fixtures = prepare_fixtures(root, work_dir)?;
    verify_real_pdf_fast_paths(&fixtures)?;
    let rupdf_runner = detect_rupdf_runner(root);
    let mutool_bin = detect_mutool_binary();
    let pdfium_bin = program::detect_pdfium_binary();
    let open_opts = OpenOptions::new().with_fonts(Arc::new(FontLibrary::bundled()));

    println!(
        "ci-bench: {} fixture(s), {} run(s)/op, rupdf={}, mutool={}, pdfium={}, work_dir={}",
        fixtures.len(),
        options.runs,
        rupdf_runner.label(),
        mutool_bin
            .as_ref()
            .map_or("unavailable", |p| p.to_str().unwrap_or("mutool")),
        pdfium_bin
            .as_ref()
            .map_or("unavailable", |(_, ver)| ver.as_str()),
        work_dir.display()
    );

    let operations: [(&'static str, BenchOp); 4] = [
        ("info", BenchOp::Info),
        ("draw-150dpi", BenchOp::Draw150),
        ("text", BenchOp::Text),
        ("clean", BenchOp::Clean),
    ];

    let cell_env = BenchCellEnv {
        rupdf_runner: &rupdf_runner,
        open_opts: &open_opts,
        mutool_bin: mutool_bin.as_deref(),
        pdfium_bin: pdfium_bin.as_ref().map(|(bin, _)| bin.as_path()),
        work_dir,
        runs: options.runs,
    };

    let mut cells = Vec::with_capacity(fixtures.len() * operations.len());
    let mut mutool_failures = Vec::new();
    for fixture in &fixtures {
        for &(op_name, op) in &operations {
            let cell = measure_cell(&cell_env, fixture, op_name, op, &mut mutool_failures)?;
            cells.push(cell);
        }
    }

    // Re-measure any single-cell outlier once after a short cooldown so transient runner spikes do
    // not flake strict `--max-single-ratio` gates, while genuine regressions still fail.
    if let Some(limit) = options.max_single_ratio {
        for (idx, cell) in cells.iter_mut().enumerate() {
            if let Some(prev_mutool) = cell.row.mutool_median_ms
                && exceeds_single_ratio(&cell.row, limit)
            {
                let fixture = &fixtures[idx / operations.len()];
                let (op_name, op) = operations[idx % operations.len()];
                let prev_ratio = cell.row.rupdf_median_ms / prev_mutool;
                eprintln!(
                    "ci-bench: re-measuring {}/{op_name} once after outlier ratio \
                     {prev_ratio:.2}x > {limit:.2}x (rupdf={:.2}ms samples={}, \
                     mutool={prev_mutool:.2}ms samples={})",
                    fixture.name,
                    cell.row.rupdf_median_ms,
                    format_samples(&cell.rupdf_samples),
                    format_samples(&cell.mutool_samples),
                );
                thread::sleep(Duration::from_millis(CFS_COOLDOWN_MS));
                let retried = measure_cell(&cell_env, fixture, op_name, op, &mut mutool_failures)?;
                eprintln!(
                    "ci-bench: re-measured {}/{op_name} -> rupdf={:.2}ms samples={}, \
                     mutool={:.2}ms samples={}",
                    fixture.name,
                    retried.row.rupdf_median_ms,
                    format_samples(&retried.rupdf_samples),
                    retried.row.mutool_median_ms.unwrap_or(0.0),
                    format_samples(&retried.mutool_samples),
                );
                *cell = retried;
            }
        }
    }

    let rows: Vec<BenchRow> = cells.into_iter().map(|cell| cell.row).collect();
    let tsv_path = options.out_dir.join("ci-bench.tsv");
    write_bench_tsv(&tsv_path, &rows)?;
    let summary = print_summary_table(&rows);
    println!("ci-bench report written to {}", tsv_path.display());

    drop(work_dir_guard);
    enforce_median_ratio(
        &summary,
        &mutool_failures,
        options.max_median_ratio,
        &tsv_path,
    )?;
    enforce_single_ratio(&rows, &mutool_failures, options.max_single_ratio, &tsv_path)
}

/// RAII temporary working directory that prefers RAM-backed `/dev/shm` on Unix to avoid ext4
/// dirty-page writeback throttling when writing multi-gigabyte PPM outputs, falling back to
/// `out_dir/ci-bench-work` elsewhere.
struct WorkDirGuard(PathBuf);

impl WorkDirGuard {
    fn create(out_dir: &Path) -> Result<Self, String> {
        #[cfg(unix)]
        if let Some(shm_dir) = create_shm_work_dir() {
            return Ok(Self(shm_dir));
        }

        let fallback = out_dir.join("ci-bench-work");
        let _ = fs::remove_dir_all(&fallback);
        fs::create_dir_all(&fallback)
            .map_err(|err| format!("cannot create {}: {err}", fallback.display()))?;
        Ok(Self(fallback))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for WorkDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(unix)]
fn create_shm_work_dir() -> Option<PathBuf> {
    use std::sync::atomic::{AtomicU64, Ordering};

    static SHM_SEQ: AtomicU64 = AtomicU64::new(0);

    let shm_root = Path::new("/dev/shm");
    if !shm_root.is_dir() {
        return None;
    }
    let seq = SHM_SEQ.fetch_add(1, Ordering::Relaxed);
    let candidate = shm_root.join(format!("rupdf-ci-bench-{}-{seq}", std::process::id()));
    let _ = fs::remove_dir_all(&candidate);
    fs::create_dir_all(&candidate).ok()?;
    Some(candidate)
}

fn format_samples(samples: &[f64]) -> String {
    let mut out = String::from("[");
    for (idx, value) in samples.iter().enumerate() {
        if idx > 0 {
            out.push_str(", ");
        }
        let _ = write!(out, "{value:.2}");
    }
    out.push(']');
    out
}

fn exceeds_single_ratio(row: &BenchRow, limit: f64) -> bool {
    row.mutool_median_ms
        .is_some_and(|mutool_ms| mutool_ms > 0.0 && row.rupdf_median_ms / mutool_ms > limit)
}

fn enforce_single_ratio(
    rows: &[BenchRow],
    mutool_failures: &[String],
    max_single_ratio: Option<f64>,
    tsv_path: &Path,
) -> Result<(), String> {
    let Some(limit) = max_single_ratio else {
        return Ok(());
    };
    if !mutool_failures.is_empty() {
        return Err(format!(
            "ci-bench gate C-30 failed: {} mutool comparison cell(s) failed ({}) (see {})",
            mutool_failures.len(),
            mutool_failures.join("; "),
            tsv_path.display()
        ));
    }
    let mut compared = 0usize;
    for row in rows {
        if let Some(mutool_ms) = row.mutool_median_ms
            && mutool_ms > 0.0
        {
            compared += 1;
            if exceeds_single_ratio(row, limit) {
                let ratio = row.rupdf_median_ms / mutool_ms;
                return Err(format!(
                    "ci-bench gate C-30 failed: {}/{} rupdf/mutool ratio {ratio:.2}x \
                     exceeds --max-single-ratio {limit:.2}x (see {})",
                    row.fixture,
                    row.operation,
                    tsv_path.display()
                ));
            }
        }
    }
    if compared == 0 {
        return Err(format!(
            "ci-bench gate C-30 failed: --max-single-ratio {limit:.2}x was requested, \
             but mutool produced no valid comparison samples (see {})",
            tsv_path.display()
        ));
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq)]
struct BenchSummary {
    overall_ratio: Option<f64>,
    per_op_ratios: Vec<(&'static str, f64)>,
}

fn enforce_median_ratio(
    summary: &BenchSummary,
    mutool_failures: &[String],
    max_median_ratio: Option<f64>,
    tsv_path: &Path,
) -> Result<(), String> {
    let Some(limit) = max_median_ratio else {
        return Ok(());
    };
    if !mutool_failures.is_empty() {
        return Err(format!(
            "ci-bench gate C-30 failed: {} mutool comparison cell(s) failed ({}) (see {})",
            mutool_failures.len(),
            mutool_failures.join("; "),
            tsv_path.display()
        ));
    }
    let Some(actual) = summary.overall_ratio else {
        return Err(format!(
            "ci-bench gate C-30 failed: --max-median-ratio {limit:.2}x was requested, \
             but mutool produced no valid comparison samples (see {})",
            tsv_path.display()
        ));
    };
    if actual > limit {
        return Err(format!(
            "ci-bench gate C-30 failed: overall median rupdf/mutool ratio {actual:.2}x \
             exceeds --max-median-ratio {limit:.2}x (see {})",
            tsv_path.display()
        ));
    }
    for &(op_name, op_cap) in &PER_OP_MEDIAN_CAPS {
        let Some(&(_, op_ratio)) = summary
            .per_op_ratios
            .iter()
            .find(|&&(name, _)| name == op_name)
        else {
            return Err(format!(
                "ci-bench gate C-30 failed: missing mutool comparison ratio for operation \
                 '{op_name}' (see {})",
                tsv_path.display()
            ));
        };
        if op_ratio > op_cap {
            return Err(format!(
                "ci-bench gate C-30 failed: operation '{op_name}' median rupdf/mutool ratio \
                 {op_ratio:.2}x exceeds per-operation cap {op_cap:.2}x (see {})",
                tsv_path.display()
            ));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BenchOp {
    Info,
    Draw150,
    Text,
    Clean,
}

fn detect_rupdf_runner(root: &Path) -> RupdfRunner {
    if let Some(explicit) = env::var_os("RUPDF_BIN") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return RupdfRunner::Binary(path);
        }
    }
    let suffix = env::consts::EXE_SUFFIX;
    for candidate in [
        root.join(format!("target/release/rupdf{suffix}")),
        root.join(format!("target/debug/rupdf{suffix}")),
    ] {
        if candidate.is_file() {
            return RupdfRunner::Binary(candidate);
        }
    }
    RupdfRunner::InProcess
}

fn detect_mutool_binary() -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(explicit) = env::var("MUTOOL_BIN") {
        let trimmed = explicit.trim();
        if !trimmed.is_empty() {
            candidates.push(PathBuf::from(trimmed));
        }
    }
    candidates.push(PathBuf::from("mutool"));

    for candidate in candidates {
        let Ok(output) = Command::new(&candidate)
            .arg("-v")
            .stdin(Stdio::null())
            .output()
        else {
            continue;
        };
        let combined = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
        .to_ascii_lowercase();
        if combined.contains("mutool") || combined.contains("mupdf") {
            return Some(candidate);
        }
    }
    None
}

fn prepare_fixtures(root: &Path, work_dir: &Path) -> Result<Vec<BenchFixture>, String> {
    let mut fixtures = Vec::new();

    let synthetic: [(&str, Vec<u8>); 7] = [
        ("synth-text-12p", build_text_benchmark_pdf(12)),
        ("synth-vector-8p", build_vector_benchmark_pdf(8)),
        ("synth-mixed-6p", build_mixed_benchmark_pdf(6)),
        ("synth-scan-1bit-3p", build_scan_1bit_benchmark_pdf(3)),
        ("synth-office-fonts-4p", build_office_fonts_benchmark_pdf(4)),
        ("synth-db-report-3p", build_db_report_benchmark_pdf(3)),
        ("synth-nested-plot-2p", build_nested_plot_benchmark_pdf()),
    ];
    for (name, bytes) in synthetic {
        let path = work_dir.join(format!("{name}.pdf"));
        fs::write(&path, bytes).map_err(|err| format!("cannot write {}: {err}", path.display()))?;
        fixtures.push(BenchFixture {
            name: name.to_owned(),
            path,
        });
    }

    let corpus_dir = root.join(FILES);
    if corpus_dir.is_dir() {
        let mut pdfs = Vec::new();
        collect_valid_corpus_pdfs(&corpus_dir, &mut pdfs);
        pdfs.sort();
        for path in pdfs.into_iter().take(MAX_CORPUS_PDFS) {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("corpus")
                .to_owned();
            fixtures.push(BenchFixture {
                name: format!("corpus-{stem}"),
                path,
            });
        }
    }

    Ok(fixtures)
}

fn collect_valid_corpus_pdfs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if path.is_dir() {
            if matches!(name, "damaged" | "encrypted") || name.starts_with('.') {
                continue;
            }
            collect_valid_corpus_pdfs(&path, out);
        } else if path.is_file()
            && path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            && let Ok(meta) = fs::metadata(&path)
            && meta.len() > 0
            && meta.len() <= MAX_CORPUS_PDF_BYTES
        {
            out.push(path);
        }
    }
}

struct BenchCellEnv<'a> {
    rupdf_runner: &'a RupdfRunner,
    open_opts: &'a OpenOptions,
    mutool_bin: Option<&'a Path>,
    pdfium_bin: Option<&'a Path>,
    work_dir: &'a Path,
    runs: usize,
}

struct MeasuredCell {
    row: BenchRow,
    rupdf_samples: Vec<f64>,
    mutool_samples: Vec<f64>,
}

#[derive(Clone, Copy)]
enum EngineSlot {
    Rupdf,
    Mutool,
    Pdfium,
}

/// Cyclic execution orders rotated per repetition so no engine is phase-locked behind another.
const ENGINE_ORDERS: [[EngineSlot; 3]; 3] = [
    [EngineSlot::Rupdf, EngineSlot::Mutool, EngineSlot::Pdfium],
    [EngineSlot::Mutool, EngineSlot::Pdfium, EngineSlot::Rupdf],
    [EngineSlot::Pdfium, EngineSlot::Rupdf, EngineSlot::Mutool],
];

struct CellOutputGuard<'a> {
    work_dir: &'a Path,
    fixture_name: &'a str,
    op: BenchOp,
}

impl Drop for CellOutputGuard<'_> {
    fn drop(&mut self) {
        cleanup_cell_outputs(self.work_dir, self.fixture_name, self.op);
    }
}

/// Deletes temporary outputs written by a single `(fixture, op)` benchmark cell while leaving the
/// input fixture PDFs intact, keeping peak `/dev/shm` usage small (`< 60 MB`).
fn cleanup_cell_outputs(work_dir: &Path, fixture_name: &str, op: BenchOp) {
    match op {
        BenchOp::Info => {}
        BenchOp::Draw150 => {
            let _ = fs::remove_dir_all(work_dir.join(format!("pdfium-{fixture_name}")));
            let rupdf_prefix = format!("rupdf-{fixture_name}-");
            let mutool_prefix = format!("mutool-{fixture_name}-");
            if let Ok(entries) = fs::read_dir(work_dir) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if let Some(name) = path.file_name().and_then(|n| n.to_str())
                        && name.ends_with(".ppm")
                        && (name.starts_with(&rupdf_prefix) || name.starts_with(&mutool_prefix))
                    {
                        let _ = fs::remove_file(path);
                    }
                }
            }
        }
        BenchOp::Text => {
            for tag in ["rupdf", "mutool", "pdfium"] {
                let _ = fs::remove_file(work_dir.join(format!("{tag}-{fixture_name}.txt")));
            }
        }
        BenchOp::Clean => {
            for tag in ["rupdf", "mutool"] {
                let _ = fs::remove_file(work_dir.join(format!("{tag}-{fixture_name}-clean.pdf")));
            }
        }
    }
}

fn measure_cell(
    env: &BenchCellEnv<'_>,
    fixture: &BenchFixture,
    op_name: &'static str,
    op: BenchOp,
    mutool_failures: &mut Vec<String>,
) -> Result<MeasuredCell, String> {
    let _cell_cleanup = CellOutputGuard {
        work_dir: env.work_dir,
        fixture_name: &fixture.name,
        op,
    };

    let rupdf_args = match env.rupdf_runner {
        RupdfRunner::Binary(_) => Some(build_cli_args(true, fixture, op, env.work_dir)),
        RupdfRunner::InProcess => None,
    };
    let mutool_args = env
        .mutool_bin
        .map(|_| build_cli_args(false, fixture, op, env.work_dir));
    let pdfium_args =
        env.pdfium_bin
            .and_then(|_| match build_pdfium_args(fixture, op, env.work_dir) {
                Ok(args) => args,
                Err(err) => {
                    eprintln!(
                        "ci-bench: pdfium setup failed on {}/{op_name}: {err}",
                        fixture.name
                    );
                    None
                }
            });

    let run_rupdf_once = || -> Result<f64, String> {
        match (env.rupdf_runner, rupdf_args.as_deref()) {
            (RupdfRunner::Binary(bin), Some(args)) => run_cli_once(bin, args, fixture, op),
            _ => run_in_process_once(env.open_opts, fixture, op),
        }
    };

    let mut mutool_active = mutool_args.is_some();
    let mut pdfium_active = pdfium_args.is_some();

    // 1 unmeasured warmup per engine so cold-start caches and shared-library loading do not skew
    // measured repetitions.
    run_rupdf_once()?;
    if mutool_active
        && let (Some(bin), Some(args)) = (env.mutool_bin, mutool_args.as_deref())
        && let Err(err) = run_cli_once(bin, args, fixture, op)
    {
        mutool_failures.push(format!("{}/{op_name}: {err}", fixture.name));
        mutool_active = false;
    }
    if pdfium_active
        && let (Some(bin), Some(args)) = (env.pdfium_bin, pdfium_args.as_deref())
        && let Err(err) = run_cli_once(bin, args, fixture, op)
    {
        eprintln!(
            "ci-bench: pdfium failed on {}/{op_name}: {err}",
            fixture.name
        );
        pdfium_active = false;
    }

    // Interleave engines with a per-repetition cyclic rotation `(rep % 3)` so no engine is ever
    // phase-locked behind another engine's output writes or bursts.
    let mut rupdf_samples = Vec::with_capacity(env.runs);
    let mut mutool_samples = Vec::with_capacity(env.runs);
    let mut pdfium_samples = Vec::with_capacity(env.runs);

    for rep in 0..env.runs {
        for engine in ENGINE_ORDERS[rep % ENGINE_ORDERS.len()] {
            match engine {
                EngineSlot::Rupdf => rupdf_samples.push(run_rupdf_once()?),
                EngineSlot::Mutool => {
                    if mutool_active
                        && let (Some(bin), Some(args)) = (env.mutool_bin, mutool_args.as_deref())
                    {
                        match run_cli_once(bin, args, fixture, op) {
                            Ok(ms) => mutool_samples.push(ms),
                            Err(err) => {
                                mutool_failures.push(format!("{}/{op_name}: {err}", fixture.name));
                                mutool_active = false;
                            }
                        }
                    }
                }
                EngineSlot::Pdfium => {
                    if pdfium_active
                        && let (Some(bin), Some(args)) = (env.pdfium_bin, pdfium_args.as_deref())
                    {
                        match run_cli_once(bin, args, fixture, op) {
                            Ok(ms) => pdfium_samples.push(ms),
                            Err(err) => {
                                eprintln!(
                                    "ci-bench: pdfium failed on {}/{op_name}: {err}",
                                    fixture.name
                                );
                                pdfium_active = false;
                            }
                        }
                    }
                }
            }
        }
    }

    let mut rupdf_sorted = rupdf_samples.clone();
    let mut mutool_sorted = mutool_samples.clone();
    let row = BenchRow {
        fixture: fixture.name.clone(),
        operation: op_name,
        rupdf_mode: env.rupdf_runner.label(),
        runs: env.runs,
        rupdf_median_ms: median_ms(&mut rupdf_sorted),
        mutool_median_ms: (mutool_active && !mutool_sorted.is_empty())
            .then(|| median_ms(&mut mutool_sorted)),
        pdfium_median_ms: (pdfium_active && !pdfium_samples.is_empty())
            .then(|| median_ms(&mut pdfium_samples)),
    };
    Ok(MeasuredCell {
        row,
        rupdf_samples,
        mutool_samples,
    })
}

fn build_cli_args(
    is_rupdf: bool,
    fixture: &BenchFixture,
    op: BenchOp,
    work_dir: &Path,
) -> Vec<String> {
    let input = fixture.path.to_string_lossy().into_owned();
    let tag = if is_rupdf { "rupdf" } else { "mutool" };
    let ppm_out = work_dir
        .join(format!("{tag}-{}-%d.ppm", fixture.name))
        .to_string_lossy()
        .into_owned();
    let txt_out = work_dir
        .join(format!("{tag}-{}.txt", fixture.name))
        .to_string_lossy()
        .into_owned();
    let clean_out = work_dir
        .join(format!("{tag}-{}-clean.pdf", fixture.name))
        .to_string_lossy()
        .into_owned();
    let dpi_str = BENCH_DPI.to_string();
    let range = format!("1-{MAX_BENCH_PAGES}");

    match op {
        BenchOp::Info => vec!["info".to_owned(), input],
        BenchOp::Draw150 => {
            let mut cmd = vec![
                "draw".to_owned(),
                "-q".to_owned(),
                "-r".to_owned(),
                dpi_str,
                "-F".to_owned(),
                "ppm".to_owned(),
                "-o".to_owned(),
                ppm_out,
            ];
            if is_rupdf {
                cmd.push("-T".to_owned());
                cmd.push("1".to_owned());
            }
            cmd.push(input);
            cmd.push(range);
            cmd
        }
        BenchOp::Text => vec![
            "draw".to_owned(),
            "-q".to_owned(),
            "-F".to_owned(),
            "txt".to_owned(),
            "-o".to_owned(),
            txt_out,
            input,
            range,
        ],
        BenchOp::Clean => vec!["clean".to_owned(), input, clean_out],
    }
}

fn run_cli_once(
    binary: &Path,
    args: &[String],
    fixture: &BenchFixture,
    op: BenchOp,
) -> Result<f64, String> {
    let t0 = Instant::now();
    let status = Command::new(binary)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|err| format!("failed to run {}: {err}", binary.display()))?;
    let elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0;
    if !status.success() {
        return Err(format!(
            "{} exited with {:?} on {} ({op:?})",
            binary.display(),
            status.code(),
            fixture.name
        ));
    }
    Ok(elapsed_ms)
}

fn run_in_process_once(
    open_opts: &OpenOptions,
    fixture: &BenchFixture,
    op: BenchOp,
) -> Result<f64, String> {
    let t0 = Instant::now();
    let doc = Document::open_with(&fixture.path, open_opts)
        .map_err(|err| format!("in-process open {} failed: {err}", fixture.name))?;
    match op {
        BenchOp::Info => {
            let _pages = doc.page_count();
            let _title = doc.metadata(MetadataKey::Title);
            let _fmt = doc.metadata(MetadataKey::Format);
            let _outline = doc.outline();
        }
        BenchOp::Draw150 => {
            let limit = doc.page_count().min(MAX_BENCH_PAGES);
            let cfg = RenderConfig::for_dpi(BENCH_DPI as f32);
            for page_idx in 0..limit {
                let page = doc
                    .page(page_idx)
                    .map_err(|err| format!("page {page_idx} failed: {err}"))?;
                let pixmap = page
                    .render(&cfg)
                    .map_err(|err| format!("render page {page_idx} failed: {err}"))?;
                if pixmap.width() == 0 || pixmap.height() == 0 {
                    return Err(format!("empty pixmap for {} page {page_idx}", fixture.name));
                }
            }
        }
        BenchOp::Text => {
            let limit = doc.page_count().min(MAX_BENCH_PAGES);
            let text_opts = StextOptions::default();
            for page_idx in 0..limit {
                let page = doc
                    .page(page_idx)
                    .map_err(|err| format!("page {page_idx} failed: {err}"))?;
                let text_page = page
                    .text(&text_opts)
                    .map_err(|err| format!("text page {page_idx} failed: {err}"))?;
                let _blocks = text_page.blocks().len();
            }
        }
        BenchOp::Clean => {
            let saved = doc
                .save_pdf(&WriteOptions::default())
                .map_err(|err| format!("save_pdf {} failed: {err}", fixture.name))?;
            if saved.is_empty() {
                return Err(format!("empty clean output for {}", fixture.name));
            }
        }
    }
    Ok(t0.elapsed().as_secs_f64() * 1000.0)
}

fn build_pdfium_args(
    fixture: &BenchFixture,
    op: BenchOp,
    work_dir: &Path,
) -> Result<Option<Vec<String>>, String> {
    let input = fixture.path.to_string_lossy().into_owned();
    let args = match op {
        BenchOp::Draw150 => {
            let out_dir = work_dir.join(format!("pdfium-{}", fixture.name));
            fs::create_dir_all(&out_dir)
                .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;
            Pdfium::draw_args(
                &input,
                BENCH_DPI,
                MAX_BENCH_PAGES,
                &out_dir.to_string_lossy(),
                None,
            )
        }
        BenchOp::Text => {
            let txt_out = work_dir
                .join(format!("pdfium-{}.txt", fixture.name))
                .to_string_lossy()
                .into_owned();
            Pdfium::text_args(&input, MAX_BENCH_PAGES, &txt_out, None)
        }
        BenchOp::Info | BenchOp::Clean => return Ok(None),
    };
    Ok(Some(args))
}

pub(crate) fn median_ms(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    let mid = values.len() / 2;
    match (values.get(mid.wrapping_sub(1)), values.get(mid)) {
        (Some(low), Some(high)) if values.len().is_multiple_of(2) => f64::midpoint(*low, *high),
        (_, Some(high)) => *high,
        _ => 0.0,
    }
}

fn write_bench_tsv(path: &Path, rows: &[BenchRow]) -> Result<(), String> {
    let columns = [
        "fixture",
        "operation",
        "rupdf_mode",
        "runs",
        "rupdf_median_ms",
        "mutool_median_ms",
        "ratio_rupdf_over_mutool",
        "pdfium_median_ms",
        "ratio_rupdf_over_pdfium",
    ];
    let formatted = rows.iter().map(|row| {
        let (mutool_col, ratio_col) = match row.mutool_median_ms {
            Some(ref_ms) if ref_ms > 0.0 => (
                format!("{ref_ms:.2}"),
                format!("{:.3}", row.rupdf_median_ms / ref_ms),
            ),
            Some(ref_ms) => (format!("{ref_ms:.2}"), "-".to_owned()),
            None => ("-".to_owned(), "-".to_owned()),
        };
        let (pdfium_col, pdfium_ratio_col) = match row.pdfium_median_ms {
            Some(ref_ms) if ref_ms > 0.0 => (
                format!("{ref_ms:.2}"),
                format!("{:.3}", row.rupdf_median_ms / ref_ms),
            ),
            Some(ref_ms) => (format!("{ref_ms:.2}"), "-".to_owned()),
            None => ("-".to_owned(), "-".to_owned()),
        };
        [
            row.fixture.clone(),
            row.operation.to_owned(),
            row.rupdf_mode.to_owned(),
            row.runs.to_string(),
            format!("{:.2}", row.rupdf_median_ms),
            mutool_col,
            ratio_col,
            pdfium_col,
            pdfium_ratio_col,
        ]
    });
    tsv::write(path, columns, formatted)
}

fn print_summary_table(rows: &[BenchRow]) -> BenchSummary {
    println!(
        "{:<24} {:<12} {:>10} {:>11} {:>8} {:>11} {:>9}",
        "fixture", "operation", "rupdf(ms)", "mutool(ms)", "vs_mu", "pdfium(ms)", "vs_pdfium"
    );
    let mut ratios = Vec::new();
    let mut pdfium_ratios = Vec::new();
    for row in rows {
        let (mutool_text, ratio_text) = match row.mutool_median_ms {
            Some(ref_ms) if ref_ms > 0.0 => {
                let ratio = row.rupdf_median_ms / ref_ms;
                ratios.push(ratio);
                (format!("{ref_ms:.2}"), format!("{ratio:.2}x"))
            }
            Some(ref_ms) => (format!("{ref_ms:.2}"), "-".to_owned()),
            None => ("-".to_owned(), "-".to_owned()),
        };
        let (pdfium_text, pdfium_ratio_text) = match row.pdfium_median_ms {
            Some(ref_ms) if ref_ms > 0.0 => {
                let ratio = row.rupdf_median_ms / ref_ms;
                pdfium_ratios.push(ratio);
                (format!("{ref_ms:.2}"), format!("{ratio:.2}x"))
            }
            Some(ref_ms) => (format!("{ref_ms:.2}"), "-".to_owned()),
            None => ("-".to_owned(), "-".to_owned()),
        };
        println!(
            "{:<24} {:<12} {:>10.2} {:>11} {:>8} {:>11} {:>9}",
            row.fixture,
            row.operation,
            row.rupdf_median_ms,
            mutool_text,
            ratio_text,
            pdfium_text,
            pdfium_ratio_text
        );
    }
    let mut per_op_ratios = Vec::new();
    for &(op_name, _) in &PER_OP_MEDIAN_CAPS {
        let mut op_ratios: Vec<f64> = rows
            .iter()
            .filter(|row| row.operation == op_name)
            .filter_map(|row| {
                row.mutool_median_ms
                    .filter(|&ref_ms| ref_ms > 0.0)
                    .map(|ref_ms| row.rupdf_median_ms / ref_ms)
            })
            .collect();
        if !op_ratios.is_empty() {
            let op_median = median_ms(&mut op_ratios);
            println!("  {op_name:<12} median rupdf/mutool ratio: {op_median:.2}x");
            per_op_ratios.push((op_name, op_median));
        }
        let mut op_pdfium_ratios: Vec<f64> = rows
            .iter()
            .filter(|row| row.operation == op_name)
            .filter_map(|row| {
                row.pdfium_median_ms
                    .filter(|&ref_ms| ref_ms > 0.0)
                    .map(|ref_ms| row.rupdf_median_ms / ref_ms)
            })
            .collect();
        if !op_pdfium_ratios.is_empty() {
            let op_median = median_ms(&mut op_pdfium_ratios);
            println!("  {op_name:<12} median rupdf/pdfium ratio: {op_median:.2}x");
        }
    }
    let overall_ratio = if ratios.is_empty() {
        None
    } else {
        let overall = median_ms(&mut ratios);
        println!("overall median rupdf/mutool ratio: {overall:.2}x");
        Some(overall)
    };
    if !pdfium_ratios.is_empty() {
        let overall_pdfium = median_ms(&mut pdfium_ratios);
        println!("overall median rupdf/pdfium ratio: {overall_pdfium:.2}x");
    }
    BenchSummary {
        overall_ratio,
        per_op_ratios,
    }
}

// =========================================================================
// Synthetic Multi-Page Benchmark PDF Generators
// =========================================================================

fn assemble_pdf(objects: &[Vec<u8>], catalog_id: usize) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0_usize);
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let obj_num = idx + 1;
        out.extend_from_slice(format!("{obj_num} 0 obj\n").as_bytes());
        out.extend_from_slice(body);
        if !body.ends_with(b"\n") {
            out.push(b'\n');
        }
        out.extend_from_slice(b"endobj\n");
    }
    let xref_offset = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {count}\n0000000000 65535 f \n").as_bytes());
    for &offset in &offsets[1..] {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {count} /Root {catalog_id} 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n"
        )
        .as_bytes(),
    );
    out
}

fn compressed_stream_obj(raw: &[u8]) -> Vec<u8> {
    let compressed = encode_flate(raw, 6);
    let mut obj = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed.len()
    )
    .into_bytes();
    obj.extend_from_slice(&compressed);
    obj.extend_from_slice(b"\nendstream");
    obj
}

fn build_text_benchmark_pdf(page_count: usize) -> Vec<u8> {
    let mut objects = Vec::with_capacity(4 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 5 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".to_vec());

    for page in 0..page_count {
        let content_id = 6 + page * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream = String::new();
        let _ = writeln!(
            stream,
            "BT /F2 16 Tf 54 736 Td (RuPDF CI Benchmark Section {}) Tj ET",
            page + 1
        );
        stream.push_str("BT /F1 10 Tf 54 712 Td 14 TL\n");
        for line in 0..42_usize {
            let _ = writeln!(
                stream,
                "(Page {} Line {:02}: Deterministic typography throughput benchmark payload 0123456789.) Tj T*",
                page + 1,
                line + 1
            );
        }
        stream.push_str("ET\n");
        objects.push(compressed_stream_obj(stream.as_bytes()));
    }
    assemble_pdf(&objects, 1)
}

fn build_vector_benchmark_pdf(page_count: usize) -> Vec<u8> {
    let mut objects = Vec::with_capacity(3 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 4 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());

    for page in 0..page_count {
        let content_id = 5 + page * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream = String::new();
        let _ = writeln!(
            stream,
            "BT /F1 14 Tf 54 740 Td (Vector Benchmark Page {}) Tj ET",
            page + 1
        );
        for row in 0..16_usize {
            let y = 80 + row * 38;
            let shade = (row as f32) / 18.0;
            let _ = writeln!(
                stream,
                "q {shade:.2} 0.35 0.65 rg 54 {y} 504 22 re f \
                 0.1 0.1 0.1 RG 1.2 w 54 {y} m 220 {} 390 {} 558 {y} c S Q",
                y + 28,
                y.saturating_sub(14)
            );
        }
        objects.push(compressed_stream_obj(stream.as_bytes()));
    }
    assemble_pdf(&objects, 1)
}

fn build_mixed_benchmark_pdf(page_count: usize) -> Vec<u8> {
    let mut pixels = Vec::with_capacity(32 * 32 * 3);
    for y in 0..32_u8 {
        for x in 0..32_u8 {
            pixels.push(x.wrapping_mul(8));
            pixels.push(y.wrapping_mul(8));
            pixels.push(x.wrapping_add(y).wrapping_mul(4));
        }
    }
    let compressed_img = encode_flate(&pixels, 6);
    let mut img_obj = format!(
        "<< /Type /XObject /Subtype /Image /Width 32 /Height 32 /ColorSpace /DeviceRGB \
         /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed_img.len()
    )
    .into_bytes();
    img_obj.extend_from_slice(&compressed_img);
    img_obj.extend_from_slice(b"\nendstream");

    let mut objects = Vec::with_capacity(4 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 5 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    objects.push(img_obj);

    for page in 0..page_count {
        let content_id = 6 + page * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R >> /XObject << /Im1 4 0 R >> >> \
                 /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream = String::new();
        let _ = writeln!(
            stream,
            "q 180 0 0 180 54 540 cm /Im1 Do Q\n\
             q 0.92 0.95 0.99 rg 260 540 298 180 re f Q\n\
             BT /F1 13 Tf 274 690 Td (Mixed Benchmark Page {}) Tj ET",
            page + 1
        );
        stream.push_str("BT /F1 10 Tf 54 500 Td 14 TL\n");
        for line in 0..24_usize {
            let _ = writeln!(
                stream,
                "(Row {:02}: Raster image + vector panel + compressed text stream.) Tj T*",
                line + 1
            );
        }
        stream.push_str("ET\n");
        objects.push(compressed_stream_obj(stream.as_bytes()));
    }
    assemble_pdf(&objects, 1)
}

/// Builds a multi-page 1-bit CCITT Group 4 monochrome scan (`2000x2600` pixels per page) so
/// 150 DPI rendering exercises `PdfImage::decode_packed_1bit` + packed box downsampling.
fn build_scan_1bit_benchmark_pdf(page_count: usize) -> Vec<u8> {
    const W: usize = 2000;
    const H: usize = 2600;
    let row_bytes = W.div_ceil(8);
    let mut raw = vec![0x00_u8; row_bytes * H];
    // Draw horizontal text-like scan bands (black = 1 in CCITT input when BlackIs1=false -> white
    // background with black stripes).
    for y in (120..H - 120).step_by(40) {
        for dy in 0..6 {
            let row = &mut raw[(y + dy) * row_bytes..(y + dy + 1) * row_bytes];
            for (i, byte) in row.iter_mut().enumerate().take(row_bytes - 20).skip(20) {
                *byte = if (i + dy).is_multiple_of(7) {
                    0x00
                } else {
                    0xAA
                };
            }
        }
    }
    let ccitt = encode_ccitt_g4(&raw, W as u32, H as u32).expect("encode CCITT G4 scan");
    let mut img_obj = format!(
        "<< /Type /XObject /Subtype /Image /Width {W} /Height {H} /ColorSpace /DeviceGray \
         /BitsPerComponent 1 /Filter /CCITTFaxDecode \
         /DecodeParms << /K -1 /Columns {W} /Rows {H} /BlackIs1 false >> /Length {} >>\nstream\n",
        ccitt.len()
    )
    .into_bytes();
    img_obj.extend_from_slice(&ccitt);
    img_obj.extend_from_slice(b"\nendstream");

    let mut objects = Vec::with_capacity(3 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 4 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(img_obj);

    for _ in 0..page_count {
        let content_id = objects.len() + 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /XObject << /Scan 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        objects.push(compressed_stream_obj(b"q 612 0 0 792 0 0 cm /Scan Do Q\n"));
    }
    assemble_pdf(&objects, 1)
}

/// Builds a PDF referencing non-embedded Windows/Office fonts (`Arial`, `Arial-BoldMT`,
/// `TimesNewRomanPSMT`, `CourierNewPSMT`, `Calibri`) to guard zero-OS-font-scan substitution.
fn build_office_fonts_benchmark_pdf(page_count: usize) -> Vec<u8> {
    let mut objects = Vec::with_capacity(7 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 8 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(
        b"<< /Type /Font /Subtype /TrueType /BaseFont /Arial /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /TrueType /BaseFont /Arial-BoldMT /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /TrueType /BaseFont /TimesNewRomanPSMT /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /TrueType /BaseFont /CourierNewPSMT /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );
    objects.push(
        b"<< /Type /Font /Subtype /TrueType /BaseFont /Calibri /Encoding /WinAnsiEncoding >>"
            .to_vec(),
    );

    for page in 0..page_count {
        let content_id = 9 + page * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R /F5 7 0 R >> >> \
                 /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream = String::new();
        let _ = writeln!(
            stream,
            "BT /F2 15 Tf 54 740 Td (Office Font Alias Benchmark Page {}) Tj ET",
            page + 1
        );
        stream.push_str("BT 54 714 Td 14 TL\n");
        for row in 0..32_usize {
            let font = match row % 4 {
                0 => "F1",
                1 => "F3",
                2 => "F4",
                _ => "F5",
            };
            let _ = writeln!(
                stream,
                "/{font} 10 Tf (Line {:02}: Non-embedded Arial/TimesNewRoman/CourierNew/Calibri sample.) Tj T*",
                row + 1
            );
        }
        stream.push_str("ET\n");
        objects.push(compressed_stream_obj(stream.as_bytes()));
    }
    assemble_pdf(&objects, 1)
}

/// Builds an Oracle-style dense vector/table database report with ~1,500 drawing commands/page
/// (axis-aligned solid cell fills, horizontal/vertical thin rules, and tabular cells).
fn build_db_report_benchmark_pdf(page_count: usize) -> Vec<u8> {
    let mut objects = Vec::with_capacity(3 + page_count * 2);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    let mut kids = String::new();
    for page in 0..page_count {
        let _ = write!(kids, "{} 0 R ", 4 + page * 2);
    }
    objects.push(format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>").into_bytes());
    objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());

    for page in 0..page_count {
        let content_id = 5 + page * 2;
        objects.push(
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
                 /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>"
            )
            .into_bytes(),
        );
        let mut stream = String::with_capacity(64 * 1024);
        let _ = writeln!(
            stream,
            "BT /F1 11 Tf 36 764 Td (Database Report Page {} - 1500 vector commands) Tj ET",
            page + 1
        );
        // 50 rows x 10 columns = 500 cell fills + 500 horizontal borders + 500 vertical borders
        // = 1,500 axis-aligned drawing commands per page.
        stream.push_str("0.5 w 0.2 0.2 0.2 RG\n");
        for row in 0..50_usize {
            let y = 740.0 - (row as f32) * 14.0;
            let shade = if row.is_multiple_of(2) {
                "0.95"
            } else {
                "1.00"
            };
            for col in 0..10_usize {
                let x = 36.0 + (col as f32) * 54.0;
                let _ = writeln!(
                    stream,
                    "{shade} {shade} {shade} rg {x:.1} {y:.1} 54.0 13.5 re f \
                     {x:.1} {y:.1} m {:.1} {y:.1} l S \
                     {x:.1} {y:.1} m {x:.1} {:.1} l S",
                    x + 54.0,
                    y + 13.5
                );
            }
        }
        objects.push(compressed_stream_obj(stream.as_bytes()));
    }
    assemble_pdf(&objects, 1)
}

/// Builds a 2-page nested scatter-plot PDF simulating `LaTeX` `\includegraphics` / Typst figures:
/// - Page 1: 5,000-point scatter plot inside 1 outer Form `XObject`.
/// - Page 2: 20,000-point scatter plot inside 2 outer Form `XObject`s (subfigure).
fn build_nested_plot_benchmark_pdf() -> Vec<u8> {
    let marker_ops = b"-1.5 -1.5 3 3 re f";
    let marker_compressed = encode_flate(marker_ops, 6);
    let mut marker_obj = format!(
        "<< /Type /XObject /Subtype /Form /BBox [-2 -2 2 2] /Resources << >> \
         /Filter /FlateDecode /Length {} >>\nstream\n",
        marker_compressed.len()
    )
    .into_bytes();
    marker_obj.extend_from_slice(&marker_compressed);
    marker_obj.extend_from_slice(b"\nendstream");

    let build_plot_form = |points: usize, marker_id: usize| -> Vec<u8> {
        let mut ops = String::with_capacity(points * 26);
        ops.push_str("0.1 0.4 0.8 rg\n");
        for i in 0..points {
            let x = 36.0 + ((i * 73) % 540) as f32;
            let y = 72.0 + ((i * 137) % 640) as f32;
            let _ = writeln!(ops, "q 1 0 0 1 {x:.0} {y:.0} cm /M Do Q");
        }
        let compressed = encode_flate(ops.as_bytes(), 6);
        let mut obj = format!(
            "<< /Type /XObject /Subtype /Form /BBox [0 0 612 792] \
             /Resources << /XObject << /M {marker_id} 0 R >> >> \
             /Filter /FlateDecode /Length {} >>\nstream\n",
            compressed.len()
        )
        .into_bytes();
        obj.extend_from_slice(&compressed);
        obj.extend_from_slice(b"\nendstream");
        obj
    };

    // Object layout:
    // 1: Catalog, 2: Pages [8 0 R, 10 0 R], 3: Font, 4: Marker leaf Form,
    // 5: 5k-point plot Form (depth 1),
    // 6: 20k-point plot inner Form, 7: Subfigure outer Form wrapping 6 (depth 2),
    // 8: Page 1, 9: Page 1 content, 10: Page 2, 11: Page 2 content.
    let subfig_ops = b"/Plot Do";
    let subfig_compressed = encode_flate(subfig_ops, 6);
    let mut subfig_obj = format!(
        "<< /Type /XObject /Subtype /Form /BBox [0 0 612 792] \
         /Resources << /XObject << /Plot 6 0 R >> >> \
         /Filter /FlateDecode /Length {} >>\nstream\n",
        subfig_compressed.len()
    )
    .into_bytes();
    subfig_obj.extend_from_slice(&subfig_compressed);
    subfig_obj.extend_from_slice(b"\nendstream");

    let objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [8 0 R 10 0 R] /Count 2 >>".to_vec(),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec(),
        marker_obj,
        build_plot_form(5_000, 4),
        build_plot_form(20_000, 4),
        subfig_obj,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
          /Resources << /Font << /F1 3 0 R >> /XObject << /Fig 5 0 R >> >> /Contents 9 0 R >>"
            .to_vec(),
        compressed_stream_obj(
            b"BT /F1 12 Tf 36 756 Td (Figure 1: 5,000-point LaTeX/Typst nested plot) Tj ET\n/Fig Do\n",
        ),
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] \
          /Resources << /Font << /F1 3 0 R >> /XObject << /SubFig 7 0 R >> >> /Contents 11 0 R >>"
            .to_vec(),
        compressed_stream_obj(
            b"BT /F1 12 Tf 36 756 Td (Figure 2: 20,000-point 2-level nested subfigure plot) Tj ET\n/SubFig Do\n",
        ),
    ];
    assemble_pdf(&objects, 1)
}

/// Builds a ~2 KB exponential Form `XObject` bomb (`4^10 > 1,000,000` expansions) to verify the
/// amplified nested-Form guard always aborts immediately.
fn build_exponential_form_bomb_pdf() -> Vec<u8> {
    let mut objects = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [14 0 R] /Count 1 >>".to_vec(),
        // Object 3: leaf Form
        b"<< /Type /XObject /Subtype /Form /BBox [0 0 10 10] /Length 12 >>\nstream\n0 0 1 1 re f\nendstream"
            .to_vec(),
    ];
    // Objects 4..=13: 10 nesting levels each invoking previous level 4 times (4^10 expansions).
    for level in 0..10_usize {
        let child_id = 3 + level;
        let body = b"/X Do /X Do /X Do /X Do";
        objects.push(
            format!(
                "<< /Type /XObject /Subtype /Form /BBox [0 0 100 100] \
                 /Resources << /XObject << /X {child_id} 0 R >> >> /Length {} >>\nstream\n",
                body.len()
            )
            .into_bytes()
            .into_iter()
            .chain(body.iter().copied())
            .chain(b"\nendstream".iter().copied())
            .collect(),
        );
    }
    // Object 14: Page, Object 15: Page content invoking object 13.
    objects.push(
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] \
          /Resources << /XObject << /X 13 0 R >> >> /Contents 15 0 R >>"
            .to_vec(),
    );
    objects.push(b"<< /Length 5 >>\nstream\n/X Do\nendstream".to_vec());
    assemble_pdf(&objects, 1)
}

/// Programmatic real-PDF regression guards executed during `ci-bench` (Audit Sec 8.2 #6 & 8.4 #2):
/// verifies that the packed 1-bit scan fast path actually runs on real PDFs, non-embedded Office
/// fonts resolve with zero OS font discovery, dense DB reports and 1-/2-level nested scatter plots
/// render cleanly, and 3 KB exponential nested Form bombs still abort immediately.
fn verify_real_pdf_fast_paths(fixtures: &[BenchFixture]) -> Result<(), String> {
    let find = |name: &str| -> Result<&Path, String> {
        fixtures
            .iter()
            .find(|f| f.name == name)
            .map(|f| f.path.as_path())
            .ok_or_else(|| format!("missing benchmark fixture '{name}'"))
    };
    let cancel = CancelToken::new();

    // (a) Real 1-bit CCITT scan PDF MUST take `PdfImage::decode_packed_1bit` fast path.
    let scan_bytes =
        fs::read(find("synth-scan-1bit-3p")?).map_err(|err| format!("read scan fixture: {err}"))?;
    let scan_doc =
        PdfDocument::from_bytes(&scan_bytes).map_err(|err| format!("open scan fixture: {err}"))?;
    let scan_list = scan_doc
        .display_list(0, &PageOptions::default())
        .map_err(|err| format!("scan display list: {err}"))?;
    let scan_img = scan_list
        .events()
        .find_map(|event| match event {
            Event::FillImage { image, .. } => Some(image.clone()),
            _ => None,
        })
        .ok_or_else(|| "synth-scan-1bit-3p page 0 emitted no FillImage event".to_owned())?;
    let packed = scan_img
        .decode_packed_1bit(16 << 20, &cancel)
        .map_err(|err| format!("decode_packed_1bit failed on real scan PDF: {err}"))?
        .ok_or_else(|| {
            "synth-scan-1bit-3p returned None from decode_packed_1bit (fast path disconnected!)"
                .to_owned()
        })?;
    if packed.width != 2000 || packed.height != 2600 {
        return Err(format!(
            "unexpected packed scan dimensions {}x{}",
            packed.width, packed.height
        ));
    }

    // (b) Real Office-font PDF (Arial/TimesNewRoman/CourierNew/Calibri) resolves with bundled-only
    //     FontLibrary (zero OS font scan).
    let office_bytes = fs::read(find("synth-office-fonts-4p")?)
        .map_err(|err| format!("read office fixture: {err}"))?;
    let office_doc = PdfDocument::from_bytes(&office_bytes)
        .map_err(|err| format!("open office fixture: {err}"))?;
    let office_list = office_doc
        .display_list(0, &PageOptions::default())
        .map_err(|err| format!("office display list: {err}"))?;
    if !office_list
        .events()
        .any(|event| matches!(event, Event::FillText { .. }))
    {
        return Err("synth-office-fonts-4p produced no text events".to_owned());
    }

    // (c) Dense 1,500-command database report PDF emits >= 1,500 drawing events.
    let db_bytes = fs::read(find("synth-db-report-3p")?)
        .map_err(|err| format!("read db-report fixture: {err}"))?;
    let db_doc = PdfDocument::from_bytes(&db_bytes)
        .map_err(|err| format!("open db-report fixture: {err}"))?;
    let db_list = db_doc
        .display_list(0, &PageOptions::default())
        .map_err(|err| format!("db-report display list: {err}"))?;
    if db_list.events().len() < 1_500 {
        return Err(format!(
            "synth-db-report-3p emitted only {} events (expected >= 1500)",
            db_list.events().len()
        ));
    }

    // (d) 5,000-point (depth 1) & 20,000-point (depth 2) nested LaTeX/Typst scatter plots succeed,
    //     while a 3 KB exponential Form bomb still aborts cleanly with LimitExceeded.
    let plot_bytes = fs::read(find("synth-nested-plot-2p")?)
        .map_err(|err| format!("read nested-plot fixture: {err}"))?;
    let plot_doc = PdfDocument::from_bytes(&plot_bytes)
        .map_err(|err| format!("open nested-plot fixture: {err}"))?;
    let plot_p0 = plot_doc
        .display_list(0, &PageOptions::default())
        .map_err(|err| format!("5k nested plot failed: {err}"))?;
    let plot_p1 = plot_doc
        .display_list(1, &PageOptions::default())
        .map_err(|err| format!("20k 2-level nested plot failed: {err}"))?;
    if plot_p0.events().len() < 5_000 || plot_p1.events().len() < 20_000 {
        return Err(format!(
            "nested scatter plot event counts too low: p0={}, p1={}",
            plot_p0.events().len(),
            plot_p1.events().len()
        ));
    }

    let bomb_bytes = build_exponential_form_bomb_pdf();
    let bomb_doc =
        PdfDocument::from_bytes(&bomb_bytes).map_err(|err| format!("open bomb PDF: {err}"))?;
    match bomb_doc.display_list(0, &PageOptions::default()) {
        Err(PageError::LimitExceeded(_)) => {}
        other => {
            return Err(format!(
                "3 KB exponential Form bomb must abort with LimitExceeded, got {other:?}"
            ));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_median_ms_correctly() {
        assert_eq!(median_ms(&mut [9.0, 2.0, 5.0]), 5.0);
        assert_eq!(median_ms(&mut [10.0, 2.0, 4.0, 8.0]), 6.0);
        assert_eq!(median_ms(&mut []), 0.0);
    }

    #[test]
    fn parses_ci_bench_flags() {
        let root = Path::new("/repo");
        let defaults = parse_args(root, &[]).expect("default ci-bench args");
        assert_eq!(defaults.out_dir, root.join("target/parity"));
        assert_eq!(defaults.runs, DEFAULT_RUNS);
        assert_eq!(defaults.max_median_ratio, None);

        let custom = parse_args(
            root,
            &[
                "--out-dir",
                "target/out",
                "--runs",
                "3",
                "--max-median-ratio",
                "2.0",
            ],
        )
        .expect("custom ci-bench args");
        assert_eq!(custom.out_dir, root.join("target/out"));
        assert_eq!(custom.runs, 3);
        assert_eq!(custom.max_median_ratio, Some(2.0));

        let eq_flag = parse_args(root, &["--max-median-ratio=1.75"]).expect("equals syntax");
        assert_eq!(eq_flag.max_median_ratio, Some(1.75));

        assert!(parse_args(root, &["--runs", "0"]).is_err());
        assert!(parse_args(root, &["--max-median-ratio", "0"]).is_err());
        assert!(parse_args(root, &["--max-median-ratio", "-1.5"]).is_err());
        assert!(parse_args(root, &["--max-median-ratio", "nan"]).is_err());
        assert!(parse_args(root, &["--max-median-ratio"]).is_err());
    }

    #[test]
    fn enforces_max_median_ratio_and_per_op_gates() {
        let report = Path::new("target/parity/ci-bench.tsv");
        let healthy = BenchSummary {
            overall_ratio: Some(1.85),
            per_op_ratios: vec![
                ("info", 1.2),
                ("clean", 1.7),
                ("text", 1.6),
                ("draw-150dpi", 3.5),
            ],
        };
        assert!(enforce_median_ratio(&healthy, &[], Some(2.0), report).is_ok());

        let at_limit = BenchSummary {
            overall_ratio: Some(2.0),
            per_op_ratios: vec![
                ("info", 1.5),
                ("clean", 2.0),
                ("text", 2.0),
                ("draw-150dpi", 4.5),
            ],
        };
        assert!(enforce_median_ratio(&at_limit, &[], Some(2.0), report).is_ok());

        // Missing mutool samples must fail whenever --max-median-ratio is enforced.
        let empty = BenchSummary {
            overall_ratio: None,
            per_op_ratios: Vec::new(),
        };
        assert!(enforce_median_ratio(&empty, &[], Some(2.0), report).is_err());
        assert!(enforce_median_ratio(&empty, &[], None, report).is_ok());

        // Any failed mutool comparison cell must fail when --max-median-ratio is enforced.
        let failures = vec!["synth-text-12p/draw-150dpi: exit 1".to_owned()];
        assert!(enforce_median_ratio(&healthy, &failures, Some(2.0), report).is_err());
        assert!(enforce_median_ratio(&healthy, &failures, None, report).is_ok());

        // Exceeding overall cap fails.
        let slow_overall = BenchSummary {
            overall_ratio: Some(2.01),
            per_op_ratios: healthy.per_op_ratios.clone(),
        };
        assert!(enforce_median_ratio(&slow_overall, &[], Some(2.0), report).is_err());
        assert!(enforce_median_ratio(&slow_overall, &[], None, report).is_ok());

        // Severe single-operation regression fails even if overall median passes.
        let slow_draw = BenchSummary {
            overall_ratio: Some(1.6),
            per_op_ratios: vec![
                ("info", 1.1),
                ("clean", 1.2),
                ("text", 1.3),
                ("draw-150dpi", 4.6),
            ],
        };
        assert!(enforce_median_ratio(&slow_draw, &[], Some(2.0), report).is_err());

        let slow_info = BenchSummary {
            overall_ratio: Some(1.4),
            per_op_ratios: vec![
                ("info", 1.55),
                ("clean", 1.1),
                ("text", 1.2),
                ("draw-150dpi", 2.0),
            ],
        };
        assert!(enforce_median_ratio(&slow_info, &[], Some(2.0), report).is_err());

        // Missing per-operation ratio fails when gate is enforced.
        let missing_op = BenchSummary {
            overall_ratio: Some(1.3),
            per_op_ratios: vec![("info", 1.1), ("clean", 1.2), ("text", 1.3)],
        };
        assert!(enforce_median_ratio(&missing_op, &[], Some(2.0), report).is_err());

        // Single-cell ratio cap (--max-single-ratio) catches outlier regressions.
        let rows = vec![
            BenchRow {
                fixture: "synth-text-12p".to_owned(),
                operation: "info",
                rupdf_mode: "cli",
                runs: 3,
                rupdf_median_ms: 10.0,
                mutool_median_ms: Some(8.0),
                pdfium_median_ms: None,
            },
            BenchRow {
                fixture: "synth-vector-8p".to_owned(),
                operation: "draw-150dpi",
                rupdf_mode: "cli",
                runs: 3,
                rupdf_median_ms: 35.0,
                mutool_median_ms: Some(10.0),
                pdfium_median_ms: None,
            },
        ];
        assert!(!exceeds_single_ratio(&rows[0], 3.0));
        assert!(exceeds_single_ratio(&rows[1], 3.0));
        assert!(enforce_single_ratio(&rows, &[], Some(4.0), report).is_ok());
        assert!(enforce_single_ratio(&rows, &[], Some(3.0), report).is_err());
        assert!(enforce_single_ratio(&rows, &[], None, report).is_ok());
        let parsed = parse_args(
            Path::new("."),
            &["--max-median-ratio", "1.15", "--max-single-ratio=2.5"],
        )
        .expect("parses single ratio");
        assert_eq!(parsed.max_median_ratio, Some(1.15));
        assert_eq!(parsed.max_single_ratio, Some(2.5));
    }

    #[test]
    fn ci_bench_runs_and_writes_tsv() {
        let unique = std::process::id();
        let temp_root = env::temp_dir().join(format!("rupdf-ci-bench-unit-{unique}"));
        let out_dir = temp_root.join("out");
        let _ = fs::remove_dir_all(&temp_root);
        fs::create_dir_all(&temp_root).expect("create temp root");

        let out_str = out_dir.to_string_lossy().into_owned();
        run(&temp_root, &["--out-dir", &out_str, "--runs", "1"])
            .expect("ci-bench should complete and write ci-bench.tsv");

        let tsv_content =
            fs::read_to_string(out_dir.join("ci-bench.tsv")).expect("ci-bench.tsv exists");
        let lines: Vec<&str> = tsv_content.lines().filter(|l| !l.is_empty()).collect();
        // 1 header + 7 synthetic fixtures * 4 operations = 29 lines
        assert_eq!(lines.len(), 29);
        assert_eq!(
            lines[0],
            "fixture\toperation\trupdf_mode\truns\trupdf_median_ms\tmutool_median_ms\tratio_rupdf_over_mutool\tpdfium_median_ms\tratio_rupdf_over_pdfium"
        );

        let _ = fs::remove_dir_all(&temp_root);
    }

    #[test]
    fn work_dir_guard_and_cell_cleanup_preserve_fixtures_and_clean_outputs() {
        let unique = std::process::id();
        let temp_root = env::temp_dir().join(format!("rupdf-ci-bench-cleanup-{unique}"));
        let _ = fs::remove_dir_all(&temp_root);
        fs::create_dir_all(&temp_root).expect("create temp root");

        let created_path = {
            let guard = WorkDirGuard::create(&temp_root).expect("create work dir");
            let dir = guard.path();
            assert!(dir.is_dir(), "work dir must exist");

            // Create an input fixture PDF alongside temporary draw/text/clean cell outputs.
            let fixture_pdf = dir.join("synth-demo.pdf");
            fs::write(&fixture_pdf, b"%PDF-1.7\n").expect("write fixture");
            fs::write(dir.join("rupdf-synth-demo-1.ppm"), b"P6").expect("write rupdf ppm");
            fs::write(dir.join("mutool-synth-demo-2.ppm"), b"P6").expect("write mutool ppm");
            let pdfium_dir = dir.join("pdfium-synth-demo");
            fs::create_dir_all(&pdfium_dir).expect("create pdfium dir");
            fs::write(pdfium_dir.join("page.0.ppm"), b"P6").expect("write pdfium ppm");
            fs::write(dir.join("rupdf-synth-demo.txt"), b"txt").expect("write rupdf txt");
            fs::write(dir.join("mutool-synth-demo.txt"), b"txt").expect("write mutool txt");
            fs::write(dir.join("pdfium-synth-demo.txt"), b"txt").expect("write pdfium txt");
            fs::write(dir.join("rupdf-synth-demo-clean.pdf"), b"pdf").expect("write clean pdf");
            fs::write(dir.join("mutool-synth-demo-clean.pdf"), b"pdf").expect("write mutool pdf");

            cleanup_cell_outputs(dir, "synth-demo", BenchOp::Draw150);
            assert!(!dir.join("rupdf-synth-demo-1.ppm").exists());
            assert!(!dir.join("mutool-synth-demo-2.ppm").exists());
            assert!(!pdfium_dir.exists());

            cleanup_cell_outputs(dir, "synth-demo", BenchOp::Text);
            assert!(!dir.join("rupdf-synth-demo.txt").exists());
            assert!(!dir.join("mutool-synth-demo.txt").exists());
            assert!(!dir.join("pdfium-synth-demo.txt").exists());

            cleanup_cell_outputs(dir, "synth-demo", BenchOp::Clean);
            assert!(!dir.join("rupdf-synth-demo-clean.pdf").exists());
            assert!(!dir.join("mutool-synth-demo-clean.pdf").exists());

            // Input fixture PDF must remain intact for subsequent operations and outlier retries.
            assert!(fixture_pdf.is_file());
            dir.to_path_buf()
        };

        assert!(
            !created_path.exists(),
            "WorkDirGuard::drop must remove {}",
            created_path.display()
        );
        assert_eq!(format_samples(&[17.5, 18.254]), "[17.50, 18.25]");
        let _ = fs::remove_dir_all(&temp_root);
    }
}
