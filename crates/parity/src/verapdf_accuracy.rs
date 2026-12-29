//! Scores `RuPDF`'s built-in PDF/A and PDF/UA validators against `veraPDF` corpus fixtures.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rupdf_pdf::syntax::{File, OpenOptions};
use rupdf_pdf::writer::{
    Conformance, ConformanceReport, ExtendedProfile, PdfALevel, PdfUaLevel, check_conformance,
    check_extended_conformance,
};

use crate::tsv;

const DEFAULT_DIR: &str = "parity/files/verapdf";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum TargetProfile {
    PdfA1a,
    PdfA1b,
    PdfA2a,
    PdfA2b,
    PdfA2u,
    PdfA3a,
    PdfA3b,
    PdfA3u,
    PdfA4,
    PdfA4e,
    PdfA4f,
    PdfUa1,
    PdfUa2,
}

impl TargetProfile {
    const fn label(self) -> &'static str {
        match self {
            Self::PdfA1a => "PDF/A-1a",
            Self::PdfA1b => "PDF/A-1b",
            Self::PdfA2a => "PDF/A-2a",
            Self::PdfA2b => "PDF/A-2b",
            Self::PdfA2u => "PDF/A-2u",
            Self::PdfA3a => "PDF/A-3a",
            Self::PdfA3b => "PDF/A-3b",
            Self::PdfA3u => "PDF/A-3u",
            Self::PdfA4 => "PDF/A-4",
            Self::PdfA4e => "PDF/A-4e",
            Self::PdfA4f => "PDF/A-4f",
            Self::PdfUa1 => "PDF/UA-1",
            Self::PdfUa2 => "PDF/UA-2",
        }
    }

    fn validate(self, file: &File) -> ConformanceReport {
        match self {
            Self::PdfA1a => check_conformance(file, Conformance::pdf_a(PdfALevel::A1a)),
            Self::PdfA1b => check_conformance(file, Conformance::pdf_a(PdfALevel::A1b)),
            Self::PdfA2a => check_conformance(file, Conformance::pdf_a(PdfALevel::A2a)),
            Self::PdfA2b => check_conformance(file, Conformance::pdf_a(PdfALevel::A2b)),
            Self::PdfA2u => check_conformance(file, Conformance::pdf_a(PdfALevel::A2u)),
            Self::PdfA3a => check_extended_conformance(file, ExtendedProfile::PdfA3a),
            Self::PdfA3b => check_conformance(file, Conformance::pdf_a(PdfALevel::A3b)),
            Self::PdfA3u => check_extended_conformance(file, ExtendedProfile::PdfA3u),
            Self::PdfA4 => check_conformance(file, Conformance::pdf_a(PdfALevel::A4)),
            Self::PdfA4e => check_conformance(file, Conformance::pdf_a(PdfALevel::A4e)),
            Self::PdfA4f => check_conformance(file, Conformance::pdf_a(PdfALevel::A4f)),
            Self::PdfUa1 => check_conformance(file, Conformance::pdf_ua(PdfUaLevel::Ua1)),
            Self::PdfUa2 => check_conformance(file, Conformance::pdf_ua(PdfUaLevel::Ua2)),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExpectedOutcome {
    Pass,
    Fail,
}

impl ExpectedOutcome {
    const fn label(self) -> &'static str {
        match self {
            Self::Pass => "pass",
            Self::Fail => "fail",
        }
    }
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct ConfusionCounts {
    /// Expected fail, `RuPDF` reported violation(s).
    tp: usize,
    /// Expected fail, `RuPDF` reported no issues (missed violation).
    fn_count: usize,
    /// Expected pass, `RuPDF` reported no issues.
    tn: usize,
    /// Expected pass, `RuPDF` reported violation(s) (false positive).
    fp: usize,
}

impl ConfusionCounts {
    fn record(&mut self, expected: ExpectedOutcome, actual_pass: bool) -> &'static str {
        match (expected, actual_pass) {
            (ExpectedOutcome::Fail, false) => {
                self.tp += 1;
                "TP"
            }
            (ExpectedOutcome::Fail, true) => {
                self.fn_count += 1;
                "FN"
            }
            (ExpectedOutcome::Pass, true) => {
                self.tn += 1;
                "TN"
            }
            (ExpectedOutcome::Pass, false) => {
                self.fp += 1;
                "FP"
            }
        }
    }

    fn total(self) -> usize {
        self.tp + self.fn_count + self.tn + self.fp
    }

    fn recall(self) -> Option<f64> {
        let positives = self.tp + self.fn_count;
        (positives > 0).then_some(self.tp as f64 / positives as f64)
    }

    fn precision(self) -> Option<f64> {
        let predicted = self.tp + self.fp;
        (predicted > 0).then_some(self.tp as f64 / predicted as f64)
    }

    fn fp_rate(self) -> Option<f64> {
        let negatives = self.tn + self.fp;
        (negatives > 0).then_some(self.fp as f64 / negatives as f64)
    }
}

const DEFAULT_MAX_MISMATCHES: usize = 50;

#[derive(Debug)]
struct Options {
    dir: PathBuf,
    out_dir: Option<PathBuf>,
    min_tp: Option<usize>,
    max_fp: Option<usize>,
    min_recall: Option<f64>,
    max_fp_rate: Option<f64>,
    max_mismatches: usize,
}

/// Runs `rupdf-parity verapdf-accuracy`.
pub(crate) fn run(root: &Path, args: &[&str]) -> Result<(), String> {
    let options = parse_args(root, args)?;
    let mut files = Vec::new();
    collect_pdfs(&options.dir, &mut files)?;
    files.sort();

    let mut per_profile: BTreeMap<TargetProfile, ConfusionCounts> = BTreeMap::new();
    let mut total = ConfusionCounts::default();
    let mut rows: Vec<[String; 8]> = Vec::new();
    let mut mismatches: Vec<String> = Vec::new();
    let mut fp_by_clause: BTreeMap<String, usize> = BTreeMap::new();

    for path in files {
        let Some(profile) = detect_profile(&path) else {
            continue;
        };
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(expected) = detect_expected(file_name) else {
            continue;
        };

        let rel = path
            .strip_prefix(&options.dir)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");

        let bytes =
            fs::read(&path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
        let (actual_pass, viol_count, first_clause, first_msg) =
            match File::open(Arc::from(bytes), &OpenOptions::default()) {
                Ok(file) => {
                    let report = profile.validate(&file);
                    let first = report.violations.first();
                    (
                        report.is_conformant(),
                        report.violations.len(),
                        first.map_or_else(String::new, |v| v.clause.to_owned()),
                        first.map_or_else(String::new, |v| sanitize_cell(&v.message)),
                    )
                }
                Err(err) => (
                    false,
                    1,
                    "parse-error".to_owned(),
                    sanitize_cell(&err.to_string()),
                ),
            };

        let verdict = total.record(expected, actual_pass);
        per_profile
            .entry(profile)
            .or_default()
            .record(expected, actual_pass);

        if verdict == "FP" {
            let key = format!("{} [{}]", profile.label(), first_clause);
            *fp_by_clause.entry(key).or_default() += 1;
        }
        if matches!(verdict, "FP" | "FN") {
            mismatches.push(format!(
                "  [{verdict}] {} ({}) expected={} actual={} violations={} {}",
                rel,
                profile.label(),
                expected.label(),
                if actual_pass { "pass" } else { "fail" },
                viol_count,
                if first_msg.is_empty() {
                    String::new()
                } else {
                    format!("[{first_clause}] {first_msg}")
                }
            ));
        }

        rows.push([
            rel,
            profile.label().to_owned(),
            expected.label().to_owned(),
            if actual_pass {
                "pass".to_owned()
            } else {
                "fail".to_owned()
            },
            verdict.to_owned(),
            viol_count.to_string(),
            first_clause,
            first_msg,
        ]);
    }

    if total.total() == 0 {
        return Err(format!(
            "no labeled veraPDF fixtures found under {}",
            options.dir.display()
        ));
    }

    println!("profile\tfiles\tTP\tFN\tTN\tFP\trecall\tprecision\tfp_rate");
    for (profile, counts) in &per_profile {
        println!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            profile.label(),
            counts.total(),
            counts.tp,
            counts.fn_count,
            counts.tn,
            counts.fp,
            format_rate(counts.recall()),
            format_rate(counts.precision()),
            format_rate(counts.fp_rate()),
        );
    }
    println!(
        "TOTAL\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
        total.total(),
        total.tp,
        total.fn_count,
        total.tn,
        total.fp,
        format_rate(total.recall()),
        format_rate(total.precision()),
        format_rate(total.fp_rate()),
    );

    if !fp_by_clause.is_empty() {
        let mut sorted: Vec<(&String, &usize)> = fp_by_clause.iter().collect();
        sorted.sort_by(|a, b| b.1.cmp(a.1).then_with(|| a.0.cmp(b.0)));
        println!("false positives by clause:");
        for (clause, count) in sorted.iter().take(15) {
            println!("  {count:>4}  {clause}");
        }
    }

    if !mismatches.is_empty() && options.max_mismatches > 0 {
        let shown = mismatches.len().min(options.max_mismatches);
        println!("mismatches (showing {shown} of {}):", mismatches.len());
        for line in mismatches.iter().take(shown) {
            println!("{line}");
        }
    }

    if let Some(out_dir) = &options.out_dir {
        fs::create_dir_all(out_dir)
            .map_err(|err| format!("cannot create {}: {err}", out_dir.display()))?;
        let out_path = out_dir.join("verapdf-accuracy.tsv");
        tsv::write(
            &out_path,
            [
                "file",
                "profile",
                "expected",
                "actual",
                "verdict",
                "violations",
                "first_clause",
                "first_message",
            ],
            rows,
        )?;
    }

    enforce_thresholds(total, &options)
}

fn enforce_thresholds(total: ConfusionCounts, options: &Options) -> Result<(), String> {
    if let Some(min_tp) = options.min_tp
        && total.tp < min_tp
    {
        return Err(format!(
            "veraPDF true positives {} is below threshold --min-tp {} (FN={})",
            total.tp, min_tp, total.fn_count
        ));
    }

    if let Some(max_fp) = options.max_fp
        && total.fp > max_fp
    {
        return Err(format!(
            "veraPDF false positives {} exceeds threshold --max-fp {} (TN={})",
            total.fp, max_fp, total.tn
        ));
    }

    if let Some(min_recall) = options.min_recall
        && let Some(recall) = total.recall()
        && recall + 1e-12 < min_recall
    {
        return Err(format!(
            "veraPDF recall {:.4} is below threshold --min-recall {:.4} (TP={}, FN={})",
            recall, min_recall, total.tp, total.fn_count
        ));
    }

    if let Some(max_fp) = options.max_fp_rate
        && let Some(fp_rate) = total.fp_rate()
        && fp_rate - 1e-12 > max_fp
    {
        return Err(format!(
            "veraPDF false-positive rate {:.4} exceeds threshold --max-fp-rate {:.4} (FP={}, TN={})",
            fp_rate, max_fp, total.fp, total.tn
        ));
    }

    Ok(())
}

fn parse_args(root: &Path, args: &[&str]) -> Result<Options, String> {
    let mut dir = root.join(DEFAULT_DIR);
    let mut out_dir = None;
    let mut min_tp = None;
    let mut max_fp = None;
    let mut min_recall = None;
    let mut max_fp_rate = None;
    let mut max_mismatches = DEFAULT_MAX_MISMATCHES;

    let mut i = 0;
    while let Some(&arg) = args.get(i) {
        match arg {
            "--dir" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected a path after --dir".to_owned())?;
                dir = resolve_path(root, raw);
                i += 2;
            }
            "--out-dir" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected a path after --out-dir".to_owned())?;
                out_dir = Some(resolve_path(root, raw));
                i += 2;
            }
            "--min-tp" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected an integer count after --min-tp".to_owned())?;
                min_tp = Some(parse_usize_flag(raw, "--min-tp")?);
                i += 2;
            }
            "--max-fp" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected an integer count after --max-fp".to_owned())?;
                max_fp = Some(parse_usize_flag(raw, "--max-fp")?);
                i += 2;
            }
            "--min-recall" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected a ratio in 0.0..=1.0 after --min-recall".to_owned())?;
                min_recall = Some(parse_ratio(raw, "--min-recall")?);
                i += 2;
            }
            "--max-fp-rate" => {
                let raw = args.get(i + 1).ok_or_else(|| {
                    "expected a ratio in 0.0..=1.0 after --max-fp-rate".to_owned()
                })?;
                max_fp_rate = Some(parse_ratio(raw, "--max-fp-rate")?);
                i += 2;
            }
            "--max-mismatches" => {
                let raw = args
                    .get(i + 1)
                    .ok_or_else(|| "expected an integer after --max-mismatches".to_owned())?;
                max_mismatches = parse_usize_flag(raw, "--max-mismatches")?;
                i += 2;
            }
            other => {
                if let Some(raw) = other.strip_prefix("--dir=") {
                    dir = resolve_path(root, raw);
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--out-dir=") {
                    out_dir = Some(resolve_path(root, raw));
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--min-tp=") {
                    min_tp = Some(parse_usize_flag(raw, "--min-tp")?);
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--max-fp=") {
                    max_fp = Some(parse_usize_flag(raw, "--max-fp")?);
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--min-recall=") {
                    min_recall = Some(parse_ratio(raw, "--min-recall")?);
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--max-fp-rate=") {
                    max_fp_rate = Some(parse_ratio(raw, "--max-fp-rate")?);
                    i += 1;
                } else if let Some(raw) = other.strip_prefix("--max-mismatches=") {
                    max_mismatches = parse_usize_flag(raw, "--max-mismatches")?;
                    i += 1;
                } else {
                    return Err(format!("unknown verapdf-accuracy option '{other}'"));
                }
            }
        }
    }

    Ok(Options {
        dir,
        out_dir,
        min_tp,
        max_fp,
        min_recall,
        max_fp_rate,
        max_mismatches,
    })
}

fn resolve_path(root: &Path, raw: &str) -> PathBuf {
    let candidate = PathBuf::from(raw);
    if candidate.is_absolute() {
        candidate
    } else {
        root.join(candidate)
    }
}

fn parse_usize_flag(raw: &str, flag: &str) -> Result<usize, String> {
    raw.parse::<usize>()
        .map_err(|_| format!("invalid integer value '{raw}' for {flag}"))
}

fn parse_ratio(raw: &str, flag: &str) -> Result<f64, String> {
    let value: f64 = raw
        .parse()
        .map_err(|_| format!("invalid floating-point value '{raw}' for {flag}"))?;
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(format!("{flag} must be between 0.0 and 1.0, got {raw}"));
    }
    Ok(value)
}

fn collect_pdfs(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(dir)
        .map_err(|err| format!("cannot read directory {}: {err}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|err| format!("cannot read entry in {}: {err}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_pdfs(&path, out)?;
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn detect_profile(path: &Path) -> Option<TargetProfile> {
    let normalized: String = path
        .to_string_lossy()
        .to_ascii_lowercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '/' || *c == '\\')
        .collect();

    // Check most-specific profile tokens first (e.g. pdfa4e/pdfa4f before pdfa4).
    const PATTERNS: [(&str, TargetProfile); 13] = [
        ("pdfa1a", TargetProfile::PdfA1a),
        ("pdfa1b", TargetProfile::PdfA1b),
        ("pdfa2a", TargetProfile::PdfA2a),
        ("pdfa2u", TargetProfile::PdfA2u),
        ("pdfa2b", TargetProfile::PdfA2b),
        ("pdfa3a", TargetProfile::PdfA3a),
        ("pdfa3u", TargetProfile::PdfA3u),
        ("pdfa3b", TargetProfile::PdfA3b),
        ("pdfa4e", TargetProfile::PdfA4e),
        ("pdfa4f", TargetProfile::PdfA4f),
        ("pdfa4", TargetProfile::PdfA4),
        ("pdfua1", TargetProfile::PdfUa1),
        ("pdfua2", TargetProfile::PdfUa2),
    ];

    for (needle, profile) in PATTERNS {
        if normalized.contains(needle) {
            return Some(profile);
        }
    }
    None
}

fn detect_expected(file_name: &str) -> Option<ExpectedOutcome> {
    let lower = file_name.to_ascii_lowercase();
    if lower.contains("-pass-")
        || lower.contains("-pass.")
        || lower.contains("_pass_")
        || lower.contains("_pass.")
    {
        Some(ExpectedOutcome::Pass)
    } else if lower.contains("-fail-")
        || lower.contains("-fail.")
        || lower.contains("_fail_")
        || lower.contains("_fail.")
    {
        Some(ExpectedOutcome::Fail)
    } else {
        None
    }
}

fn format_rate(rate: Option<f64>) -> String {
    rate.map_or_else(|| "-".to_owned(), |r| format!("{:.2}%", r * 100.0))
}

fn sanitize_cell(text: &str) -> String {
    text.replace(['\t', '\r', '\n'], " ").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_profiles_and_expected_outcomes_for_flat_and_nested_corpus_paths() {
        assert_eq!(
            detect_profile(Path::new(
                "parity/files/verapdf/pdfa1a-6-8-2-2-t01-pass-a.pdf"
            )),
            Some(TargetProfile::PdfA1a)
        );
        assert_eq!(
            detect_profile(Path::new(
                "parity/files/verapdf/pdfa4-6-1-12-t01-fail-a.pdf"
            )),
            Some(TargetProfile::PdfA4)
        );
        assert_eq!(
            detect_profile(Path::new("corpus/PDF_A-4e/6.9/veraPDF-test-pass-a.pdf")),
            Some(TargetProfile::PdfA4e)
        );
        assert_eq!(
            detect_profile(Path::new("corpus/PDF_UA-1/5/pdfua1-5-t01-pass-a.pdf")),
            Some(TargetProfile::PdfUa1)
        );
        assert_eq!(detect_profile(Path::new("random/doc.pdf")), None);

        assert_eq!(
            detect_expected("pdfa1b-6-1-10-t01-fail-c.pdf"),
            Some(ExpectedOutcome::Fail)
        );
        assert_eq!(
            detect_expected("pdfa3b-6-8-t02-pass-a.pdf"),
            Some(ExpectedOutcome::Pass)
        );
        assert_eq!(detect_expected("unlabeled.pdf"), None);
    }

    #[test]
    fn computes_confusion_matrix_rates() {
        let mut counts = ConfusionCounts::default();
        assert_eq!(counts.record(ExpectedOutcome::Fail, false), "TP");
        assert_eq!(counts.record(ExpectedOutcome::Fail, false), "TP");
        assert_eq!(counts.record(ExpectedOutcome::Fail, true), "FN");
        assert_eq!(counts.record(ExpectedOutcome::Pass, true), "TN");
        assert_eq!(counts.record(ExpectedOutcome::Pass, true), "TN");
        assert_eq!(counts.record(ExpectedOutcome::Pass, true), "TN");
        assert_eq!(counts.record(ExpectedOutcome::Pass, false), "FP");

        assert_eq!(counts.total(), 7);
        assert!((counts.recall().expect("recall") - (2.0 / 3.0)).abs() < 1e-9);
        assert!((counts.precision().expect("precision") - (2.0 / 3.0)).abs() < 1e-9);
        assert!((counts.fp_rate().expect("fp_rate") - 0.25).abs() < 1e-9);

        let opts = parse_args(
            Path::new("."),
            &[
                "--min-tp",
                "2",
                "--max-fp",
                "1",
                "--min-recall=0.6",
                "--max-fp-rate=0.3",
            ],
        )
        .expect("parses ratchet args");
        assert!(enforce_thresholds(counts, &opts).is_ok());

        let strict_tp = parse_args(Path::new("."), &["--min-tp", "3"]).expect("parses");
        assert!(enforce_thresholds(counts, &strict_tp).is_err());

        let strict_fp = parse_args(Path::new("."), &["--max-fp", "0"]).expect("parses");
        assert!(enforce_thresholds(counts, &strict_fp).is_err());
    }
}
