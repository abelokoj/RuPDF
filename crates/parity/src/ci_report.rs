//! Live CI differential parity suite (`rupdf` vs `mutool` and optional `PDFium`) and independent
//! `qpdf --check` structural PDF validation (`rupdf-parity ci-report`).

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::cases::{self, ExternalCorpusEntry, FILES};
use crate::compare::{DEFAULT_COMPARE_DPI, RasterOptions, Rule, compare, compare_raster_with};
use crate::make;
use crate::plant;
use crate::pnm::{Image, Pages};
use crate::program::{self, Ending, Finished, Pdfium, Program, Qpdf, Tool};
use crate::run;
use crate::tsv;

/// Per-command timeout for `rupdf` in CI; exceeding this is a hard gate failure.
const OUR_LIMIT: Duration = Duration::from_secs(30);
/// Per-command timeout for reference tools (`mutool` and `qpdf`).
const REF_LIMIT: Duration = Duration::from_secs(60);
/// Minimum number of planted mutations `plant::self_test` must catch.
const EXPECTED_PLANTED: usize = 50;
/// Maximum number of leading pages rendered and extracted per multi-page document in CI.
const MAX_SAMPLED_PAGES: usize = 3;
/// Maximum character window used for bounded edit-distance similarity.
const MAX_EDIT_CHARS: usize = 4096;
/// Sample threshold below pure white (255) counted as visible ink on rendered Office pages.
const INK_THRESHOLD: u8 = 250;
/// Stratified sample of deterministic `damaged/*.pdf` indices (3 across each of the 6 damage modes).
const DAMAGED_SAMPLE: [usize; 18] = [
    0, 1, 2, 3, 4, 5, 60, 61, 62, 63, 64, 65, 120, 121, 122, 123, 124, 125,
];

/// CLI options for `rupdf-parity ci-report`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CiOptions {
    pub(crate) dpi: u32,
    pub(crate) out_dir: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum DocKind {
    ValidPdf,
    EncryptedPdf { password: String },
    WrongPasswordPdf { password: String },
    DamagedPdf,
    SharedFixed,
    SharedReflow,
    OfficeSuperset,
}

#[derive(Debug, Clone)]
struct DocTarget {
    id: String,
    rel_file: String,
    format: String,
    suite_note: String,
    kind: DocKind,
}

#[derive(Debug, Clone)]
struct ReportRow {
    case_id: String,
    format: String,
    mode: String,
    rupdf_status: String,
    mutool_status: String,
    psnr_db: String,
    text_match_pct: String,
    qpdf_status: String,
    duration_ms: u64,
    notes: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct PsnrStats {
    pub(crate) pages_compared: usize,
    pub(crate) total_pixels: u64,
    pub(crate) exact_pixels: u64,
    pub(crate) max_delta: u8,
    /// `None` denotes `inf` (zero mean-squared error across all pixels).
    pub(crate) psnr_db: Option<f64>,
}

impl PsnrStats {
    pub(crate) fn exact_pct(&self) -> f64 {
        if self.total_pixels == 0 {
            100.0
        } else {
            (self.exact_pixels as f64 / self.total_pixels as f64) * 100.0
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct RasterStats {
    pages_compared: usize,
    total_pixels: u64,
    exact_pixels: u64,
    max_delta: u8,
    /// `None` denotes `inf` (zero mean-squared error across all pixels).
    psnr_db: Option<f64>,
    tolerance_ok: bool,
    tolerance_note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct TextStats {
    pub(crate) exact_normalized: bool,
    pub(crate) char_similarity_pct: f64,
    pub(crate) word_similarity_pct: f64,
    pub(crate) rupdf_chars: usize,
    pub(crate) mutool_chars: usize,
}

#[derive(Debug, Clone)]
struct OfficeSupersetRow {
    rel_file: String,
    format: String,
    pages: usize,
    ink_coverage_pct: f64,
    extracted_chars: usize,
    extracted_words: usize,
    mutool_status: String,
    passed: bool,
}

struct TargetWork<'a> {
    target: &'a DocTarget,
    folder: &'a Path,
    work_rel: &'a str,
    password: Option<&'a str>,
}

#[derive(Debug, Clone)]
struct DivergenceRow {
    case_id: String,
    mode: String,
    metric: String,
    detail: String,
}

/// Regression ratchet floor loaded from `parity/baseline.tsv`.
#[derive(Debug, Clone, PartialEq)]
struct BaselineFloor {
    case_id: String,
    mode: String,
    min_psnr_db: Option<f64>,
    min_text_char_pct: Option<f64>,
    min_text_word_pct: Option<f64>,
}

/// Measured numeric result for a single `(case_id, mode)` comparison.
#[derive(Debug, Clone, Copy, PartialEq)]
enum MeasuredMetric {
    /// Raster PSNR in dB (`None` represents `inf`, i.e. bit-exact match).
    Raster(Option<f64>),
    /// Character and word similarity percentages (`0.0..=100.0`).
    Text { char_pct: f64, word_pct: f64 },
}

#[derive(Debug, Clone)]
struct PdfiumEvalRow {
    case_id: String,
    rupdf_pages: usize,
    mupdf_pages: usize,
    pdfium_pages: Option<usize>,
    pdfium_status: String,
    psnr_rupdf_vs_mupdf: Option<Option<f64>>,
    psnr_rupdf_vs_pdfium: Option<Option<f64>>,
    psnr_mupdf_vs_pdfium: Option<Option<f64>>,
    exact_rupdf_vs_pdfium_pct: Option<f64>,
    exact_mupdf_vs_pdfium_pct: Option<f64>,
    text_rupdf_vs_pdfium_char: Option<f64>,
    text_rupdf_vs_pdfium_word: Option<f64>,
    text_mupdf_vs_pdfium_char: Option<f64>,
    text_mupdf_vs_pdfium_word: Option<f64>,
    assessment: &'static str,
    duration_ms: u64,
}

#[derive(Debug, Clone, Copy)]
struct PdfiumAssessmentInput {
    rupdf_pages: usize,
    mupdf_pages: usize,
    pdfium_pages: Option<usize>,
    psnr_rupdf_vs_mupdf: Option<Option<f64>>,
    psnr_rupdf_vs_pdfium: Option<Option<f64>>,
    psnr_mupdf_vs_pdfium: Option<Option<f64>>,
    word_rupdf_vs_mupdf: Option<f64>,
    word_rupdf_vs_pdfium: Option<f64>,
    word_mupdf_vs_pdfium: Option<f64>,
}

#[derive(Debug, Default)]
struct DocEvaluation {
    rows: Vec<ReportRow>,
    hard_failures: Vec<String>,
    divergences: Vec<DivergenceRow>,
    measured: Vec<(String, String, MeasuredMetric)>,
    office_row: Option<OfficeSupersetRow>,
    pdfium_row: Option<PdfiumEvalRow>,
    valid_pdf_pages: Option<(String, usize)>,
    page_agreement: Option<bool>,
    raster_tolerance_ok: Option<bool>,
    raster_psnr: Option<Option<f64>>,
    text_similarity: Option<(bool, f64, f64)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QpdfCheckKind {
    Standard,
    Linearized,
}

#[derive(Debug, Clone)]
struct PdfTransformJob {
    id: String,
    mode: &'static str,
    arguments: Vec<String>,
    out_rel: String,
    input_had_qpdf_warnings: bool,
    input_opened_in_mutool: bool,
    check_kind: QpdfCheckKind,
}

#[derive(Debug)]
struct TransformEvaluation {
    row: ReportRow,
    passed_qpdf: bool,
    hard_failure: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum QpdfVerdict {
    Clean,
    WarnInherited,
    WarnNew,
    Error,
}

impl QpdfVerdict {
    fn label(self) -> &'static str {
        match self {
            Self::Clean => "clean",
            Self::WarnInherited => "warn-inherited",
            Self::WarnNew => "warn-new",
            Self::Error => "error",
        }
    }

    fn is_pass(self) -> bool {
        matches!(self, Self::Clean | Self::WarnInherited)
    }
}

struct EvalContext<'a> {
    root: &'a Path,
    ours: &'a Tool,
    mutool: &'a Tool,
    pdfium: Option<&'a Pdfium>,
    qpdf: &'a Qpdf,
    dpi: u32,
}

/// Runs the end-to-end CI parity and structural PDF validation suite.
pub(crate) fn run(root: &Path, words: &[&str]) -> Result<(), String> {
    let started = Instant::now();
    let options = parse_args(root, words)?;
    fs::create_dir_all(&options.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", options.out_dir.display()))?;

    // Step A -- Self-Test (50 planted mutations).
    let planted = plant::self_test()?;
    if planted < EXPECTED_PLANTED {
        return Err(format!(
            "plant::self_test caught only {planted}/{EXPECTED_PLANTED} mutations"
        ));
    }
    println!("[Step A] plant::self_test passed ({planted}/{EXPECTED_PLANTED} mutations caught)");

    // Step B -- Corpus Verification & Preparation.
    let external = verify_external_corpus(root)?;
    let local_docs = prepare_available_local_corpus(root)?;
    ensure_generated_corpus(root)?;
    let baseline_floors = read_baseline(root)?;
    println!(
        "[Step B] verified {} external corpus files, {} local fixtures, generated corpus samples, and {} baseline ratchet floors",
        external.len(),
        local_docs.len(),
        baseline_floors.len()
    );

    let ours = program::our_tool(root)?;
    let mutool = program::find_mutool(root)?;
    let pdfium = program::detect_pdfium(root);
    let qpdf = program::find_qpdf(root)?;
    let ctx = EvalContext {
        root,
        ours: &ours,
        mutool: &mutool,
        pdfium: pdfium.as_ref(),
        qpdf: &qpdf,
        dpi: options.dpi,
    };

    // Step C -- Live Differential Comparison across all formats.
    let targets = build_doc_targets(&external, &local_docs);
    println!(
        "[Step C] running differential parity across {} document targets at {} dpi",
        targets.len(),
        options.dpi
    );
    let doc_evals = run::in_parallel(&targets, |target| evaluate_doc_target(&ctx, target));

    let mut all_rows = Vec::new();
    let mut hard_failures = Vec::new();
    let mut divergences = Vec::new();
    let mut measured_metrics: BTreeMap<(String, String), MeasuredMetric> = BTreeMap::new();
    let mut office_rows = Vec::new();
    let mut pdfium_rows = Vec::new();
    let mut valid_pdf_page_counts = BTreeMap::new();

    let mut page_checks = 0_usize;
    let mut page_agreements = 0_usize;
    let mut raster_checks = 0_usize;
    let mut raster_tolerance_passes = 0_usize;
    let mut raster_exact_images = 0_usize;
    let mut finite_psnrs = Vec::new();
    let mut text_checks = 0_usize;
    let mut text_exact_matches = 0_usize;
    let mut char_sim_sum = 0.0_f64;
    let mut word_sim_sum = 0.0_f64;

    for eval in doc_evals {
        all_rows.extend(eval.rows);
        hard_failures.extend(eval.hard_failures);
        divergences.extend(eval.divergences);
        for (case_id, mode, metric) in eval.measured {
            measured_metrics.insert((case_id, mode), metric);
        }
        if let Some(office) = eval.office_row {
            office_rows.push(office);
        }
        if let Some(pdfium_row) = eval.pdfium_row {
            pdfium_rows.push(pdfium_row);
        }
        if let Some((rel, pages)) = eval.valid_pdf_pages {
            valid_pdf_page_counts.insert(rel, pages);
        }
        if let Some(agreed) = eval.page_agreement {
            page_checks += 1;
            if agreed {
                page_agreements += 1;
            }
        }
        if let Some(tol_ok) = eval.raster_tolerance_ok {
            raster_checks += 1;
            if tol_ok {
                raster_tolerance_passes += 1;
            }
        }
        if let Some(psnr_opt) = eval.raster_psnr {
            match psnr_opt {
                None => raster_exact_images += 1,
                Some(val) => finite_psnrs.push(val),
            }
        }
        if let Some((exact, char_sim, word_sim)) = eval.text_similarity {
            text_checks += 1;
            if exact {
                text_exact_matches += 1;
            }
            char_sim_sum += char_sim;
            word_sim_sum += word_sim;
        }
    }

    let (baseline_passed, baseline_failures) = check_baseline(&baseline_floors, &measured_metrics);
    hard_failures.extend(baseline_failures);

    // Step D -- Independent `qpdf --check` Validation on PDF-producing commands.
    let transform_jobs = build_pdf_transform_jobs(&ctx, &targets, &valid_pdf_page_counts);
    println!(
        "[Step D] validating {} PDF-producing rupdf transformations with qpdf --check",
        transform_jobs.len()
    );
    let transform_evals =
        run::in_parallel(&transform_jobs, |job| evaluate_pdf_transform(&ctx, job));

    let mut qpdf_total = 0_usize;
    let mut qpdf_passed = 0_usize;
    let mut qpdf_by_mode: BTreeMap<String, (usize, usize)> = BTreeMap::new();
    for item in transform_evals {
        qpdf_total += 1;
        let entry = qpdf_by_mode.entry(item.row.mode.clone()).or_insert((0, 0));
        entry.1 += 1;
        if item.passed_qpdf {
            qpdf_passed += 1;
            entry.0 += 1;
        }
        if let Some(failure) = item.hard_failure {
            hard_failures.push(failure);
        }
        all_rows.push(item.row);
    }

    // Step E -- Write `ci-report.tsv`, optional `pdfium-report.tsv`, and `ci-summary.md`
    // before checking hard failures.
    let tsv_path = options.out_dir.join("ci-report.tsv");
    let pdfium_tsv_path = options.out_dir.join("pdfium-report.tsv");
    let summary_path = options.out_dir.join("ci-summary.md");
    write_report_tsv(&tsv_path, &all_rows)?;
    if pdfium.is_some() && !pdfium_rows.is_empty() {
        write_pdfium_report_tsv(&pdfium_tsv_path, &pdfium_rows)?;
    }

    let summary_metrics = SummaryMetrics {
        elapsed: started.elapsed(),
        dpi: options.dpi,
        planted,
        external_count: external.len(),
        local_count: local_docs.len(),
        rupdf_version: ours.version().to_owned(),
        mutool_version: mutool.version().to_owned(),
        pdfium_version: pdfium.as_ref().map(|p| p.version().to_owned()),
        qpdf_version: qpdf.version().to_owned(),
        page_agreements,
        page_checks,
        raster_tolerance_passes,
        raster_checks,
        raster_exact_images,
        finite_psnrs,
        text_exact_matches,
        text_checks,
        char_sim_sum,
        word_sim_sum,
        qpdf_passed,
        qpdf_total,
        qpdf_by_mode,
        baseline_passed,
        baseline_total: baseline_floors.len(),
        office_rows,
        pdfium_rows,
        divergences,
        hard_failures: hard_failures.clone(),
    };
    write_summary_markdown(&summary_path, &summary_metrics)?;

    if pdfium.is_some() {
        println!(
            "[Step E] wrote {} ({} rows), {}, and {}",
            tsv_path.display(),
            all_rows.len(),
            pdfium_tsv_path.display(),
            summary_path.display()
        );
    } else {
        println!(
            "[Step E] wrote {} ({} rows) and {}",
            tsv_path.display(),
            all_rows.len(),
            summary_path.display()
        );
    }

    if hard_failures.is_empty() {
        println!(
            "CI differential parity gate PASSED in {:.2}s (pages {page_agreements}/{page_checks}, \
             baseline ratchet {baseline_passed}/{}, raster tolerance {raster_tolerance_passes}/{raster_checks}, qpdf {qpdf_passed}/{qpdf_total})",
            started.elapsed().as_secs_f64(),
            baseline_floors.len()
        );
        Ok(())
    } else {
        for failure in &hard_failures {
            eprintln!("HARD GATE FAILURE: {failure}");
        }
        Err(format!(
            "CI differential parity gate FAILED with {} hard failure(s); see {}",
            hard_failures.len(),
            summary_path.display()
        ))
    }
}

pub(crate) fn parse_args(root: &Path, words: &[&str]) -> Result<CiOptions, String> {
    let mut dpi = DEFAULT_COMPARE_DPI;
    let mut out_dir = root.join("target/parity");
    let mut idx = 0;
    while let Some(&word) = words.get(idx) {
        match word {
            "--dpi" => {
                let value = words
                    .get(idx + 1)
                    .ok_or_else(|| "expected a resolution after --dpi".to_owned())?;
                dpi = run::parse_dpi(value)?;
                idx += 2;
            }
            "--out-dir" => {
                let value = words
                    .get(idx + 1)
                    .ok_or_else(|| "expected a directory path after --out-dir".to_owned())?;
                let candidate = Path::new(value);
                out_dir = if candidate.is_absolute() {
                    candidate.to_path_buf()
                } else {
                    root.join(candidate)
                };
                idx += 2;
            }
            other => return Err(format!("unknown ci-report option '{other}'")),
        }
    }
    Ok(CiOptions { dpi, out_dir })
}

fn verify_external_corpus(root: &Path) -> Result<Vec<ExternalCorpusEntry>, String> {
    let entries = cases::read_external_corpus(root)?;
    if entries.len() < 40 {
        return Err(format!(
            "parity/external_corpus.tsv has {} entries; expected at least 40",
            entries.len()
        ));
    }
    let cache = root.join(FILES);
    for entry in &entries {
        if !entry.url.starts_with("https://") {
            return Err(format!("external entry {} has non-HTTPS URL", entry.id));
        }
        let path = cache.join(&entry.rel_path);
        if !path.is_file() {
            return Err(format!(
                "missing external corpus file {FILES}/{} for {} (run `cargo xtask fetch-corpus`)",
                entry.rel_path, entry.id
            ));
        }
        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let actual = cases::sha256(&bytes);
        if actual != entry.sha256 {
            return Err(format!(
                "SHA-256 mismatch for {} ({FILES}/{}): expected {}, got {actual}",
                entry.id, entry.rel_path, entry.sha256
            ));
        }
    }
    Ok(entries)
}

fn prepare_available_local_corpus(root: &Path) -> Result<Vec<String>, String> {
    let has_local_dir = root.join("tests/corpus").is_dir();
    let local_rows: Vec<_> = cases::read_corpus(root)?
        .into_iter()
        .filter(|row| row.url.starts_with("local:"))
        .filter(|row| has_local_dir || cases::is_corpus_row_available(root, row))
        .collect();
    if !local_rows.is_empty() {
        cases::prepare(root, local_rows.iter().map(|row| row.file.as_str()))?;
    }
    let mut names: BTreeSet<String> = local_rows.into_iter().map(|row| row.file).collect();
    if has_local_dir {
        for entry in fs::read_dir(root.join("tests/corpus"))
            .map_err(|err| format!("cannot read tests/corpus: {err}"))?
        {
            let entry = entry.map_err(|err| err.to_string())?;
            let path = entry.path();
            if path.is_file()
                && let Some(file_name) = path.file_name().and_then(|n| n.to_str())
            {
                let target = root.join(FILES).join(file_name);
                if !target.is_file() {
                    fs::create_dir_all(root.join(FILES)).map_err(|err| err.to_string())?;
                    fs::copy(&path, &target).map_err(|err| err.to_string())?;
                }
                names.insert(file_name.to_owned());
            }
        }
    }
    Ok(names.into_iter().collect())
}

fn ensure_generated_corpus(root: &Path) -> Result<(), String> {
    let files = root.join(FILES);
    let required = [
        "encrypted/rc4-40.pdf",
        "encrypted/rc4-128.pdf",
        "encrypted/aes-128.pdf",
        "encrypted/aes-256.pdf",
        "encrypted/aes-256-unicode.pdf",
        "made/annotations.pdf",
        "made/hundred.pdf",
        "made/thousand.pdf",
        "damaged/000.pdf",
        "damaged/199.pdf",
    ];
    if !required.iter().all(|rel| files.join(rel).is_file()) {
        make::make(root)?;
    }
    for rel in required {
        let path = files.join(rel);
        let len = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if len == 0 {
            return Err(format!(
                "generated corpus file {FILES}/{rel} is missing or empty"
            ));
        }
    }
    Ok(())
}

fn classify_extension(rel_file: &str) -> (&'static str, DocKind) {
    let ext = rel_file
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "pdf" => ("pdf", DocKind::ValidPdf),
        "docx" => ("docx", DocKind::OfficeSuperset),
        "xlsx" => ("xlsx", DocKind::OfficeSuperset),
        "pptx" => ("pptx", DocKind::OfficeSuperset),
        "odt" => ("odt", DocKind::OfficeSuperset),
        "ods" => ("ods", DocKind::OfficeSuperset),
        "odp" => ("odp", DocKind::OfficeSuperset),
        "epub" => ("epub", DocKind::SharedReflow),
        "html" | "htm" | "xhtml" => ("html", DocKind::SharedReflow),
        "fb2" => ("fb2", DocKind::SharedReflow),
        "mobi" => ("mobi", DocKind::SharedReflow),
        "md" => ("md", DocKind::SharedReflow),
        "svg" => ("svg", DocKind::SharedFixed),
        "xps" => ("xps", DocKind::SharedFixed),
        "cbz" => ("cbz", DocKind::SharedFixed),
        "png" => ("png", DocKind::SharedFixed),
        "jp2" => ("jp2", DocKind::SharedFixed),
        "j2k" => ("j2k", DocKind::SharedFixed),
        _ => ("other", DocKind::SharedFixed),
    }
}

fn build_doc_targets(external: &[ExternalCorpusEntry], local_docs: &[String]) -> Vec<DocTarget> {
    let mut targets = Vec::new();
    let mut seen_rel = BTreeSet::new();

    for entry in external {
        let (fmt, kind) = classify_extension(&entry.rel_path);
        seen_rel.insert(entry.rel_path.clone());
        targets.push(DocTarget {
            id: entry.id.clone(),
            rel_file: entry.rel_path.clone(),
            format: fmt.to_owned(),
            suite_note: format!("{} ({})", entry.suite, entry.license),
            kind,
        });
    }

    for rel in local_docs {
        if !seen_rel.insert(rel.clone()) {
            continue;
        }
        let (fmt, kind) = classify_extension(rel);
        let clean_id = sanitize_id(&format!("local-{}", rel.replace('.', "-")));
        targets.push(DocTarget {
            id: clean_id,
            rel_file: rel.clone(),
            format: fmt.to_owned(),
            suite_note: "local-corpus".to_owned(),
            kind,
        });
    }

    for (id, rel) in [
        ("made-annotations", "made/annotations.pdf"),
        ("made-hundred", "made/hundred.pdf"),
        (
            "made-unicode-filename",
            "\u{442}\u{435}\u{441}\u{442}_\u{444}\u{430}\u{439}\u{43b}.pdf",
        ),
    ] {
        targets.push(DocTarget {
            id: id.to_owned(),
            rel_file: rel.to_owned(),
            format: "pdf".to_owned(),
            suite_note: "generated".to_owned(),
            kind: DocKind::ValidPdf,
        });
    }

    for (id, rel, pw) in [
        ("enc-rc4-40", "encrypted/rc4-40.pdf", "user"),
        ("enc-rc4-128", "encrypted/rc4-128.pdf", "user"),
        ("enc-aes-128", "encrypted/aes-128.pdf", "user"),
        ("enc-aes-256", "encrypted/aes-256.pdf", "user"),
        (
            "enc-aes-256-unicode",
            "encrypted/aes-256-unicode.pdf",
            "\u{43f}\u{430}\u{440}\u{43e}\u{43b}\u{44c}",
        ),
    ] {
        targets.push(DocTarget {
            id: id.to_owned(),
            rel_file: rel.to_owned(),
            format: "pdf".to_owned(),
            suite_note: "encrypted-valid-pw".to_owned(),
            kind: DocKind::EncryptedPdf {
                password: pw.to_owned(),
            },
        });
        targets.push(DocTarget {
            id: format!("{id}-wrong-pw"),
            rel_file: rel.to_owned(),
            format: "pdf".to_owned(),
            suite_note: "encrypted-wrong-pw".to_owned(),
            kind: DocKind::WrongPasswordPdf {
                password: "wrong".to_owned(),
            },
        });
    }

    for idx in DAMAGED_SAMPLE {
        targets.push(DocTarget {
            id: format!("damaged-{idx:03}"),
            rel_file: format!("damaged/{idx:03}.pdf"),
            format: "pdf".to_owned(),
            suite_note: format!("damaged-mode-{}", idx % 6),
            kind: DocKind::DamagedPdf,
        });
    }

    targets
}

fn evaluate_doc_target(ctx: &EvalContext<'_>, target: &DocTarget) -> DocEvaluation {
    match &target.kind {
        DocKind::OfficeSuperset => evaluate_office_target(ctx, target),
        DocKind::WrongPasswordPdf { password } => {
            evaluate_wrong_password_pdf(ctx, target, password)
        }
        DocKind::DamagedPdf => evaluate_damaged_pdf(ctx, target),
        DocKind::ValidPdf => evaluate_pdf_target(ctx, target, None),
        DocKind::EncryptedPdf { password } => evaluate_pdf_target(ctx, target, Some(password)),
        DocKind::SharedFixed => evaluate_shared_non_pdf(ctx, target, false),
        DocKind::SharedReflow => evaluate_shared_non_pdf(ctx, target, true),
    }
}

fn evaluate_office_target(ctx: &EvalContext<'_>, target: &DocTarget) -> DocEvaluation {
    let mut eval = DocEvaluation::default();
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let work_name = format!("ci-{}", target.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        eval.hard_failures
            .push(format!("{}: cannot create work directory", target.id));
        return eval;
    };
    let work_rel = program::work_path(&work_name);

    // 1. Check mutool outcome (expected to fail on Office formats).
    let ref_txt_rel = format!("{work_rel}/mutool.txt");
    let ref_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-F".to_owned(),
        "txt".to_owned(),
        "-o".to_owned(),
        ref_txt_rel,
        input_arg.clone(),
    ];
    let mutool_status =
        match ctx
            .mutool
            .launcher()
            .run(ctx.root, &ref_args, &folder.join("mutool"), REF_LIMIT)
        {
            Ok(done) if done.ending == Ending::Succeeded => "ok".to_owned(),
            Ok(_) => "unsupported".to_owned(),
            Err(_) => "unavailable".to_owned(),
        };

    // 2. Query page count via `rupdf info --json`.
    let info_args = vec!["info".to_owned(), "--json".to_owned(), input_arg.clone()];
    let info_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &info_args, &folder.join("info"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: failed to spawn rupdf info: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "info", &info_done) {
        eval.hard_failures.push(crash);
        return eval;
    }
    let pages = parse_json_pages(&info_done.stdout).unwrap_or(0);
    if info_done.ending != Ending::Succeeded || pages == 0 {
        let msg = format!(
            "{}: rupdf info failed on Office fixture ({}): {}",
            target.id,
            target.rel_file,
            first_line(&info_done.stderr)
        );
        eval.hard_failures.push(msg.clone());
        eval.rows.push(ReportRow {
            case_id: target.id.clone(),
            format: target.format.clone(),
            mode: "superset".to_owned(),
            rupdf_status: ending_label(info_done.ending).to_owned(),
            mutool_status,
            psnr_db: "-".to_owned(),
            text_match_pct: "-".to_owned(),
            qpdf_status: "-".to_owned(),
            duration_ms: millis(t0.elapsed()),
            notes: sanitize_tsv(&msg),
        });
        return eval;
    }

    // 3. Render first 1..=min(3, pages) to PPM and check non-blank ink coverage.
    let sampled = pages.min(MAX_SAMPLED_PAGES);
    let range = page_range_arg(sampled);
    let ppm_pattern = format!("{work_rel}/ours-%d.ppm");
    remove_numbered_files(&folder, "ours-", ".ppm", sampled);
    let draw_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-r".to_owned(),
        ctx.dpi.to_string(),
        "-F".to_owned(),
        "ppm".to_owned(),
        "-o".to_owned(),
        ppm_pattern,
        "-T".to_owned(),
        "1".to_owned(),
        input_arg.clone(),
        range.clone(),
    ];
    let draw_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &draw_args, &folder.join("draw"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: failed to spawn rupdf draw: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "draw", &draw_done) {
        eval.hard_failures.push(crash);
        return eval;
    }

    let images = load_numbered_ppms(&folder, "ours-", sampled);
    let ink_pct = images
        .as_ref()
        .map(|imgs| max_ink_coverage_pct(imgs))
        .unwrap_or(0.0);

    // 4. Extract plain text via `rupdf draw -q -F txt`.
    let txt_rel = format!("{work_rel}/ours.txt");
    let txt_path = folder.join("ours.txt");
    let _ = fs::remove_file(&txt_path);
    let txt_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-F".to_owned(),
        "txt".to_owned(),
        "-o".to_owned(),
        txt_rel,
        input_arg,
    ];
    let txt_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &txt_args, &folder.join("txt"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: failed to spawn rupdf txt: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "txt", &txt_done) {
        eval.hard_failures.push(crash);
        return eval;
    }
    let extracted = fs::read(&txt_path).unwrap_or_default();
    let extracted_str = String::from_utf8_lossy(&extracted);
    let trimmed = extracted_str.trim();
    let extracted_chars = trimmed.chars().count();
    let extracted_words = trimmed.split_whitespace().count();

    let draw_ok = draw_done.ending == Ending::Succeeded && images.is_ok() && ink_pct > 0.0;
    let txt_ok = txt_done.ending == Ending::Succeeded && extracted_chars > 0;
    let passed = draw_ok && txt_ok;

    if !passed {
        eval.hard_failures.push(format!(
            "{}: Office superset check failed (draw_ok={draw_ok}, ink={ink_pct:.2}%, txt_ok={txt_ok}, chars={extracted_chars})",
            target.id
        ));
    }

    eval.office_row = Some(OfficeSupersetRow {
        rel_file: target.rel_file.clone(),
        format: target.format.clone(),
        pages,
        ink_coverage_pct: ink_pct,
        extracted_chars,
        extracted_words,
        mutool_status: mutool_status.clone(),
        passed,
    });

    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: target.format.clone(),
        mode: "superset".to_owned(),
        rupdf_status: if passed {
            "ok-superset".to_owned()
        } else {
            "failed".to_owned()
        },
        mutool_status,
        psnr_db: "-".to_owned(),
        text_match_pct: "-".to_owned(),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t0.elapsed()),
        notes: sanitize_tsv(&format!(
            "pages={pages}, ink={ink_pct:.2}%, chars={extracted_chars}, words={extracted_words}, {}",
            target.suite_note
        )),
    });
    eval
}

fn evaluate_wrong_password_pdf(
    ctx: &EvalContext<'_>,
    target: &DocTarget,
    password: &str,
) -> DocEvaluation {
    let mut eval = DocEvaluation::default();
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let work_name = format!("ci-{}", target.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        eval.hard_failures
            .push(format!("{}: cannot create work folder", target.id));
        return eval;
    };
    let args = vec![
        "pages".to_owned(),
        "-p".to_owned(),
        password.to_owned(),
        input_arg,
    ];
    let our_done = match ctx
        .ours
        .launcher()
        .run(ctx.root, &args, &folder.join("ours"), OUR_LIMIT)
    {
        Ok(done) => done,
        Err(err) => {
            eval.hard_failures
                .push(format!("{}: cannot run rupdf: {err}", target.id));
            return eval;
        }
    };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "pages-wrong-pw", &our_done) {
        eval.hard_failures.push(crash);
    }
    if our_done.ending == Ending::Succeeded {
        eval.hard_failures.push(format!(
            "{}: rupdf unexpectedly succeeded with wrong password",
            target.id
        ));
    }
    let ref_done = ctx
        .mutool
        .launcher()
        .run(ctx.root, &args, &folder.join("mutool"), REF_LIMIT)
        .ok();
    let mutool_status = ref_done
        .as_ref()
        .map_or("unavailable", |d| ending_label(d.ending))
        .to_owned();

    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: target.format.clone(),
        mode: "wrong-password".to_owned(),
        rupdf_status: ending_label(our_done.ending).to_owned(),
        mutool_status,
        psnr_db: "-".to_owned(),
        text_match_pct: "-".to_owned(),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t0.elapsed()),
        notes: "expected rejection on wrong password".to_owned(),
    });
    eval
}

fn evaluate_damaged_pdf(ctx: &EvalContext<'_>, target: &DocTarget) -> DocEvaluation {
    let mut eval = DocEvaluation::default();
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let work_name = format!("ci-{}", target.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        eval.hard_failures
            .push(format!("{}: cannot create work folder", target.id));
        return eval;
    };
    let work_rel = program::work_path(&work_name);

    // 1. `pages` resilience check (must never panic, crash, or time out).
    let pages_args = vec!["pages".to_owned(), input_arg.clone()];
    let our_pages =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &pages_args, &folder.join("ours-pages"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run rupdf pages: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "damaged-pages", &our_pages) {
        eval.hard_failures.push(crash);
    }
    let ref_pages = ctx
        .mutool
        .launcher()
        .run(ctx.root, &pages_args, &folder.join("ref-pages"), REF_LIMIT)
        .ok();

    // 2. `draw` resilience check at 72 DPI.
    let draw_args = vec![
        "draw".to_owned(),
        "-q".to_owned(),
        "-r".to_owned(),
        "72".to_owned(),
        "-F".to_owned(),
        "ppm".to_owned(),
        "-o".to_owned(),
        format!("{work_rel}/damaged-%d.ppm"),
        "-T".to_owned(),
        "1".to_owned(),
        input_arg,
    ];
    let our_draw =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &draw_args, &folder.join("ours-draw"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run rupdf draw: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "damaged-draw", &our_draw) {
        eval.hard_failures.push(crash);
    }

    let our_count = parse_xml_page_count(&our_pages.stdout);
    let ref_count = ref_pages
        .as_ref()
        .map_or(0, |done| parse_xml_page_count(&done.stdout));
    let ref_status = ref_pages
        .as_ref()
        .map_or("unavailable", |d| ending_label(d.ending))
        .to_owned();

    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: "pdf".to_owned(),
        mode: "damaged".to_owned(),
        rupdf_status: format!(
            "pages:{}/draw:{}",
            ending_label(our_pages.ending),
            ending_label(our_draw.ending)
        ),
        mutool_status: ref_status,
        psnr_db: "-".to_owned(),
        text_match_pct: "-".to_owned(),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t0.elapsed()),
        notes: sanitize_tsv(&format!(
            "{}, rupdf_pages={our_count}, mutool_pages={ref_count}",
            target.suite_note
        )),
    });
    eval
}

fn evaluate_pdf_target(
    ctx: &EvalContext<'_>,
    target: &DocTarget,
    password: Option<&str>,
) -> DocEvaluation {
    let mut eval = DocEvaluation::default();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let work_name = format!("ci-{}", target.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        eval.hard_failures
            .push(format!("{}: cannot create work folder", target.id));
        return eval;
    };
    let work_rel = program::work_path(&work_name);

    // 1. Page count & open parity (`pages` + `info` fallback).
    let t_pages = Instant::now();
    let mut pages_args = vec!["pages".to_owned()];
    if let Some(pw) = password {
        pages_args.push("-p".to_owned());
        pages_args.push(pw.to_owned());
    }
    pages_args.push(input_arg.clone());

    let our_pages_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &pages_args, &folder.join("ours-pages"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run rupdf pages: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "pages", &our_pages_done) {
        eval.hard_failures.push(crash);
        return eval;
    }

    let ref_pages_done =
        match ctx
            .mutool
            .launcher()
            .run(ctx.root, &pages_args, &folder.join("ref-pages"), REF_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run mutool pages: {err}", target.id));
                return eval;
            }
        };

    let our_count = parse_xml_page_count(&our_pages_done.stdout);
    let ref_count = parse_xml_page_count(&ref_pages_done.stdout);

    if ref_pages_done.ending == Ending::Succeeded && our_pages_done.ending != Ending::Succeeded {
        eval.hard_failures.push(format!(
            "{}: rupdf pages failed where mutool succeeded: {}",
            target.id,
            first_line(&our_pages_done.stderr)
        ));
    }
    let counts_agree = if ref_pages_done.ending == Ending::Succeeded
        && our_pages_done.ending == Ending::Succeeded
    {
        if our_count != ref_count {
            eval.hard_failures.push(format!(
                "{}: PDF page count mismatch (rupdf={our_count}, mutool={ref_count})",
                target.id
            ));
            false
        } else {
            true
        }
    } else {
        our_pages_done.ending == ref_pages_done.ending
    };
    eval.page_agreement = Some(counts_agree);
    if our_pages_done.ending == Ending::Succeeded && password.is_none() {
        eval.valid_pdf_pages = Some((target.rel_file.clone(), our_count));
    }

    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: "pdf".to_owned(),
        mode: "pages".to_owned(),
        rupdf_status: format!("{}({our_count})", ending_label(our_pages_done.ending)),
        mutool_status: format!("{}({ref_count})", ending_label(ref_pages_done.ending)),
        psnr_db: "-".to_owned(),
        text_match_pct: "-".to_owned(),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t_pages.elapsed()),
        notes: sanitize_tsv(&target.suite_note),
    });

    if our_pages_done.ending != Ending::Succeeded || our_count == 0 {
        if ref_pages_done.ending != Ending::Succeeded {
            eval.hard_failures.push(format!(
                "{}: rupdf failed to open valid PDF ({}): {}",
                target.id,
                target.rel_file,
                first_line(&our_pages_done.stderr)
            ));
        }
        return eval;
    }

    let common_pages = if ref_pages_done.ending == Ending::Succeeded && ref_count > 0 {
        our_count.min(ref_count).min(MAX_SAMPLED_PAGES)
    } else {
        our_count.min(MAX_SAMPLED_PAGES)
    };
    let range = page_range_arg(common_pages);

    let work = TargetWork {
        target,
        folder: &folder,
        work_rel: &work_rel,
        password,
    };

    // 2. Raster comparison at `ctx.dpi` (150 DPI default).
    run_raster_comparison(ctx, &work, &[], Some((&range, common_pages)), &mut eval);

    // 3. Extracted text comparison across pages `1..=common_pages`.
    run_text_comparison(ctx, &work, Some(&range), &mut eval);

    // 4. Optional `PDFium` cross-oracle and inter-oracle (`MuPDF` vs `PDFium`) comparison.
    if let Some(pdfium) = ctx.pdfium {
        run_pdfium_comparison(
            ctx,
            pdfium,
            &work,
            (our_count, ref_count, common_pages),
            &mut eval,
        );
    }

    eval
}

fn run_pdfium_comparison(
    ctx: &EvalContext<'_>,
    pdfium: &Pdfium,
    work: &TargetWork<'_>,
    page_counts: (usize, usize, usize),
    eval: &mut DocEvaluation,
) {
    let TargetWork {
        target,
        folder,
        work_rel,
        password,
    } = *work;
    let (rupdf_pages, mupdf_pages, common_pages) = page_counts;
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);

    let pdfium_dir = folder.join("pdfium");
    if fs::create_dir_all(&pdfium_dir).is_err() {
        return;
    }
    remove_numbered_files(&pdfium_dir, "page-", ".ppm", common_pages + 2);
    let pdfium_txt_path = folder.join("pdfium.txt");
    let _ = fs::remove_file(&pdfium_txt_path);

    let pages_args = Pdfium::pages_args(&input_arg, password);
    let pages_done = pdfium
        .launcher()
        .run(
            ctx.root,
            &pages_args,
            &folder.join("pdfium-pages"),
            REF_LIMIT,
        )
        .ok();
    let pdfium_pages = pages_done
        .as_ref()
        .filter(|done| done.ending == Ending::Succeeded)
        .and_then(|done| {
            String::from_utf8_lossy(&done.stdout)
                .trim()
                .parse::<usize>()
                .ok()
        });
    let pdfium_status = match (&pages_done, pdfium_pages) {
        (Some(done), Some(count)) if done.ending == Ending::Succeeded => format!("ok({count})"),
        (Some(done), _) => ending_label(done.ending).to_owned(),
        (None, _) => "spawn-err".to_owned(),
    };

    let mut psnr_rupdf_vs_pdfium = None;
    let mut psnr_mupdf_vs_pdfium = None;
    let mut exact_rupdf_vs_pdfium_pct = None;
    let mut exact_mupdf_vs_pdfium_pct = None;
    let mut text_rupdf_vs_pdfium_char = None;
    let mut text_rupdf_vs_pdfium_word = None;
    let mut text_mupdf_vs_pdfium_char = None;
    let mut text_mupdf_vs_pdfium_word = None;

    if pdfium_pages.is_some_and(|n| n > 0) && common_pages > 0 {
        let pdfium_dir_rel = format!("{work_rel}/pdfium");
        let draw_args =
            Pdfium::draw_args(&input_arg, ctx.dpi, common_pages, &pdfium_dir_rel, password);
        let draw_ok = pdfium
            .launcher()
            .run(ctx.root, &draw_args, &folder.join("pdfium-draw"), REF_LIMIT)
            .is_ok_and(|done| done.ending == Ending::Succeeded);
        if draw_ok {
            let pdfium_raw = collect_numbered_raw_bytes(&pdfium_dir, "page-", common_pages);
            let our_raw = collect_numbered_raw_bytes(folder, "ours-page-", common_pages);
            let ref_raw = collect_numbered_raw_bytes(folder, "ref-page-", common_pages);
            if !pdfium_raw.is_empty()
                && !our_raw.is_empty()
                && let Ok(stats) = compute_psnr_stats(&our_raw, &pdfium_raw)
            {
                psnr_rupdf_vs_pdfium = Some(stats.psnr_db);
                exact_rupdf_vs_pdfium_pct = Some(stats.exact_pct());
            }
            if !pdfium_raw.is_empty()
                && !ref_raw.is_empty()
                && let Ok(stats) = compute_psnr_stats(&ref_raw, &pdfium_raw)
            {
                psnr_mupdf_vs_pdfium = Some(stats.psnr_db);
                exact_mupdf_vs_pdfium_pct = Some(stats.exact_pct());
            }
        }

        let pdfium_txt_rel = format!("{work_rel}/pdfium.txt");
        let text_args = Pdfium::text_args(&input_arg, common_pages, &pdfium_txt_rel, password);
        let text_ok = pdfium
            .launcher()
            .run(ctx.root, &text_args, &folder.join("pdfium-txt"), REF_LIMIT)
            .is_ok_and(|done| done.ending == Ending::Succeeded);
        if text_ok && let Ok(pdfium_bytes) = fs::read(&pdfium_txt_path) {
            if let Ok(our_bytes) = fs::read(folder.join("ours.txt")) {
                let stats = compute_text_stats(&our_bytes, &pdfium_bytes);
                text_rupdf_vs_pdfium_char = Some(stats.char_similarity_pct);
                text_rupdf_vs_pdfium_word = Some(stats.word_similarity_pct);
            }
            if let Ok(ref_bytes) = fs::read(folder.join("ref.txt")) {
                let stats = compute_text_stats(&ref_bytes, &pdfium_bytes);
                text_mupdf_vs_pdfium_char = Some(stats.char_similarity_pct);
                text_mupdf_vs_pdfium_word = Some(stats.word_similarity_pct);
            }
        }
    }

    let word_rupdf_vs_mupdf = eval.text_similarity.map(|(_, _, word)| word);
    let assessment = classify_pdfium_assessment(PdfiumAssessmentInput {
        rupdf_pages,
        mupdf_pages,
        pdfium_pages,
        psnr_rupdf_vs_mupdf: eval.raster_psnr,
        psnr_rupdf_vs_pdfium,
        psnr_mupdf_vs_pdfium,
        word_rupdf_vs_mupdf,
        word_rupdf_vs_pdfium: text_rupdf_vs_pdfium_word,
        word_mupdf_vs_pdfium: text_mupdf_vs_pdfium_word,
    });

    eval.pdfium_row = Some(PdfiumEvalRow {
        case_id: target.id.clone(),
        rupdf_pages,
        mupdf_pages,
        pdfium_pages,
        pdfium_status,
        psnr_rupdf_vs_mupdf: eval.raster_psnr,
        psnr_rupdf_vs_pdfium,
        psnr_mupdf_vs_pdfium,
        exact_rupdf_vs_pdfium_pct,
        exact_mupdf_vs_pdfium_pct,
        text_rupdf_vs_pdfium_char,
        text_rupdf_vs_pdfium_word,
        text_mupdf_vs_pdfium_char,
        text_mupdf_vs_pdfium_word,
        assessment,
        duration_ms: millis(t0.elapsed()),
    });
}

fn classify_pdfium_assessment(input: PdfiumAssessmentInput) -> &'static str {
    let Some(pdfium_pages) = input.pdfium_pages else {
        return "pdfium-failed";
    };
    if input.rupdf_pages != pdfium_pages && input.mupdf_pages == pdfium_pages {
        return "page-count-diff";
    }
    let psnr_ge = |p: Option<Option<f64>>, t: f64| {
        matches!(p, Some(None)) || matches!(p, Some(Some(v)) if v >= t)
    };
    let psnr_lt = |p: Option<Option<f64>>, t: f64| matches!(p, Some(Some(v)) if v < t);

    if psnr_ge(input.psnr_mupdf_vs_pdfium, 28.0)
        && psnr_lt(input.psnr_rupdf_vs_mupdf, 22.0)
        && psnr_lt(input.psnr_rupdf_vs_pdfium, 22.0)
    {
        return "visual-gap";
    }
    if input.word_mupdf_vs_pdfium.is_some_and(|w| w >= 85.0)
        && input.word_rupdf_vs_mupdf.is_some_and(|w| w < 65.0)
        && input.word_rupdf_vs_pdfium.is_some_and(|w| w < 65.0)
    {
        return "text-gap";
    }
    if psnr_lt(input.psnr_mupdf_vs_pdfium, 28.0)
        && (psnr_lt(input.psnr_rupdf_vs_mupdf, 28.0) || psnr_lt(input.psnr_rupdf_vs_pdfium, 28.0))
    {
        return "oracle-variance";
    }
    if input.word_mupdf_vs_pdfium.is_some_and(|w| w < 85.0)
        && (input.word_rupdf_vs_mupdf.is_some_and(|w| w < 85.0)
            || input.word_rupdf_vs_pdfium.is_some_and(|w| w < 85.0))
    {
        return "oracle-variance";
    }
    if input.rupdf_pages != pdfium_pages {
        return "oracle-variance";
    }
    "aligned"
}

fn evaluate_shared_non_pdf(
    ctx: &EvalContext<'_>,
    target: &DocTarget,
    reflowable: bool,
) -> DocEvaluation {
    let mut eval = DocEvaluation::default();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let work_name = format!("ci-{}", target.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        eval.hard_failures
            .push(format!("{}: cannot create work folder", target.id));
        return eval;
    };
    let work_rel = program::work_path(&work_name);

    // 1. Check `rupdf info --json` for page count & open health.
    let t_info = Instant::now();
    let info_args = vec!["info".to_owned(), "--json".to_owned(), input_arg];
    let info_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &info_args, &folder.join("ours-info"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run rupdf info: {err}", target.id));
                return eval;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "info", &info_done) {
        eval.hard_failures.push(crash);
        return eval;
    }
    let our_pages = parse_json_pages(&info_done.stdout).unwrap_or(0);
    if info_done.ending != Ending::Succeeded || our_pages == 0 {
        eval.hard_failures.push(format!(
            "{}: rupdf info failed to open shared document ({}): {}",
            target.id,
            target.rel_file,
            first_line(&info_done.stderr)
        ));
    }
    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: target.format.clone(),
        mode: "info".to_owned(),
        rupdf_status: format!("{}({our_pages})", ending_label(info_done.ending)),
        mutool_status: "n/a".to_owned(),
        psnr_db: "-".to_owned(),
        text_match_pct: "-".to_owned(),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t_info.elapsed()),
        notes: sanitize_tsv(&target.suite_note),
    });

    // 2. Raster comparison (`1` for reflowable with explicit viewport; `1..=min(3, pages)` for fixed).
    let layout_flags: &[&str] = if reflowable {
        &["-W", "450", "-H", "600", "-S", "12"]
    } else {
        &[]
    };
    let sampled = if reflowable {
        1
    } else {
        our_pages.clamp(1, MAX_SAMPLED_PAGES)
    };
    let range = page_range_arg(sampled);
    let work = TargetWork {
        target,
        folder: &folder,
        work_rel: &work_rel,
        password: None,
    };
    run_raster_comparison(ctx, &work, layout_flags, Some((&range, sampled)), &mut eval);

    // 3. Text extraction comparison (skip pure raster image containers with no text layer).
    let has_text_layer = !matches!(
        target.format.as_str(),
        "png" | "jpg" | "jpeg" | "jp2" | "j2k" | "cbz"
    );
    if has_text_layer {
        let text_range = if reflowable {
            None
        } else {
            Some(range.as_str())
        };
        run_text_comparison(ctx, &work, text_range, &mut eval);
    }

    eval
}

fn run_raster_comparison(
    ctx: &EvalContext<'_>,
    work: &TargetWork<'_>,
    extra_flags: &[&str],
    page_spec: Option<(&str, usize)>,
    eval: &mut DocEvaluation,
) {
    let TargetWork {
        target,
        folder,
        work_rel,
        password,
    } = *work;
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let expected_pages = page_spec.map_or(1, |(_, count)| count);
    remove_numbered_files(folder, "ours-page-", ".ppm", expected_pages + 2);
    remove_numbered_files(folder, "ref-page-", ".ppm", expected_pages + 2);

    let build_args = |pattern: String, single_thread: bool| {
        let mut args = vec![
            "draw".to_owned(),
            "-q".to_owned(),
            "-r".to_owned(),
            ctx.dpi.to_string(),
            "-F".to_owned(),
            "ppm".to_owned(),
            "-o".to_owned(),
            pattern,
        ];
        if single_thread {
            args.push("-T".to_owned());
            args.push("1".to_owned());
        }
        if let Some(pw) = password {
            args.push("-p".to_owned());
            args.push(pw.to_owned());
        }
        for &flag in extra_flags {
            args.push(flag.to_owned());
        }
        args.push(input_arg.clone());
        if let Some((range, _)) = page_spec {
            args.push(range.to_owned());
        }
        args
    };

    let our_args = build_args(format!("{work_rel}/ours-page-%d.ppm"), true);
    let ref_args = build_args(format!("{work_rel}/ref-page-%d.ppm"), false);

    let our_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &our_args, &folder.join("ours-draw"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run rupdf draw: {err}", target.id));
                return;
            }
        };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "draw", &our_done) {
        eval.hard_failures.push(crash);
        return;
    }

    let ref_done =
        match ctx
            .mutool
            .launcher()
            .run(ctx.root, &ref_args, &folder.join("ref-draw"), REF_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                eval.hard_failures
                    .push(format!("{}: cannot run mutool draw: {err}", target.id));
                return;
            }
        };

    if ref_done.ending == Ending::Succeeded && our_done.ending != Ending::Succeeded {
        eval.hard_failures.push(format!(
            "{}: rupdf draw failed where mutool succeeded: {}",
            target.id,
            first_line(&our_done.stderr)
        ));
    }

    if our_done.ending == Ending::Succeeded && ref_done.ending != Ending::Succeeded {
        eval.rows.push(ReportRow {
            case_id: target.id.clone(),
            format: target.format.clone(),
            mode: "raster".to_owned(),
            rupdf_status: "ok-superset".to_owned(),
            mutool_status: ending_label(ref_done.ending).to_owned(),
            psnr_db: "-".to_owned(),
            text_match_pct: "-".to_owned(),
            qpdf_status: "-".to_owned(),
            duration_ms: millis(t0.elapsed()),
            notes: sanitize_tsv(&format!(
                "rupdf rendered cleanly; mutool failed ({})",
                first_line(&ref_done.stderr)
            )),
        });
        return;
    }

    if our_done.ending != Ending::Succeeded || ref_done.ending != Ending::Succeeded {
        if our_done.ending != Ending::Succeeded && ref_done.ending != Ending::Succeeded {
            eval.hard_failures.push(format!(
                "{}: rupdf failed to render valid document ({}): {}",
                target.id,
                target.rel_file,
                first_line(&our_done.stderr)
            ));
        }
        eval.rows.push(ReportRow {
            case_id: target.id.clone(),
            format: target.format.clone(),
            mode: "raster".to_owned(),
            rupdf_status: ending_label(our_done.ending).to_owned(),
            mutool_status: ending_label(ref_done.ending).to_owned(),
            psnr_db: "-".to_owned(),
            text_match_pct: "-".to_owned(),
            qpdf_status: "-".to_owned(),
            duration_ms: millis(t0.elapsed()),
            notes: "both failed to render".to_owned(),
        });
        return;
    }

    let our_raw = collect_numbered_raw_bytes(folder, "ours-page-", expected_pages);
    let ref_raw = collect_numbered_raw_bytes(folder, "ref-page-", expected_pages);
    match compute_raster_stats(&our_raw, &ref_raw) {
        Ok(stats) => {
            eval.raster_tolerance_ok = Some(stats.tolerance_ok);
            eval.raster_psnr = Some(stats.psnr_db);
            eval.measured.push((
                target.id.clone(),
                "raster".to_owned(),
                MeasuredMetric::Raster(stats.psnr_db),
            ));
            let psnr_str = format_psnr(stats.psnr_db);
            let exact_pct = if stats.total_pixels == 0 {
                100.0
            } else {
                (stats.exact_pixels as f64 / stats.total_pixels as f64) * 100.0
            };
            if !stats.tolerance_ok {
                eval.divergences.push(DivergenceRow {
                    case_id: target.id.clone(),
                    mode: "raster".to_owned(),
                    metric: format!("PSNR {psnr_str} dB (exact {exact_pct:.2}%)"),
                    detail: stats.tolerance_note.clone(),
                });
            }
            eval.rows.push(ReportRow {
                case_id: target.id.clone(),
                format: target.format.clone(),
                mode: "raster".to_owned(),
                rupdf_status: if stats.tolerance_ok {
                    "same".to_owned()
                } else {
                    "diff".to_owned()
                },
                mutool_status: "ok".to_owned(),
                psnr_db: psnr_str,
                text_match_pct: "-".to_owned(),
                qpdf_status: "-".to_owned(),
                duration_ms: millis(t0.elapsed()),
                notes: sanitize_tsv(&format!(
                    "pages={}, exact={exact_pct:.2}%, max_delta={}, {}",
                    stats.pages_compared, stats.max_delta, stats.tolerance_note
                )),
            });
        }
        Err(err) => {
            eval.hard_failures.push(format!(
                "{}: raster output could not be decoded: {err}",
                target.id
            ));
            eval.rows.push(ReportRow {
                case_id: target.id.clone(),
                format: target.format.clone(),
                mode: "raster".to_owned(),
                rupdf_status: "parse-err".to_owned(),
                mutool_status: "ok".to_owned(),
                psnr_db: "-".to_owned(),
                text_match_pct: "-".to_owned(),
                qpdf_status: "-".to_owned(),
                duration_ms: millis(t0.elapsed()),
                notes: sanitize_tsv(&err),
            });
        }
    }
}

fn run_text_comparison(
    ctx: &EvalContext<'_>,
    work: &TargetWork<'_>,
    page_range: Option<&str>,
    eval: &mut DocEvaluation,
) {
    let TargetWork {
        target,
        folder,
        work_rel,
        password,
    } = *work;
    let t0 = Instant::now();
    let input_arg = format!("{FILES}/{}", target.rel_file);
    let our_txt_path = folder.join("ours.txt");
    let ref_txt_path = folder.join("ref.txt");
    let _ = fs::remove_file(&our_txt_path);
    let _ = fs::remove_file(&ref_txt_path);

    let build_args = |out_rel: String| {
        let mut args = vec![
            "draw".to_owned(),
            "-q".to_owned(),
            "-F".to_owned(),
            "txt".to_owned(),
            "-o".to_owned(),
            out_rel,
        ];
        if let Some(pw) = password {
            args.push("-p".to_owned());
            args.push(pw.to_owned());
        }
        args.push(input_arg.clone());
        if let Some(range) = page_range {
            args.push(range.to_owned());
        }
        args
    };

    let our_done = match ctx.ours.launcher().run(
        ctx.root,
        &build_args(format!("{work_rel}/ours.txt")),
        &folder.join("ours-txt"),
        OUR_LIMIT,
    ) {
        Ok(done) => done,
        Err(err) => {
            eval.hard_failures
                .push(format!("{}: cannot run rupdf txt: {err}", target.id));
            return;
        }
    };
    if let Some(crash) = check_rupdf_crash_or_timeout(&target.id, "txt", &our_done) {
        eval.hard_failures.push(crash);
        return;
    }

    let ref_done = match ctx.mutool.launcher().run(
        ctx.root,
        &build_args(format!("{work_rel}/ref.txt")),
        &folder.join("ref-txt"),
        REF_LIMIT,
    ) {
        Ok(done) => done,
        Err(err) => {
            eval.hard_failures
                .push(format!("{}: cannot run mutool txt: {err}", target.id));
            return;
        }
    };

    if ref_done.ending == Ending::Succeeded && our_done.ending != Ending::Succeeded {
        eval.hard_failures.push(format!(
            "{}: rupdf txt failed where mutool succeeded: {}",
            target.id,
            first_line(&our_done.stderr)
        ));
    }

    if our_done.ending != Ending::Succeeded || ref_done.ending != Ending::Succeeded {
        eval.rows.push(ReportRow {
            case_id: target.id.clone(),
            format: target.format.clone(),
            mode: "text".to_owned(),
            rupdf_status: ending_label(our_done.ending).to_owned(),
            mutool_status: ending_label(ref_done.ending).to_owned(),
            psnr_db: "-".to_owned(),
            text_match_pct: "-".to_owned(),
            qpdf_status: "-".to_owned(),
            duration_ms: millis(t0.elapsed()),
            notes: "non-comparable text status".to_owned(),
        });
        return;
    }

    let our_bytes = fs::read(&our_txt_path).unwrap_or_default();
    let ref_bytes = fs::read(&ref_txt_path).unwrap_or_default();
    let stats = compute_text_stats(&our_bytes, &ref_bytes);
    eval.text_similarity = Some((
        stats.exact_normalized,
        stats.char_similarity_pct,
        stats.word_similarity_pct,
    ));
    eval.measured.push((
        target.id.clone(),
        "text".to_owned(),
        MeasuredMetric::Text {
            char_pct: stats.char_similarity_pct,
            word_pct: stats.word_similarity_pct,
        },
    ));
    if !stats.exact_normalized && stats.word_similarity_pct < 90.0 {
        eval.divergences.push(DivergenceRow {
            case_id: target.id.clone(),
            mode: "text".to_owned(),
            metric: format!(
                "char {:.2}% / word {:.2}%",
                stats.char_similarity_pct, stats.word_similarity_pct
            ),
            detail: format!(
                "rupdf_chars={}, mutool_chars={}",
                stats.rupdf_chars, stats.mutool_chars
            ),
        });
    }
    eval.rows.push(ReportRow {
        case_id: target.id.clone(),
        format: target.format.clone(),
        mode: "text".to_owned(),
        rupdf_status: if stats.exact_normalized {
            "same".to_owned()
        } else {
            "diff".to_owned()
        },
        mutool_status: "ok".to_owned(),
        psnr_db: "-".to_owned(),
        text_match_pct: format!("{:.2}", stats.char_similarity_pct),
        qpdf_status: "-".to_owned(),
        duration_ms: millis(t0.elapsed()),
        notes: sanitize_tsv(&format!(
            "word_sim={:.2}%, rupdf_chars={}, mutool_chars={}",
            stats.word_similarity_pct, stats.rupdf_chars, stats.mutool_chars
        )),
    });
}

fn build_pdf_transform_jobs(
    ctx: &EvalContext<'_>,
    targets: &[DocTarget],
    valid_pdf_pages: &BTreeMap<String, usize>,
) -> Vec<PdfTransformJob> {
    // Probe baseline `qpdf --check` status on every valid & encrypted input PDF in parallel.
    let pdf_inputs: Vec<&DocTarget> = targets
        .iter()
        .filter(|t| matches!(t.kind, DocKind::ValidPdf | DocKind::EncryptedPdf { .. }))
        .collect();

    let input_warnings: BTreeMap<String, bool> = run::in_parallel(&pdf_inputs, |target| {
        let folder = program::work_folder(ctx.root, &format!("ci-qpdf-in-{}", target.id)).ok();
        let mut args = Vec::new();
        if let DocKind::EncryptedPdf { password } = &target.kind {
            args.push(format!("--password={password}"));
        }
        args.push("--check".to_owned());
        args.push(format!("{FILES}/{}", target.rel_file));
        let code = folder
            .and_then(|dir| {
                ctx.qpdf
                    .launcher()
                    .run(ctx.root, &args, &dir.join("qpdf-in"), REF_LIMIT)
                    .ok()
            })
            .and_then(|done| done.exit_code);
        (target.id.clone(), code != Some(0))
    })
    .into_iter()
    .collect();

    let mut jobs = Vec::new();
    for target in &pdf_inputs {
        let had_warn = input_warnings.get(&target.id).copied().unwrap_or(false);
        let input_arg = format!("{FILES}/{}", target.rel_file);
        match &target.kind {
            DocKind::EncryptedPdf { password } => {
                let id = format!("{}-clean-decrypt", target.id);
                let out_rel = format!("{}/out.pdf", program::work_path(&format!("ci-xf-{id}")));
                jobs.push(PdfTransformJob {
                    id,
                    mode: "clean",
                    arguments: vec![
                        "clean".to_owned(),
                        "-D".to_owned(),
                        "-p".to_owned(),
                        password.clone(),
                        input_arg,
                        out_rel.clone(),
                    ],
                    out_rel,
                    input_had_qpdf_warnings: had_warn,
                    input_opened_in_mutool: true,
                    check_kind: QpdfCheckKind::Standard,
                });
            }
            DocKind::ValidPdf => {
                let pages = valid_pdf_pages.get(&target.rel_file).copied().unwrap_or(0);
                let opened = pages > 0;

                // 1. `clean`
                {
                    let id = format!("{}-clean", target.id);
                    let out_rel = format!("{}/out.pdf", program::work_path(&format!("ci-xf-{id}")));
                    jobs.push(PdfTransformJob {
                        id,
                        mode: "clean",
                        arguments: vec!["clean".to_owned(), input_arg.clone(), out_rel.clone()],
                        out_rel,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Standard,
                    });
                }
                // 2. `clean -gggg -z`
                {
                    let id = format!("{}-clean-gz", target.id);
                    let out_rel = format!("{}/out.pdf", program::work_path(&format!("ci-xf-{id}")));
                    jobs.push(PdfTransformJob {
                        id,
                        mode: "clean-gz",
                        arguments: vec![
                            "clean".to_owned(),
                            "-gggg".to_owned(),
                            "-z".to_owned(),
                            input_arg.clone(),
                            out_rel.clone(),
                        ],
                        out_rel,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Standard,
                    });
                }
                // 2b. `clean -l` (linearized output validated with `qpdf --check-linearization`).
                if pages >= 1 {
                    let id = format!("{}-clean-l", target.id);
                    let out_rel = format!("{}/out.pdf", program::work_path(&format!("ci-xf-{id}")));
                    jobs.push(PdfTransformJob {
                        id,
                        mode: "clean-l",
                        arguments: vec![
                            "clean".to_owned(),
                            "-l".to_owned(),
                            input_arg.clone(),
                            out_rel.clone(),
                        ],
                        out_rel,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Linearized,
                    });
                }
                // 3. `bake` on documents up to 30 pages (covers all external corpus + annotations).
                if (1..=30).contains(&pages) {
                    let id = format!("{}-bake", target.id);
                    let out_rel = format!("{}/out.pdf", program::work_path(&format!("ci-xf-{id}")));
                    jobs.push(PdfTransformJob {
                        id,
                        mode: "bake",
                        arguments: vec!["bake".to_owned(), input_arg.clone(), out_rel.clone()],
                        out_rel,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Standard,
                    });
                }
                // 4. `poster` & `trim` on documents up to 15 pages.
                if (1..=15).contains(&pages) {
                    let poster_id = format!("{}-poster", target.id);
                    let poster_out = format!(
                        "{}/out.pdf",
                        program::work_path(&format!("ci-xf-{poster_id}"))
                    );
                    jobs.push(PdfTransformJob {
                        id: poster_id,
                        mode: "poster",
                        arguments: vec![
                            "poster".to_owned(),
                            "-x".to_owned(),
                            "2".to_owned(),
                            "-y".to_owned(),
                            "2".to_owned(),
                            input_arg.clone(),
                            poster_out.clone(),
                        ],
                        out_rel: poster_out,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Standard,
                    });

                    let trim_id = format!("{}-trim", target.id);
                    let trim_out = format!(
                        "{}/out.pdf",
                        program::work_path(&format!("ci-xf-{trim_id}"))
                    );
                    jobs.push(PdfTransformJob {
                        id: trim_id,
                        mode: "trim",
                        arguments: vec!["trim".to_owned(), input_arg.clone(), trim_out.clone()],
                        out_rel: trim_out,
                        input_had_qpdf_warnings: had_warn,
                        input_opened_in_mutool: opened,
                        check_kind: QpdfCheckKind::Standard,
                    });
                }
            }
            _ => {}
        }
    }

    // 5. `merge` combining multi-page PDFs with forms, outlines, annotations, and page labels.
    let merge_pairs = [
        (
            "merge-forms-outlines",
            "pdfjs/form_two_pages.pdf",
            "pdfjs/nested_outline.pdf",
            "pdfjs-form-two-pages",
            "pdfjs-nested-outline",
        ),
        (
            "merge-basicapi-labels",
            "pdfjs/basicapi.pdf",
            "pdfjs/labelled_pages.pdf",
            "pdfjs-basicapi",
            "pdfjs-labelled-pages",
        ),
        (
            "merge-annots-qpdflabels",
            "pdfjs/annotation-link-text-popup.pdf",
            "qpdf/11-pages-with-labels.pdf",
            "pdfjs-annot-link-popup",
            "qpdf-11-pages-labels",
        ),
    ];
    for (merge_id, rel_a, rel_b, id_a, id_b) in merge_pairs {
        if ctx.root.join(FILES).join(rel_a).is_file() && ctx.root.join(FILES).join(rel_b).is_file()
        {
            let warn_a = input_warnings.get(id_a).copied().unwrap_or(false);
            let warn_b = input_warnings.get(id_b).copied().unwrap_or(false);
            let out_rel = format!(
                "{}/out.pdf",
                program::work_path(&format!("ci-xf-{merge_id}"))
            );
            jobs.push(PdfTransformJob {
                id: merge_id.to_owned(),
                mode: "merge",
                arguments: vec![
                    "merge".to_owned(),
                    "-g".to_owned(),
                    "-z".to_owned(),
                    "-o".to_owned(),
                    out_rel.clone(),
                    format!("{FILES}/{rel_a}"),
                    format!("{FILES}/{rel_b}"),
                ],
                out_rel,
                input_had_qpdf_warnings: warn_a || warn_b,
                input_opened_in_mutool: true,
                check_kind: QpdfCheckKind::Standard,
            });
        }
    }

    jobs
}

fn evaluate_pdf_transform(ctx: &EvalContext<'_>, job: &PdfTransformJob) -> TransformEvaluation {
    let t0 = Instant::now();
    let work_name = format!("ci-xf-{}", job.id);
    let Ok(folder) = program::work_folder(ctx.root, &work_name) else {
        return TransformEvaluation {
            row: ReportRow {
                case_id: job.id.clone(),
                format: "pdf".to_owned(),
                mode: job.mode.to_owned(),
                rupdf_status: "setup-err".to_owned(),
                mutool_status: "-".to_owned(),
                psnr_db: "-".to_owned(),
                text_match_pct: "-".to_owned(),
                qpdf_status: "error".to_owned(),
                duration_ms: 0,
                notes: "cannot create work folder".to_owned(),
            },
            passed_qpdf: false,
            hard_failure: Some(format!("{}: cannot create work folder", job.id)),
        };
    };
    let out_abs = ctx.root.join(&job.out_rel);
    let _ = fs::remove_file(&out_abs);

    let our_done =
        match ctx
            .ours
            .launcher()
            .run(ctx.root, &job.arguments, &folder.join("rupdf"), OUR_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                return TransformEvaluation {
                    row: ReportRow {
                        case_id: job.id.clone(),
                        format: "pdf".to_owned(),
                        mode: job.mode.to_owned(),
                        rupdf_status: "spawn-err".to_owned(),
                        mutool_status: "-".to_owned(),
                        psnr_db: "-".to_owned(),
                        text_match_pct: "-".to_owned(),
                        qpdf_status: "error".to_owned(),
                        duration_ms: millis(t0.elapsed()),
                        notes: sanitize_tsv(&err),
                    },
                    passed_qpdf: false,
                    hard_failure: Some(format!("{}: {err}", job.id)),
                };
            }
        };

    if let Some(crash) = check_rupdf_crash_or_timeout(&job.id, job.mode, &our_done) {
        return TransformEvaluation {
            row: ReportRow {
                case_id: job.id.clone(),
                format: "pdf".to_owned(),
                mode: job.mode.to_owned(),
                rupdf_status: ending_label(our_done.ending).to_owned(),
                mutool_status: "-".to_owned(),
                psnr_db: "-".to_owned(),
                text_match_pct: "-".to_owned(),
                qpdf_status: "skipped".to_owned(),
                duration_ms: millis(t0.elapsed()),
                notes: sanitize_tsv(&crash),
            },
            passed_qpdf: false,
            hard_failure: Some(crash),
        };
    }

    let out_bytes = fs::metadata(&out_abs).map(|m| m.len()).unwrap_or(0);
    if our_done.ending != Ending::Succeeded || out_bytes == 0 {
        let hard = job.input_opened_in_mutool.then(|| {
            format!(
                "{}: rupdf {} failed to write PDF: {}",
                job.id,
                job.mode,
                first_line(&our_done.stderr)
            )
        });
        return TransformEvaluation {
            row: ReportRow {
                case_id: job.id.clone(),
                format: "pdf".to_owned(),
                mode: job.mode.to_owned(),
                rupdf_status: ending_label(our_done.ending).to_owned(),
                mutool_status: "-".to_owned(),
                psnr_db: "-".to_owned(),
                text_match_pct: "-".to_owned(),
                qpdf_status: "no-output".to_owned(),
                duration_ms: millis(t0.elapsed()),
                notes: sanitize_tsv(first_line(&our_done.stderr)),
            },
            passed_qpdf: false,
            hard_failure: hard,
        };
    }

    let qpdf_args = vec!["--check".to_owned(), job.out_rel.clone()];
    let qpdf_done =
        match ctx
            .qpdf
            .launcher()
            .run(ctx.root, &qpdf_args, &folder.join("qpdf"), REF_LIMIT)
        {
            Ok(done) => done,
            Err(err) => {
                return TransformEvaluation {
                    row: ReportRow {
                        case_id: job.id.clone(),
                        format: "pdf".to_owned(),
                        mode: job.mode.to_owned(),
                        rupdf_status: "ok".to_owned(),
                        mutool_status: "-".to_owned(),
                        psnr_db: "-".to_owned(),
                        text_match_pct: "-".to_owned(),
                        qpdf_status: "qpdf-spawn-err".to_owned(),
                        duration_ms: millis(t0.elapsed()),
                        notes: sanitize_tsv(&err),
                    },
                    passed_qpdf: false,
                    hard_failure: Some(format!("{}: cannot run qpdf: {err}", job.id)),
                };
            }
        };

    let verdict = classify_qpdf_exit(qpdf_done.exit_code, job.input_had_qpdf_warnings);
    let qpdf_detail = if qpdf_done.stderr.trim().is_empty() {
        String::from_utf8_lossy(&qpdf_done.stdout).into_owned()
    } else {
        qpdf_done.stderr
    };
    let mut hard_failure = (!verdict.is_pass()).then(|| {
        format!(
            "{}: qpdf --check reported {} (exit {:?}) on rupdf {} output: {}",
            job.id,
            verdict.label(),
            qpdf_done.exit_code,
            job.mode,
            first_line(&qpdf_detail)
        )
    });
    let mut qpdf_status = verdict.label().to_owned();
    let mut notes = format!(
        "bytes={out_bytes}, qpdf_exit={:?}, {}",
        qpdf_done.exit_code,
        first_line(&qpdf_detail)
    );
    let mut passed_qpdf = verdict.is_pass();

    if job.check_kind == QpdfCheckKind::Linearized {
        let lin_args = vec!["--check-linearization".to_owned(), job.out_rel.clone()];
        match ctx
            .qpdf
            .launcher()
            .run(ctx.root, &lin_args, &folder.join("qpdf-lin"), REF_LIMIT)
        {
            Ok(lin_done) => {
                if let Err(lin_err) = classify_qpdf_linearization(
                    lin_done.exit_code,
                    &lin_done.stdout,
                    &lin_done.stderr,
                    job.input_had_qpdf_warnings,
                ) {
                    passed_qpdf = false;
                    qpdf_status = "linearization-err".to_owned();
                    notes = format!("bytes={out_bytes}, {lin_err}");
                    if hard_failure.is_none() {
                        hard_failure = Some(format!(
                            "{}: qpdf --check-linearization failed on rupdf {} output: {lin_err}",
                            job.id, job.mode
                        ));
                    }
                } else {
                    notes.push_str(", linearization=ok");
                }
            }
            Err(err) => {
                passed_qpdf = false;
                qpdf_status = "qpdf-lin-spawn-err".to_owned();
                notes = format!("bytes={out_bytes}, cannot run qpdf --check-linearization: {err}");
                if hard_failure.is_none() {
                    hard_failure = Some(format!(
                        "{}: cannot run qpdf --check-linearization: {err}",
                        job.id
                    ));
                }
            }
        }
    }

    TransformEvaluation {
        row: ReportRow {
            case_id: job.id.clone(),
            format: "pdf".to_owned(),
            mode: job.mode.to_owned(),
            rupdf_status: "ok".to_owned(),
            mutool_status: "-".to_owned(),
            psnr_db: "-".to_owned(),
            text_match_pct: "-".to_owned(),
            qpdf_status,
            duration_ms: millis(t0.elapsed()),
            notes: sanitize_tsv(&notes),
        },
        passed_qpdf,
        hard_failure,
    }
}

fn classify_qpdf_exit(code: Option<i32>, input_had_warnings: bool) -> QpdfVerdict {
    match code {
        Some(0) => QpdfVerdict::Clean,
        Some(3) if input_had_warnings => QpdfVerdict::WarnInherited,
        Some(3) => QpdfVerdict::WarnNew,
        _ => QpdfVerdict::Error,
    }
}

fn classify_qpdf_linearization(
    code: Option<i32>,
    stdout: &[u8],
    stderr: &str,
    input_had_warnings: bool,
) -> Result<(), String> {
    let stdout_text = String::from_utf8_lossy(stdout);
    let lin_clean = stdout_text.contains("no linearization errors");
    let exit_ok = matches!(code, Some(0)) || (matches!(code, Some(3)) && input_had_warnings);
    if lin_clean && exit_ok {
        return Ok(());
    }
    let detail = if !stderr.trim().is_empty() {
        first_line(stderr)
    } else {
        first_line(&stdout_text)
    };
    Err(format!("exit={code:?}, {detail}"))
}

pub(crate) fn compute_psnr_stats(lhs: &[u8], rhs: &[u8]) -> Result<PsnrStats, String> {
    let lhs_pages: Vec<Image> = Pages::new(lhs)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("cannot decode first PPM: {err}"))?;
    let rhs_pages: Vec<Image> = Pages::new(rhs)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| format!("cannot decode second PPM: {err}"))?;
    if lhs_pages.is_empty() || rhs_pages.is_empty() {
        return Err("empty raster output".to_owned());
    }

    let paired = lhs_pages.len().min(rhs_pages.len());
    let mut total_pixels = 0_u64;
    let mut exact_pixels = 0_u64;
    let mut max_delta = 0_u8;
    let mut sq_error_sum = 0_u128;
    let mut total_samples = 0_u64;

    for (lhs_img, rhs_img) in lhs_pages.iter().zip(&rhs_pages).take(paired) {
        let lhs_rgb = lhs_img.to_rgb();
        let rhs_rgb = rhs_img.to_rgb();
        let common_w = lhs_img.width.min(rhs_img.width) as usize;
        let common_h = lhs_img.height.min(rhs_img.height) as usize;
        let lhs_w = lhs_img.width as usize;
        let rhs_w = rhs_img.width as usize;

        for y in 0..common_h {
            for x in 0..common_w {
                let li = (y * lhs_w + x) * 3;
                let ri = (y * rhs_w + x) * 3;
                let la = &lhs_rgb[li..li + 3];
                let ra = &rhs_rgb[ri..ri + 3];
                total_pixels += 1;
                if la == ra {
                    exact_pixels += 1;
                } else {
                    for (&a, &b) in la.iter().zip(ra) {
                        let d = a.abs_diff(b);
                        max_delta = max_delta.max(d);
                        let d_u128 = u128::from(d);
                        sq_error_sum += d_u128 * d_u128;
                    }
                }
                total_samples += 3;
            }
        }

        let lhs_area = u64::from(lhs_img.width) * u64::from(lhs_img.height);
        let rhs_area = u64::from(rhs_img.width) * u64::from(rhs_img.height);
        let common_area = (common_w as u64) * (common_h as u64);
        let extra_pixels = lhs_area.max(rhs_area).saturating_sub(common_area);
        if extra_pixels > 0 {
            total_pixels += extra_pixels;
            total_samples += extra_pixels * 3;
            max_delta = 255;
            sq_error_sum += u128::from(extra_pixels) * 3 * 255 * 255;
        }
    }

    if lhs_pages.len() != rhs_pages.len() {
        for extra_img in lhs_pages
            .iter()
            .skip(paired)
            .chain(rhs_pages.iter().skip(paired))
        {
            let area = u64::from(extra_img.width) * u64::from(extra_img.height);
            total_pixels += area;
            total_samples += area * 3;
            max_delta = 255;
            sq_error_sum += u128::from(area) * 3 * 255 * 255;
        }
    }

    let psnr_db = if sq_error_sum == 0 || total_samples == 0 {
        None
    } else {
        let mse = (sq_error_sum as f64) / (total_samples as f64);
        Some(10.0 * ((255.0_f64 * 255.0) / mse).log10())
    };

    Ok(PsnrStats {
        pages_compared: paired,
        total_pixels,
        exact_pixels,
        max_delta,
        psnr_db,
    })
}

fn compute_raster_stats(ours: &[u8], reference: &[u8]) -> Result<RasterStats, String> {
    let psnr = compute_psnr_stats(ours, reference)?;
    let (tolerance_ok, tolerance_note) =
        match compare_raster_with(ours, reference, RasterOptions::default()) {
            Ok(()) => (true, "within tolerance".to_owned()),
            Err(diff) => (
                false,
                format!(
                    "page {}: {} px cluster up to {} at ({}, {})",
                    diff.page, diff.pixels, diff.max, diff.x, diff.y
                ),
            ),
        };

    Ok(RasterStats {
        pages_compared: psnr.pages_compared,
        total_pixels: psnr.total_pixels,
        exact_pixels: psnr.exact_pixels,
        max_delta: psnr.max_delta,
        psnr_db: psnr.psnr_db,
        tolerance_ok,
        tolerance_note,
    })
}

pub(crate) fn compute_text_stats(ours: &[u8], reference: &[u8]) -> TextStats {
    let exact_normalized = compare(Rule::Text, ours, reference).is_ok();
    let our_str = normalize_whitespace(&String::from_utf8_lossy(ours));
    let ref_str = normalize_whitespace(&String::from_utf8_lossy(reference));
    let our_chars: Vec<char> = our_str.chars().collect();
    let ref_chars: Vec<char> = ref_str.chars().collect();

    let char_similarity_pct = if exact_normalized || (our_chars.is_empty() && ref_chars.is_empty())
    {
        100.0
    } else if our_chars.is_empty() || ref_chars.is_empty() {
        0.0
    } else {
        let a = &our_chars[..our_chars.len().min(MAX_EDIT_CHARS)];
        let b = &ref_chars[..ref_chars.len().min(MAX_EDIT_CHARS)];
        let dist = bounded_levenshtein(a, b);
        let denom = a.len().max(b.len()) as f64;
        ((1.0 - (dist as f64 / denom)).clamp(0.0, 1.0)) * 100.0
    };

    let word_similarity_pct = if exact_normalized {
        100.0
    } else {
        word_multiset_dice(&our_str, &ref_str) * 100.0
    };

    TextStats {
        exact_normalized,
        char_similarity_pct,
        word_similarity_pct,
        rupdf_chars: our_chars.len(),
        mutool_chars: ref_chars.len(),
    }
}

fn normalize_whitespace(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn bounded_levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut curr = vec![0_usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        curr[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = usize::from(ca != cb);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b.len()]
}

fn word_multiset_dice(a: &str, b: &str) -> f64 {
    let mut counts_a: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total_a = 0_usize;
    for w in a.split_whitespace() {
        *counts_a.entry(w).or_insert(0) += 1;
        total_a += 1;
    }
    let mut counts_b: BTreeMap<&str, usize> = BTreeMap::new();
    let mut total_b = 0_usize;
    for w in b.split_whitespace() {
        *counts_b.entry(w).or_insert(0) += 1;
        total_b += 1;
    }
    if total_a == 0 && total_b == 0 {
        return 1.0;
    }
    if total_a == 0 || total_b == 0 {
        return 0.0;
    }
    let overlap: usize = counts_a
        .iter()
        .map(|(word, &ca)| ca.min(counts_b.get(word).copied().unwrap_or(0)))
        .sum();
    (2.0 * overlap as f64) / ((total_a + total_b) as f64)
}

fn max_ink_coverage_pct(images: &[Image]) -> f64 {
    images
        .iter()
        .map(image_ink_coverage_pct)
        .fold(0.0_f64, f64::max)
}

fn image_ink_coverage_pct(image: &Image) -> f64 {
    let rgb = image.to_rgb();
    let total_pixels = rgb.len() / 3;
    if total_pixels == 0 {
        return 0.0;
    }
    let ink_pixels = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .filter(|px| px.iter().any(|&c| c < INK_THRESHOLD))
        .count();
    (ink_pixels as f64 / total_pixels as f64) * 100.0
}

pub(crate) fn parse_xml_page_count(stdout: &[u8]) -> usize {
    let text = String::from_utf8_lossy(stdout);
    let xml_count = text.matches("<page pagenum=\"").count();
    if xml_count > 0 {
        return xml_count;
    }
    parse_info_pages_line(&text).unwrap_or(0)
}

pub(crate) fn parse_info_pages_line(text: &str) -> Option<usize> {
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Pages:") {
            return rest.trim().parse().ok();
        }
    }
    None
}

pub(crate) fn parse_json_pages(stdout: &[u8]) -> Option<usize> {
    let value: serde_json::Value = serde_json::from_slice(stdout).ok()?;
    value
        .get("pages")
        .or_else(|| value.get("page_count"))
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| usize::try_from(n).ok())
}

fn check_rupdf_crash_or_timeout(id: &str, mode: &str, finished: &Finished) -> Option<String> {
    match finished.ending {
        Ending::Crashed => Some(format!(
            "{id} ({mode}): rupdf CRASHED (exit {:?}): {}",
            finished.exit_code,
            first_line(&finished.stderr)
        )),
        Ending::TimedOut => Some(format!("{id} ({mode}): rupdf TIMED OUT (> {OUR_LIMIT:?})")),
        Ending::Succeeded | Ending::Failed => None,
    }
}

pub(crate) fn page_range_arg(sampled_pages: usize) -> String {
    if sampled_pages <= 1 {
        "1".to_owned()
    } else {
        format!("1-{sampled_pages}")
    }
}

pub(crate) fn remove_numbered_files(folder: &Path, prefix: &str, suffix: &str, max_page: usize) {
    for page in 1..=max_page {
        let _ = fs::remove_file(folder.join(format!("{prefix}{page}{suffix}")));
    }
}

pub(crate) fn collect_numbered_raw_bytes(folder: &Path, prefix: &str, max_page: usize) -> Vec<u8> {
    let mut combined = Vec::new();
    for page in 1..=max_page {
        let path = folder.join(format!("{prefix}{page}.ppm"));
        if let Ok(bytes) = fs::read(&path) {
            combined.extend_from_slice(&bytes);
        }
    }
    combined
}

fn load_numbered_ppms(folder: &Path, prefix: &str, max_page: usize) -> Result<Vec<Image>, String> {
    let raw = collect_numbered_raw_bytes(folder, prefix, max_page);
    let images: Vec<Image> = Pages::new(&raw)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|err| err.to_string())?;
    if images.is_empty() {
        Err("no PPM pages produced".to_owned())
    } else {
        Ok(images)
    }
}

pub(crate) fn ending_label(ending: Ending) -> &'static str {
    match ending {
        Ending::Succeeded => "ok",
        Ending::Failed => "failed",
        Ending::Crashed => "crashed",
        Ending::TimedOut => "timeout",
    }
}

pub(crate) fn format_psnr(psnr: Option<f64>) -> String {
    match psnr {
        None => "inf".to_owned(),
        Some(val) => format!("{val:.2}"),
    }
}

pub(crate) fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

pub(crate) fn first_line(text: &str) -> &str {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("")
}

fn sanitize_id(raw: &str) -> String {
    raw.chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

pub(crate) fn sanitize_tsv(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\t' | '\r' | '\n' => ' ',
            _ => ch,
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parse_optional_floor(raw: &str, field: &str, case_id: &str) -> Result<Option<f64>, String> {
    let trimmed = raw.trim();
    if trimmed == "-" || trimmed.is_empty() {
        return Ok(None);
    }
    let val = trimmed
        .parse::<f64>()
        .map_err(|_| format!("parity/baseline.tsv ({case_id}): invalid {field} '{raw}'"))?;
    if !val.is_finite() || val < 0.0 {
        return Err(format!(
            "parity/baseline.tsv ({case_id}): {field} must be finite and >= 0.0, got '{raw}'"
        ));
    }
    Ok(Some(val))
}

/// Reads and validates per-document PSNR and text regression ratchet floors from `parity/baseline.tsv`.
fn read_baseline(root: &Path) -> Result<Vec<BaselineFloor>, String> {
    let path = root.join("parity/baseline.tsv");
    let rows = tsv::read(
        &path,
        [
            "case_id",
            "mode",
            "min_psnr_db",
            "min_text_char_pct",
            "min_text_word_pct",
        ],
    )?;
    let mut seen = BTreeSet::new();
    let mut floors = Vec::with_capacity(rows.len());
    for [case_id, mode, min_psnr, min_char, min_word] in rows {
        if !matches!(mode.as_str(), "raster" | "text") {
            return Err(format!(
                "parity/baseline.tsv ({case_id}): unsupported mode '{mode}' (expected raster or text)"
            ));
        }
        if !seen.insert((case_id.clone(), mode.clone())) {
            return Err(format!(
                "parity/baseline.tsv: duplicate entry for ({case_id}, {mode})"
            ));
        }
        let min_psnr_db = parse_optional_floor(&min_psnr, "min_psnr_db", &case_id)?;
        let min_text_char_pct = parse_optional_floor(&min_char, "min_text_char_pct", &case_id)?;
        let min_text_word_pct = parse_optional_floor(&min_word, "min_text_word_pct", &case_id)?;
        floors.push(BaselineFloor {
            case_id,
            mode,
            min_psnr_db,
            min_text_char_pct,
            min_text_word_pct,
        });
    }
    Ok(floors)
}

/// Checks every baseline floor against measured CI metrics, returning `(passed, failures)`.
fn check_baseline(
    floors: &[BaselineFloor],
    measured: &BTreeMap<(String, String), MeasuredMetric>,
) -> (usize, Vec<String>) {
    let mut passed = 0_usize;
    let mut failures = Vec::new();
    for floor in floors {
        let key = (floor.case_id.clone(), floor.mode.clone());
        match (floor.mode.as_str(), measured.get(&key)) {
            ("raster", Some(MeasuredMetric::Raster(actual_opt))) => {
                if let (Some(min_psnr), Some(actual)) = (floor.min_psnr_db, *actual_opt)
                    && actual < min_psnr
                {
                    failures.push(format!(
                        "{} (raster): PSNR regressed to {actual:.2} dB (baseline floor {min_psnr:.2} dB)",
                        floor.case_id
                    ));
                } else {
                    passed += 1;
                }
            }
            ("raster", _) => {
                let floor_note = floor
                    .min_psnr_db
                    .map_or_else(|| "none".to_owned(), |v| format!("{v:.2} dB"));
                failures.push(format!(
                    "{} (raster): missing measured PSNR (failed to open/render; baseline floor {floor_note})",
                    floor.case_id
                ));
            }
            ("text", Some(MeasuredMetric::Text { char_pct, word_pct })) => {
                let mut regressed = false;
                if let Some(min_char) = floor.min_text_char_pct
                    && *char_pct < min_char
                {
                    failures.push(format!(
                        "{} (text): char similarity regressed to {char_pct:.2}% (baseline floor {min_char:.2}%)",
                        floor.case_id
                    ));
                    regressed = true;
                }
                if let Some(min_word) = floor.min_text_word_pct
                    && *word_pct < min_word
                {
                    failures.push(format!(
                        "{} (text): word similarity regressed to {word_pct:.2}% (baseline floor {min_word:.2}%)",
                        floor.case_id
                    ));
                    regressed = true;
                }
                if !regressed {
                    passed += 1;
                }
            }
            ("text", _) => {
                failures.push(format!(
                    "{} (text): missing measured text similarity (failed to open/extract)",
                    floor.case_id
                ));
            }
            _ => {}
        }
    }
    (passed, failures)
}

fn write_report_tsv(path: &Path, rows: &[ReportRow]) -> Result<(), String> {
    let mut out = String::from(
        "case_id\tformat\tmode\trupdf_status\tmutool_status\tpsnr_db\ttext_match_pct\tqpdf_status\tduration_ms\tnotes\n",
    );
    for row in rows {
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            sanitize_tsv(&row.case_id),
            sanitize_tsv(&row.format),
            sanitize_tsv(&row.mode),
            sanitize_tsv(&row.rupdf_status),
            sanitize_tsv(&row.mutool_status),
            sanitize_tsv(&row.psnr_db),
            sanitize_tsv(&row.text_match_pct),
            sanitize_tsv(&row.qpdf_status),
            row.duration_ms,
            sanitize_tsv(&row.notes),
        );
    }
    fs::write(path, out).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn format_opt_psnr(psnr: Option<Option<f64>>) -> String {
    match psnr {
        None => "-".to_owned(),
        Some(inner) => format_psnr(inner),
    }
}

fn format_opt_pct(pct: Option<f64>) -> String {
    match pct {
        None => "-".to_owned(),
        Some(val) => format!("{val:.2}"),
    }
}

fn write_pdfium_report_tsv(path: &Path, rows: &[PdfiumEvalRow]) -> Result<(), String> {
    let mut out = String::from(
        "case_id\trupdf_pages\tmupdf_pages\tpdfium_pages\tpdfium_status\t\
         psnr_rupdf_vs_mupdf_db\tpsnr_rupdf_vs_pdfium_db\tpsnr_mupdf_vs_pdfium_db\t\
         exact_rupdf_vs_pdfium_pct\texact_mupdf_vs_pdfium_pct\t\
         text_char_rupdf_vs_pdfium_pct\ttext_word_rupdf_vs_pdfium_pct\t\
         text_char_mupdf_vs_pdfium_pct\ttext_word_mupdf_vs_pdfium_pct\t\
         assessment\tduration_ms\n",
    );
    for row in rows {
        let pf_pages = row
            .pdfium_pages
            .map_or_else(|| "-".to_owned(), |n| n.to_string());
        let _ = writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            sanitize_tsv(&row.case_id),
            row.rupdf_pages,
            row.mupdf_pages,
            pf_pages,
            sanitize_tsv(&row.pdfium_status),
            format_opt_psnr(row.psnr_rupdf_vs_mupdf),
            format_opt_psnr(row.psnr_rupdf_vs_pdfium),
            format_opt_psnr(row.psnr_mupdf_vs_pdfium),
            format_opt_pct(row.exact_rupdf_vs_pdfium_pct),
            format_opt_pct(row.exact_mupdf_vs_pdfium_pct),
            format_opt_pct(row.text_rupdf_vs_pdfium_char),
            format_opt_pct(row.text_rupdf_vs_pdfium_word),
            format_opt_pct(row.text_mupdf_vs_pdfium_char),
            format_opt_pct(row.text_mupdf_vs_pdfium_word),
            row.assessment,
            row.duration_ms,
        );
    }
    fs::write(path, out).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

struct SummaryMetrics {
    elapsed: Duration,
    dpi: u32,
    planted: usize,
    external_count: usize,
    local_count: usize,
    rupdf_version: String,
    mutool_version: String,
    pdfium_version: Option<String>,
    qpdf_version: String,
    page_agreements: usize,
    page_checks: usize,
    raster_tolerance_passes: usize,
    raster_checks: usize,
    raster_exact_images: usize,
    finite_psnrs: Vec<f64>,
    text_exact_matches: usize,
    text_checks: usize,
    char_sim_sum: f64,
    word_sim_sum: f64,
    qpdf_passed: usize,
    qpdf_total: usize,
    qpdf_by_mode: BTreeMap<String, (usize, usize)>,
    baseline_passed: usize,
    baseline_total: usize,
    office_rows: Vec<OfficeSupersetRow>,
    pdfium_rows: Vec<PdfiumEvalRow>,
    divergences: Vec<DivergenceRow>,
    hard_failures: Vec<String>,
}

fn pct_str(numer: usize, denom: usize) -> String {
    if denom == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.1}%", (numer as f64 / denom as f64) * 100.0)
    }
}

fn write_summary_markdown(path: &Path, m: &SummaryMetrics) -> Result<(), String> {
    let gate_status = if m.hard_failures.is_empty() {
        "PASSED"
    } else {
        "FAILED"
    };
    let mean_psnr = if m.finite_psnrs.is_empty() {
        "inf (all exact)".to_owned()
    } else {
        let sum: f64 = m.finite_psnrs.iter().sum();
        format!(
            "{:.2} dB ({} bit-exact)",
            sum / (m.finite_psnrs.len() as f64),
            m.raster_exact_images
        )
    };
    let mean_char_sim = if m.text_checks == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.2}%", m.char_sim_sum / (m.text_checks as f64))
    };
    let mean_word_sim = if m.text_checks == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.2}%", m.word_sim_sum / (m.text_checks as f64))
    };
    let office_passed = m.office_rows.iter().filter(|r| r.passed).count();

    let mut md = String::new();
    let _ = writeln!(md, "## RuPDF Differential Parity & Structural PDF Report");
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "- **CI Gate Status:** **{gate_status}** ({:.2}s at {} DPI)",
        m.elapsed.as_secs_f64(),
        m.dpi
    );
    let _ = writeln!(md, "- **RuPDF:** `{}`", m.rupdf_version);
    let _ = writeln!(md, "- **MuPDF Oracle:** `{}`", m.mutool_version);
    if let Some(pdfium_ver) = &m.pdfium_version {
        let _ = writeln!(md, "- **PDFium Oracle:** `{pdfium_ver}`");
    }
    let _ = writeln!(md, "- **qpdf Validator:** `{}`", m.qpdf_version);
    let _ = writeln!(
        md,
        "- **Verified Corpus:** {} external SHA-256-locked files, {} local fixtures, plus encrypted and 18 stratified damaged samples",
        m.external_count, m.local_count
    );
    let _ = writeln!(md);

    let _ = writeln!(md, "### Summary Metrics");
    let _ = writeln!(md);
    let _ = writeln!(md, "| Metric | Score | Rate |");
    let _ = writeln!(md, "| --- | --- | --- |");
    let _ = writeln!(
        md,
        "| Planted mutation self-test | {}/{EXPECTED_PLANTED} | {} |",
        m.planted,
        pct_str(m.planted, EXPECTED_PLANTED)
    );
    let _ = writeln!(
        md,
        "| PDF page-count agreement (`rupdf` vs `mutool`) | {}/{} | {} |",
        m.page_agreements,
        m.page_checks,
        pct_str(m.page_agreements, m.page_checks)
    );
    let _ = writeln!(
        md,
        "| Raster tolerance agreement ({} DPI) | {}/{} | {} |",
        m.dpi,
        m.raster_tolerance_passes,
        m.raster_checks,
        pct_str(m.raster_tolerance_passes, m.raster_checks)
    );
    let _ = writeln!(
        md,
        "| Mean raster PSNR (non-identical pages) | {mean_psnr} | - |"
    );
    let _ = writeln!(
        md,
        "| Text extraction similarity (char / word) | {mean_char_sim} / {mean_word_sim} | {} exact ({}/{}) |",
        pct_str(m.text_exact_matches, m.text_checks),
        m.text_exact_matches,
        m.text_checks
    );
    let _ = writeln!(
        md,
        "| Per-document PSNR & text baseline ratchet (`parity/baseline.tsv`) | {}/{} | {} |",
        m.baseline_passed,
        m.baseline_total,
        pct_str(m.baseline_passed, m.baseline_total)
    );
    let _ = writeln!(
        md,
        "| `qpdf --check` structural PDF validation | {}/{} | {} |",
        m.qpdf_passed,
        m.qpdf_total,
        pct_str(m.qpdf_passed, m.qpdf_total)
    );
    let _ = writeln!(
        md,
        "| Office superset rendering & text extraction | {}/{} | {} |",
        office_passed,
        m.office_rows.len(),
        pct_str(office_passed, m.office_rows.len())
    );
    let _ = writeln!(md);

    let _ = writeln!(md, "### `qpdf --check` Breakdown by PDF Command");
    let _ = writeln!(md);
    let _ = writeln!(md, "| Command | Passed | Total | Pass Rate |");
    let _ = writeln!(md, "| --- | --- | --- | --- |");
    for (mode, &(passed, total)) in &m.qpdf_by_mode {
        let _ = writeln!(
            md,
            "| `{mode}` | {passed} | {total} | {} |",
            pct_str(passed, total)
        );
    }
    let _ = writeln!(md);

    if m.pdfium_version.is_some() && !m.pdfium_rows.is_empty() {
        write_pdfium_summary_section(&mut md, m.dpi, &m.pdfium_rows);
    }

    if !m.office_rows.is_empty() {
        let _ = writeln!(md, "### Office Superset Verification (`RuPDF` vs `mutool`)");
        let _ = writeln!(md);
        let _ = writeln!(
            md,
            "| Fixture | Format | Pages | Non-Blank Ink % | Extracted Chars | Words | `mutool` | `RuPDF` |"
        );
        let _ = writeln!(md, "| --- | --- | --- | --- | --- | --- | --- | --- |");
        for row in &m.office_rows {
            let status = if row.passed { "PASS" } else { "FAIL" };
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {:.2}% | {} | {} | `{}` | **{}** |",
                row.rel_file,
                row.format,
                row.pages,
                row.ink_coverage_pct,
                row.extracted_chars,
                row.extracted_words,
                row.mutool_status,
                status
            );
        }
        let _ = writeln!(md);
    }

    if !m.hard_failures.is_empty() {
        let _ = writeln!(md, "### Hard Gate Failures");
        let _ = writeln!(md);
        for failure in &m.hard_failures {
            let _ = writeln!(md, "- `{}`", sanitize_tsv(failure));
        }
        let _ = writeln!(md);
    }

    if !m.divergences.is_empty() {
        let _ = writeln!(
            md,
            "### Visual / Text Divergences Beyond Tolerance (Top 25)"
        );
        let _ = writeln!(md);
        let _ = writeln!(md, "| Case | Mode | Metric | Detail |");
        let _ = writeln!(md, "| --- | --- | --- | --- |");
        for div in m.divergences.iter().take(25) {
            let _ = writeln!(
                md,
                "| `{}` | `{}` | {} | {} |",
                div.case_id,
                div.mode,
                sanitize_tsv(&div.metric),
                sanitize_tsv(&div.detail)
            );
        }
        let _ = writeln!(md);
    }

    fs::write(path, md).map_err(|err| format!("cannot write {}: {err}", path.display()))
}

fn summarize_psnr_series(iter: impl Iterator<Item = Option<f64>>) -> String {
    let mut exact = 0_usize;
    let mut finite = Vec::new();
    for item in iter {
        match item {
            None => exact += 1,
            Some(val) => finite.push(val),
        }
    }
    if finite.is_empty() && exact == 0 {
        "n/a".to_owned()
    } else if finite.is_empty() {
        format!("inf ({exact} bit-exact)")
    } else {
        let mean = finite.iter().sum::<f64>() / (finite.len() as f64);
        format!("{mean:.2} dB ({exact} bit-exact)")
    }
}

fn summarize_mean_pct(iter: impl Iterator<Item = f64>) -> String {
    let vals: Vec<f64> = iter.collect();
    if vals.is_empty() {
        "n/a".to_owned()
    } else {
        format!("{:.2}%", vals.iter().sum::<f64>() / (vals.len() as f64))
    }
}

fn assessment_priority(assessment: &str) -> u8 {
    match assessment {
        "page-count-diff" => 0,
        "visual-gap" => 1,
        "text-gap" => 2,
        "oracle-variance" => 3,
        "pdfium-failed" => 4,
        _ => 5,
    }
}

fn write_pdfium_summary_section(md: &mut String, dpi: u32, rows: &[PdfiumEvalRow]) {
    let comparable_pages: Vec<&PdfiumEvalRow> =
        rows.iter().filter(|r| r.pdfium_pages.is_some()).collect();
    let ru_pf_page_ok = comparable_pages
        .iter()
        .filter(|r| r.pdfium_pages == Some(r.rupdf_pages))
        .count();
    let mu_pf_page_ok = comparable_pages
        .iter()
        .filter(|r| r.pdfium_pages == Some(r.mupdf_pages))
        .count();

    let ru_pf_psnr = summarize_psnr_series(rows.iter().filter_map(|r| r.psnr_rupdf_vs_pdfium));
    let mu_pf_psnr = summarize_psnr_series(rows.iter().filter_map(|r| r.psnr_mupdf_vs_pdfium));
    let ru_pf_exact = summarize_mean_pct(rows.iter().filter_map(|r| r.exact_rupdf_vs_pdfium_pct));
    let mu_pf_exact = summarize_mean_pct(rows.iter().filter_map(|r| r.exact_mupdf_vs_pdfium_pct));
    let ru_pf_char = summarize_mean_pct(rows.iter().filter_map(|r| r.text_rupdf_vs_pdfium_char));
    let ru_pf_word = summarize_mean_pct(rows.iter().filter_map(|r| r.text_rupdf_vs_pdfium_word));
    let mu_pf_char = summarize_mean_pct(rows.iter().filter_map(|r| r.text_mupdf_vs_pdfium_char));
    let mu_pf_word = summarize_mean_pct(rows.iter().filter_map(|r| r.text_mupdf_vs_pdfium_word));

    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for row in rows {
        *counts.entry(row.assessment).or_insert(0) += 1;
    }

    let _ = writeln!(
        md,
        "### PDFium Cross-Oracle Verification & Inter-Oracle Agreement"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "| Metric ({dpi} DPI) | `RuPDF` vs `PDFium` | `MuPDF` vs `PDFium` (inter-oracle) |"
    );
    let _ = writeln!(md, "| --- | --- | --- |");
    let _ = writeln!(
        md,
        "| PDF page-count agreement | {ru_pf_page_ok}/{} ({}) | {mu_pf_page_ok}/{} ({}) |",
        comparable_pages.len(),
        pct_str(ru_pf_page_ok, comparable_pages.len()),
        comparable_pages.len(),
        pct_str(mu_pf_page_ok, comparable_pages.len())
    );
    let _ = writeln!(md, "| Mean raster PSNR | {ru_pf_psnr} | {mu_pf_psnr} |");
    let _ = writeln!(
        md,
        "| Mean exact-pixel match | {ru_pf_exact} | {mu_pf_exact} |"
    );
    let _ = writeln!(
        md,
        "| Mean text similarity (char / word) | {ru_pf_char} / {ru_pf_word} | {mu_pf_char} / {mu_pf_word} |"
    );
    let _ = writeln!(md);
    let _ = writeln!(
        md,
        "- **Cross-Oracle Classification ({} PDFs):** aligned={}, oracle-variance={}, visual-gap={}, text-gap={}, page-count-diff={}, pdfium-failed={}",
        rows.len(),
        counts.get("aligned").copied().unwrap_or(0),
        counts.get("oracle-variance").copied().unwrap_or(0),
        counts.get("visual-gap").copied().unwrap_or(0),
        counts.get("text-gap").copied().unwrap_or(0),
        counts.get("page-count-diff").copied().unwrap_or(0),
        counts.get("pdfium-failed").copied().unwrap_or(0),
    );
    let _ = writeln!(md);

    let mut sorted: Vec<&PdfiumEvalRow> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        let pa = assessment_priority(a.assessment);
        let pb = assessment_priority(b.assessment);
        pa.cmp(&pb).then_with(|| {
            let va = a.psnr_rupdf_vs_pdfium.flatten().unwrap_or(f64::INFINITY);
            let vb = b.psnr_rupdf_vs_pdfium.flatten().unwrap_or(f64::INFINITY);
            va.total_cmp(&vb)
        })
    });

    let _ = writeln!(
        md,
        "| Case | Pages (Ru/Mu/Pf) | Ru vs Mu (dB) | Ru vs Pf (dB) | Mu vs Pf (dB) | Word Ru/Pf | Word Mu/Pf | Assessment |"
    );
    let _ = writeln!(md, "| --- | --- | --- | --- | --- | --- | --- | --- |");
    for row in sorted.into_iter().take(25) {
        let pf_p = row
            .pdfium_pages
            .map_or_else(|| "-".to_owned(), |n| n.to_string());
        let word_ru_pf = row
            .text_rupdf_vs_pdfium_word
            .map_or_else(|| "-".to_owned(), |v| format!("{v:.2}%"));
        let word_mu_pf = row
            .text_mupdf_vs_pdfium_word
            .map_or_else(|| "-".to_owned(), |v| format!("{v:.2}%"));
        let _ = writeln!(
            md,
            "| `{}` | {}/{}/{} | {} | {} | {} | {word_ru_pf} | {word_mu_pf} | `{}` |",
            row.case_id,
            row.rupdf_pages,
            row.mupdf_pages,
            pf_p,
            format_opt_psnr(row.psnr_rupdf_vs_mupdf),
            format_opt_psnr(row.psnr_rupdf_vs_pdfium),
            format_opt_psnr(row.psnr_mupdf_vs_pdfium),
            row.assessment
        );
    }
    let _ = writeln!(md);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_ci_report_cli_flags() {
        let root = Path::new(".");
        let defaults = parse_args(root, &[]).unwrap();
        assert_eq!(defaults.dpi, 150);
        assert_eq!(defaults.out_dir, root.join("target/parity"));

        let custom = parse_args(root, &["--dpi", "200", "--out-dir", "out/ci"]).unwrap();
        assert_eq!(custom.dpi, 200);
        assert_eq!(custom.out_dir, root.join("out/ci"));

        assert!(parse_args(root, &["--dpi"]).is_err());
        assert!(parse_args(root, &["--out-dir"]).is_err());
        assert!(parse_args(root, &["--unknown"]).is_err());
    }

    #[test]
    fn parses_page_counts_across_xml_info_and_json() {
        let xml = b"<page pagenum=\"1\">\n</page>\n<page pagenum=\"2\">\n</page>\n";
        assert_eq!(parse_xml_page_count(xml), 2);
        assert_eq!(parse_xml_page_count(b"file.pdf:\nPages: 11\n"), 11);
        assert_eq!(
            parse_json_pages(b"{\"command\":\"info\",\"pages\":6}"),
            Some(6)
        );
    }

    #[test]
    fn computes_raster_psnr_and_tolerance() {
        let img_a = b"P6\n4 4\n255\n\
            \xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\
            \xff\x00\x00\x00\xff\x00\x00\x00\xff\xff\xff\xff\
            \xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\
            \xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff";
        let exact = compute_raster_stats(img_a, img_a).unwrap();
        assert_eq!(exact.pages_compared, 1);
        assert_eq!(exact.total_pixels, 16);
        assert_eq!(exact.exact_pixels, 16);
        assert_eq!(exact.max_delta, 0);
        assert!(exact.psnr_db.is_none());
        assert!(exact.tolerance_ok);

        let mut img_b = img_a.to_vec();
        // Perturb a single channel by 5 (within SAMPLE_TOLERANCE = 16).
        let last = img_b.len() - 1;
        img_b[last] = 250;
        let close = compute_raster_stats(img_a, &img_b).unwrap();
        assert_eq!(close.exact_pixels, 15);
        assert_eq!(close.max_delta, 5);
        assert!(close.psnr_db.expect("finite psnr") > 40.0);
        assert!(close.tolerance_ok);
    }

    #[test]
    fn computes_text_similarity_and_non_blank_ink_coverage() {
        let same = compute_text_stats(b"Hello   world\npage 1", b"Hello world page 1");
        assert!(same.exact_normalized);
        assert!((same.char_similarity_pct - 100.0).abs() < 1e-6);
        assert!((same.word_similarity_pct - 100.0).abs() < 1e-6);

        let partial = compute_text_stats(b"alpha beta gamma", b"alpha beta delta");
        assert!(!partial.exact_normalized);
        assert!(partial.word_similarity_pct > 60.0 && partial.word_similarity_pct < 70.0);

        let blank_ppm = b"P6\n2 2\n255\n\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff\xff";
        let blank_imgs: Vec<Image> = Pages::new(blank_ppm).map(Result::unwrap).collect();
        assert_eq!(max_ink_coverage_pct(&blank_imgs), 0.0);

        let inked_ppm = b"P6\n2 2\n255\n\x10\x10\x10\xff\xff\xff\xff\xff\xff\xff\xff\xff";
        let inked_imgs: Vec<Image> = Pages::new(inked_ppm).map(Result::unwrap).collect();
        assert!((max_ink_coverage_pct(&inked_imgs) - 25.0).abs() < 1e-6);
    }

    #[test]
    fn enforces_qpdf_exit_code_policy() {
        assert_eq!(classify_qpdf_exit(Some(0), false), QpdfVerdict::Clean);
        assert_eq!(
            classify_qpdf_exit(Some(3), true),
            QpdfVerdict::WarnInherited
        );
        assert!(classify_qpdf_exit(Some(3), true).is_pass());
        assert_eq!(classify_qpdf_exit(Some(3), false), QpdfVerdict::WarnNew);
        assert!(!classify_qpdf_exit(Some(3), false).is_pass());
        assert_eq!(classify_qpdf_exit(Some(2), true), QpdfVerdict::Error);
        assert!(!classify_qpdf_exit(Some(2), false).is_pass());
    }

    #[test]
    fn baseline_tsv_in_repository_is_well_formed() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let floors = read_baseline(&root).expect("valid parity/baseline.tsv");
        assert!(
            floors.len() >= 80,
            "expected >= 80 baseline entries, got {}",
            floors.len()
        );
    }

    #[test]
    fn enforces_baseline_ratchet_floors() {
        let floors = vec![
            BaselineFloor {
                case_id: "doc-a".to_owned(),
                mode: "raster".to_owned(),
                min_psnr_db: Some(42.0),
                min_text_char_pct: None,
                min_text_word_pct: None,
            },
            BaselineFloor {
                case_id: "doc-b".to_owned(),
                mode: "raster".to_owned(),
                min_psnr_db: Some(50.0),
                min_text_char_pct: None,
                min_text_word_pct: None,
            },
            BaselineFloor {
                case_id: "doc-a".to_owned(),
                mode: "text".to_owned(),
                min_psnr_db: None,
                min_text_char_pct: Some(90.0),
                min_text_word_pct: Some(99.0),
            },
        ];

        // Passing run: above floors and `inf` PSNR.
        let mut passing = BTreeMap::new();
        passing.insert(
            ("doc-a".to_owned(), "raster".to_owned()),
            MeasuredMetric::Raster(Some(42.88)),
        );
        passing.insert(
            ("doc-b".to_owned(), "raster".to_owned()),
            MeasuredMetric::Raster(None),
        );
        passing.insert(
            ("doc-a".to_owned(), "text".to_owned()),
            MeasuredMetric::Text {
                char_pct: 91.13,
                word_pct: 100.0,
            },
        );
        let (ok_count, errs) = check_baseline(&floors, &passing);
        assert_eq!(ok_count, 3);
        assert!(errs.is_empty(), "unexpected errors: {errs:?}");

        // Failing run: PSNR drop, missing doc-b raster, text word drop.
        let mut regressed = BTreeMap::new();
        regressed.insert(
            ("doc-a".to_owned(), "raster".to_owned()),
            MeasuredMetric::Raster(Some(41.20)),
        );
        regressed.insert(
            ("doc-a".to_owned(), "text".to_owned()),
            MeasuredMetric::Text {
                char_pct: 91.00,
                word_pct: 95.00,
            },
        );
        let (ok_count, errs) = check_baseline(&floors, &regressed);
        assert_eq!(ok_count, 0);
        assert_eq!(errs.len(), 3, "expected 3 ratchet failures: {errs:?}");
    }

    #[test]
    fn classifies_pdfium_inter_oracle_assessments() {
        // Genuine visual gap: MuPDF and PDFium agree (>= 28 dB), RuPDF diverges (< 22 dB) from both.
        assert_eq!(
            classify_pdfium_assessment(PdfiumAssessmentInput {
                rupdf_pages: 1,
                mupdf_pages: 1,
                pdfium_pages: Some(1),
                psnr_rupdf_vs_mupdf: Some(Some(15.0)),
                psnr_rupdf_vs_pdfium: Some(Some(16.0)),
                psnr_mupdf_vs_pdfium: Some(Some(32.0)),
                word_rupdf_vs_mupdf: Some(98.0),
                word_rupdf_vs_pdfium: Some(97.0),
                word_mupdf_vs_pdfium: Some(99.0),
            }),
            "visual-gap"
        );

        // Normal inter-oracle font-hinting variance: MuPDF and PDFium also disagree (< 28 dB).
        assert_eq!(
            classify_pdfium_assessment(PdfiumAssessmentInput {
                rupdf_pages: 1,
                mupdf_pages: 1,
                pdfium_pages: Some(1),
                psnr_rupdf_vs_mupdf: Some(Some(20.0)),
                psnr_rupdf_vs_pdfium: Some(Some(19.5)),
                psnr_mupdf_vs_pdfium: Some(Some(21.0)),
                word_rupdf_vs_mupdf: Some(99.0),
                word_rupdf_vs_pdfium: Some(99.0),
                word_mupdf_vs_pdfium: Some(99.0),
            }),
            "oracle-variance"
        );

        // Genuine text gap: MuPDF & PDFium agree >= 85%, RuPDF < 65% against both.
        assert_eq!(
            classify_pdfium_assessment(PdfiumAssessmentInput {
                rupdf_pages: 1,
                mupdf_pages: 1,
                pdfium_pages: Some(1),
                psnr_rupdf_vs_mupdf: Some(Some(38.0)),
                psnr_rupdf_vs_pdfium: Some(Some(36.0)),
                psnr_mupdf_vs_pdfium: Some(Some(40.0)),
                word_rupdf_vs_mupdf: Some(40.0),
                word_rupdf_vs_pdfium: Some(42.0),
                word_mupdf_vs_pdfium: Some(96.0),
            }),
            "text-gap"
        );

        // Page count difference where both oracles agree.
        assert_eq!(
            classify_pdfium_assessment(PdfiumAssessmentInput {
                rupdf_pages: 2,
                mupdf_pages: 3,
                pdfium_pages: Some(3),
                psnr_rupdf_vs_mupdf: None,
                psnr_rupdf_vs_pdfium: None,
                psnr_mupdf_vs_pdfium: None,
                word_rupdf_vs_mupdf: None,
                word_rupdf_vs_pdfium: None,
                word_mupdf_vs_pdfium: None,
            }),
            "page-count-diff"
        );

        // Aligned PDF.
        assert_eq!(
            classify_pdfium_assessment(PdfiumAssessmentInput {
                rupdf_pages: 2,
                mupdf_pages: 2,
                pdfium_pages: Some(2),
                psnr_rupdf_vs_mupdf: Some(Some(42.0)),
                psnr_rupdf_vs_pdfium: Some(Some(35.0)),
                psnr_mupdf_vs_pdfium: Some(Some(36.0)),
                word_rupdf_vs_mupdf: Some(100.0),
                word_rupdf_vs_pdfium: Some(99.0),
                word_mupdf_vs_pdfium: Some(99.0),
            }),
            "aligned"
        );
    }

    #[test]
    fn classifies_qpdf_linearization_results() {
        assert!(
            classify_qpdf_linearization(Some(0), b"out.pdf: no linearization errors\n", "", false,)
                .is_ok()
        );
        assert!(
            classify_qpdf_linearization(
                Some(3),
                b"out.pdf: no linearization errors\n",
                "WARNING: out.pdf: minor inherited warning",
                true,
            )
            .is_ok()
        );
        assert!(
            classify_qpdf_linearization(
                Some(3),
                b"WARNING: out.pdf: page 0 hint table: object count mismatch (expected 26, got 18)\n",
                "",
                true,
            )
            .is_err()
        );
        assert!(
            classify_qpdf_linearization(
                Some(2),
                b"",
                "ERROR: out.pdf: file is not linearized",
                false
            )
            .is_err()
        );
    }
}
