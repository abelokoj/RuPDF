//! Extended `RuPDF` document commands: `compare` and `validate`.

use std::fs;
use std::path::Path;

use rupdf::{
    CompareMode, CompareOptions, Conformance, Document, OpenOptions, PagePresence, PdfALevel,
    PdfUaLevel, TextChangeKind, compare_documents, validate_pdf_detailed,
};
use rupdf_codec::image::encode::png;
use rupdf_pdf::protect::{ExtendedPdfAProfile, PolicyRule, check_policy, fix_metadata_sync};
use rupdf_pdf::syntax::write::{WriteOptions, save};
use rupdf_pdf::writer::{ExtendedProfile, check_extended_conformance};
use serde_json::{Value, json};

use crate::args::{FlagSpec, LongFlag, ParsedArgs};
use crate::error::{CliError, CliResult, EXIT_CHECK_FAILED, EXIT_OK};
use crate::output_fmt::{RunIo, apply_parsed_resource_dirs, pixmap_to_image_data};
use crate::pages::parse_page_ranges;

const COMPARE_SHORT: &str = "m:r:p:";
const COMPARE_LONG: &[LongFlag] = &[
    LongFlag::value("mode"),
    LongFlag::value("dpi"),
    LongFlag::value("tolerance"),
    LongFlag::value("min-cluster"),
    LongFlag::value("shift"),
    LongFlag::value("diff-dir"),
    LongFlag::switch("keep-whitespace"),
    LongFlag::value("password"),
    LongFlag::value("password-right"),
    LongFlag::value("pages"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
];

const VALIDATE_SHORT: &str = "p:o:";
const VALIDATE_LONG: &[LongFlag] = &[
    LongFlag::value("pdfa"),
    LongFlag::value("pdfua"),
    LongFlag::value("level"),
    LongFlag::value("policy"),
    LongFlag::switch("fix-metadata"),
    LongFlag::value("output"),
    LongFlag::value("password"),
    LongFlag::value("font-dir"),
    LongFlag::value("cmap-dir"),
];

/// Runs `rupdf compare`. Returns exit code `0` if equal, `3` if differences are found.
pub(crate) fn run_compare(args: &[String], io: &mut RunIo<'_>) -> CliResult<u8> {
    let spec = FlagSpec {
        short: COMPARE_SHORT,
        long: COMPARE_LONG,
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help {
        writeln!(
            io.stdout,
            "Usage: {} compare [options] <left-file> <right-file> [pages...]\n\
             \n\
             Compare two documents by reading-order structured text and rendered pixels.\n\
             Exit codes: 0 = identical, 3 = differences found.\n\
             \n\
             Options:\n\
               -m / --mode <m>        both (default), text, visual\n\
               -r / --dpi <dpi>       Rasterization DPI (default 150)\n\
               --tolerance <0..255>   Max per-channel pixel diff treated as equal (default 16)\n\
               --min-cluster <N>      Min connected differing pixels (default 4)\n\
               --shift <0..4>         Max anti-aliasing pixel shift tolerance (default 1)\n\
               --diff-dir <dir>       Write diff-page-<N>.png images for differing pages\n\
               --keep-whitespace      Do not collapse whitespace runs in text comparison\n\
               -p / --password <pw>   Password for left (and right) document\n\
               --password-right <pw>  Separate password for right document\n\
               --pages <range>        Page range to compare\n\
               --json                 Emit JSON comparison report",
            io.program
        )?;
        return Ok(EXIT_OK);
    }

    if parsed.positionals().len() < 2 {
        return Err(CliError::usage(
            "compare requires two input documents (pass -h for help)",
        ));
    }

    let left_path = &parsed.positionals()[0];
    let right_path = &parsed.positionals()[1];
    let page_specs = &parsed.positionals()[2..];

    let left_pw = parsed.value('p').or_else(|| parsed.long_value("password"));
    let right_pw = parsed.long_value("password-right").or(left_pw);

    let mut left_open = OpenOptions::default();
    if let Some(pw) = left_pw {
        left_open = left_open.with_password(pw);
    }
    left_open = apply_parsed_resource_dirs(left_open, io, &parsed)?;
    let mut right_open = OpenOptions::default();
    if let Some(pw) = right_pw {
        right_open = right_open.with_password(pw);
    }
    right_open = apply_parsed_resource_dirs(right_open, io, &parsed)?;

    let left = Document::open_with(left_path, &left_open)?;
    let right = Document::open_with(right_path, &right_open)?;
    if left.needs_password() {
        return Err(CliError::runtime(format!(
            "left document {left_path:?} requires a password"
        )));
    }
    if right.needs_password() {
        return Err(CliError::runtime(format!(
            "right document {right_path:?} requires a password"
        )));
    }

    let mut opts = CompareOptions::default();
    if let Some(mode) = parsed.value('m').or_else(|| parsed.long_value("mode")) {
        opts.mode = match mode.to_ascii_lowercase().as_str() {
            "both" | "all" | "text+visual" => CompareMode::TextAndVisual,
            "text" | "text-only" => CompareMode::TextOnly,
            "visual" | "visual-only" | "pixel" | "pixels" => CompareMode::VisualOnly,
            _ => {
                return Err(CliError::usage(format!(
                    "invalid comparison mode {mode:?}; expected both, text, or visual"
                )));
            }
        };
    }
    if let Some(dpi) = parsed.value('r').or_else(|| parsed.long_value("dpi")) {
        opts.dpi = dpi
            .parse::<f32>()
            .ok()
            .filter(|v| v.is_finite() && *v >= 18.0)
            .ok_or_else(|| CliError::usage(format!("invalid DPI {dpi:?}")))?;
    }
    if let Some(tol) = parsed.long_value("tolerance") {
        opts.pixel_tolerance = tol
            .parse::<u8>()
            .map_err(|_| CliError::usage(format!("invalid --tolerance {tol:?} (0..255)")))?;
    }
    if let Some(cluster) = parsed.long_value("min-cluster") {
        opts.min_cluster_pixels = cluster
            .parse::<u32>()
            .map_err(|_| CliError::usage(format!("invalid --min-cluster {cluster:?}")))?;
    }
    if let Some(shift) = parsed.long_value("shift") {
        opts.shift_tolerance = shift
            .parse::<u8>()
            .map_err(|_| CliError::usage(format!("invalid --shift {shift:?}")))?;
    }
    if parsed.has_long("keep-whitespace") {
        opts.ignore_whitespace_runs = false;
    }

    let diff_dir = parsed.long_value("diff-dir");
    if diff_dir.is_some() {
        opts.generate_diff_images = true;
    }

    let left_pages = left.try_page_count(left.cancel_token())?;
    let right_pages = right.try_page_count(right.cancel_token())?;
    let max_pages = left_pages.max(right_pages);
    if !page_specs.is_empty() {
        opts.pages = Some(parse_page_ranges(page_specs, max_pages)?);
    } else if let Some(spec_str) = parsed.long_value("pages") {
        opts.pages = Some(parse_page_ranges(&[spec_str.to_owned()], max_pages)?);
    }

    let report = compare_documents(&left, &right, &opts)?;

    let mut saved_diffs: Vec<(usize, String)> = Vec::new();
    if let Some(dir) = diff_dir {
        let dir_path = Path::new(dir);
        fs::create_dir_all(dir_path)?;
        for entry in &report.pages {
            if let Some(visual) = &entry.visual
                && !visual.equal
                && let Some(pixmap) = &visual.diff_pixmap
            {
                let img = pixmap_to_image_data(pixmap)?;
                let encoded = png(&img)?;
                let out_path = dir_path.join(format!("diff-page-{}.png", entry.page + 1));
                fs::write(&out_path, encoded)?;
                saved_diffs.push((entry.page + 1, out_path.display().to_string()));
            }
        }
    }

    let equal = report.is_equal();
    let exit_code = if equal { EXIT_OK } else { EXIT_CHECK_FAILED };

    if json_mode {
        let pages_json: Vec<Value> = report
            .pages
            .iter()
            .map(|p| {
                let presence = match p.presence {
                    PagePresence::Both => "both",
                    PagePresence::OnlyLeft => "only-left",
                    PagePresence::OnlyRight => "only-right",
                };
                let text_json = p.text.as_ref().map(|t| {
                    let changes: Vec<Value> = t
                        .changes
                        .iter()
                        .map(|c| {
                            json!({
                                "kind": match c.kind {
                                    TextChangeKind::Added => "added",
                                    TextChangeKind::Removed => "removed",
                                },
                                "line_a": c.line_a,
                                "line_b": c.line_b,
                                "text": c.text,
                            })
                        })
                        .collect();
                    json!({
                        "equal": t.equal,
                        "lines_a": t.lines_a,
                        "lines_b": t.lines_b,
                        "added_lines": t.added_lines,
                        "removed_lines": t.removed_lines,
                        "changes": changes,
                    })
                });
                let visual_json = p.visual.as_ref().map(|v| {
                    let diff_file = saved_diffs
                        .iter()
                        .find(|(pg, _)| *pg == p.page + 1)
                        .map(|(_, path)| path.as_str());
                    json!({
                        "equal": v.equal,
                        "size_a": [v.size_a.0, v.size_a.1],
                        "size_b": [v.size_b.0, v.size_b.1],
                        "differing_pixels": v.differing_pixels,
                        "total_pixels": v.total_pixels,
                        "diff_ratio": v.diff_ratio,
                        "max_channel_diff": v.max_channel_diff,
                        "region_count": v.regions.len(),
                        "diff_image": diff_file,
                    })
                });
                json!({
                    "page": p.page + 1,
                    "equal": p.is_equal(),
                    "presence": presence,
                    "text": text_json,
                    "visual": visual_json,
                })
            })
            .collect();

        io.write_json(&json!({
            "command": "compare",
            "left": left_path,
            "right": right_path,
            "equal": equal,
            "page_count_left": report.page_count_a,
            "page_count_right": report.page_count_b,
            "differing_pages": report.differing_pages().iter().map(|p| p + 1).collect::<Vec<_>>(),
            "pages": pages_json,
        }))?;
    } else if equal {
        writeln!(
            io.stdout,
            "identical: {left_path} and {right_path} ({} pages)",
            report.page_count_a
        )?;
    } else {
        writeln!(
            io.stdout,
            "differences found between {left_path} ({} pages) and {right_path} ({} pages):",
            report.page_count_a, report.page_count_b
        )?;
        for entry in &report.pages {
            if entry.is_equal() {
                continue;
            }
            match entry.presence {
                PagePresence::OnlyLeft => {
                    writeln!(
                        io.stdout,
                        "  page {}: only in left document",
                        entry.page + 1
                    )?;
                }
                PagePresence::OnlyRight => {
                    writeln!(
                        io.stdout,
                        "  page {}: only in right document",
                        entry.page + 1
                    )?;
                }
                PagePresence::Both => {
                    writeln!(io.stdout, "  page {}:", entry.page + 1)?;
                    if let Some(t) = &entry.text
                        && !t.equal
                    {
                        writeln!(
                            io.stdout,
                            "    text: +{} / -{} lines",
                            t.added_lines, t.removed_lines
                        )?;
                        for change in t.changes.iter().take(10) {
                            let prefix = match change.kind {
                                TextChangeKind::Added => '+',
                                TextChangeKind::Removed => '-',
                            };
                            writeln!(io.stdout, "      {prefix} {}", change.text)?;
                        }
                    }
                    if let Some(v) = &entry.visual
                        && !v.equal
                    {
                        writeln!(
                            io.stdout,
                            "    visual: {} / {} pixels differ ({:.3}%, max channel diff {}, {} region(s))",
                            v.differing_pixels,
                            v.total_pixels,
                            v.diff_ratio * 100.0,
                            v.max_channel_diff,
                            v.regions.len()
                        )?;
                    }
                }
            }
        }
    }

    Ok(exit_code)
}

/// Runs `rupdf validate`. Returns exit code `0` if valid, `3` if violations are found.
pub(crate) fn run_validate(args: &[String], io: &mut RunIo<'_>) -> CliResult<u8> {
    let spec = FlagSpec {
        short: VALIDATE_SHORT,
        long: VALIDATE_LONG,
        stop_at_first_positional: false,
    };
    let parsed = ParsedArgs::parse(args, &spec)?;
    let json_mode = parsed.json || io.global_json;

    if parsed.help || parsed.positionals().is_empty() {
        writeln!(
            io.stdout,
            "Usage: {} validate [options] <file.pdf>\n\
             \n\
             Validate PDF structural syntax and optional PDF/A, PDF/UA, WTPDF, PDF/X, or policy conformance.\n\
             Exit codes: 0 = valid, 3 = violations found.\n\
             \n\
             Options:\n\
               --pdfa <level>   PDF/A profile: 1b, 1a, 2b, 2u, 2a, 3b, 3u, 3a, 4, 4e, 4f\n\
               --pdfua <level>  PDF/UA profile: 1, 2\n\
               --level <prof>   Extended profile: 1a, 2a, 3a, 3u, 4e, 4f, wtpdf, wtpdf-reuse, pdfx-1a, pdfx-3, pdfx-4\n\
               --policy <json>  JSON file listing declarative policy rules to evaluate\n\
               --fix-metadata   Synchronize /Info and XMP metadata (writes to -o <out.pdf>)\n\
               -o <out.pdf>     Output path when --fix-metadata is used\n\
               -p <password>    Password for encrypted PDF\n\
               --json           Emit JSON validation report",
            io.program
        )?;
        return Ok(EXIT_OK);
    }

    let input = &parsed.positionals()[0];
    let mut target = Conformance::default();
    let mut pdfa_extended: Option<ExtendedProfile> = None;
    if let Some(pdfa) = parsed.long_value("pdfa") {
        match pdfa.trim().to_ascii_lowercase().as_str() {
            "1b" | "pdf/a-1b" | "a-1b" | "pdfa-1b" => target.pdf_a = Some(PdfALevel::A1b),
            "1a" | "pdf/a-1a" | "a-1a" | "pdfa-1a" => target.pdf_a = Some(PdfALevel::A1a),
            "2b" | "pdf/a-2b" | "a-2b" | "pdfa-2b" => target.pdf_a = Some(PdfALevel::A2b),
            "2u" | "pdf/a-2u" | "a-2u" | "pdfa-2u" => target.pdf_a = Some(PdfALevel::A2u),
            "2a" | "pdf/a-2a" | "a-2a" | "pdfa-2a" => target.pdf_a = Some(PdfALevel::A2a),
            "3b" | "pdf/a-3b" | "a-3b" | "pdfa-3b" => target.pdf_a = Some(PdfALevel::A3b),
            "3u" | "pdf/a-3u" | "a-3u" | "pdfa-3u" => {
                pdfa_extended = Some(ExtendedProfile::PdfA3u);
            }
            "3a" | "pdf/a-3a" | "a-3a" | "pdfa-3a" => {
                pdfa_extended = Some(ExtendedProfile::PdfA3a);
            }
            "4" | "pdf/a-4" | "a-4" | "pdfa-4" => target.pdf_a = Some(PdfALevel::A4),
            "4e" | "pdf/a-4e" | "a-4e" | "pdfa-4e" => target.pdf_a = Some(PdfALevel::A4e),
            "4f" | "pdf/a-4f" | "a-4f" | "pdfa-4f" => target.pdf_a = Some(PdfALevel::A4f),
            _ => {
                return Err(CliError::usage(format!(
                    "unknown --pdfa profile {pdfa:?}; expected 1b, 1a, 2b, 2u, 2a, 3b, 3u, 3a, 4, 4e, or 4f"
                )));
            }
        }
    }
    if let Some(pdfua) = parsed.long_value("pdfua") {
        target.pdf_ua = Some(match pdfua.trim().to_ascii_lowercase().as_str() {
            "1" | "pdf/ua-1" | "ua-1" => PdfUaLevel::Ua1,
            "2" | "pdf/ua-2" | "ua-2" => PdfUaLevel::Ua2,
            _ => {
                return Err(CliError::usage(format!(
                    "unknown --pdfua profile {pdfua:?}; expected 1 or 2"
                )));
            }
        });
    }

    let extended_profile = parsed
        .long_value("level")
        .map(parse_extended_profile)
        .transpose()?;
    let mut extended_profiles: Vec<ExtendedProfile> = Vec::new();
    if let Some(profile) = pdfa_extended {
        extended_profiles.push(profile);
    }
    if let Some(profile) = extended_profile
        && !extended_profiles.contains(&profile)
    {
        extended_profiles.push(profile);
    }
    let policy_rules = parsed
        .long_value("policy")
        .map(load_policy_rules)
        .transpose()?;
    let do_fix_metadata = parsed.has_long("fix-metadata");

    let mut open_opts = OpenOptions::default();
    if let Some(pw) = parsed.value('p').or_else(|| parsed.long_value("password")) {
        open_opts = open_opts.with_password(pw);
    }
    open_opts = apply_parsed_resource_dirs(open_opts, io, &parsed)?;
    let mut doc = Document::open_with(input, &open_opts)?;
    if doc.needs_password() {
        return Err(CliError::runtime(format!(
            "document {input:?} requires a password (pass -p)"
        )));
    }

    let mut metadata_fixes: Vec<String> = Vec::new();
    let mut fixed_output: Option<String> = None;
    if do_fix_metadata {
        let Some(pdf) = doc.as_pdf() else {
            return Err(CliError::usage("--fix-metadata requires a PDF document"));
        };
        let (synced, fixes) = fix_metadata_sync(pdf.file());
        metadata_fixes = fixes;
        if let Some(out_path) = parsed.value('o').or_else(|| parsed.long_value("output")) {
            save(&synced, out_path, &WriteOptions::default())?;
            fixed_output = Some(out_path.to_owned());
        }
        doc = Document::from_pdf_file(synced, &open_opts);
    }

    let report = validate_pdf_detailed(&doc, target)?;
    let extended_reports = if extended_profiles.is_empty() {
        Vec::new()
    } else if let Some(pdf) = doc.as_pdf() {
        extended_profiles
            .iter()
            .map(|&profile| (profile, check_extended_conformance(pdf.file(), profile)))
            .collect()
    } else {
        return Err(CliError::usage(
            "PDF/A or --level conformance checks require a PDF document",
        ));
    };
    let policy_report = match (policy_rules.as_deref(), doc.as_pdf()) {
        (Some(rules), Some(pdf)) => Some(check_policy(pdf.file(), rules)),
        (Some(_), None) => {
            return Err(CliError::usage("--policy requires a PDF document"));
        }
        (None, _) => None,
    };

    let extended_valid = extended_reports.iter().all(|(_, rep)| rep.is_conformant());
    let policy_valid = policy_report.as_ref().is_none_or(|rep| rep.passed);
    let valid = report.is_valid() && extended_valid && policy_valid;
    let exit_code = if valid { EXIT_OK } else { EXIT_CHECK_FAILED };

    let display_profile_label = extended_profile
        .or(pdfa_extended)
        .map(|p| p.label().to_owned())
        .unwrap_or_else(|| report.conformance.conformance.to_string());

    if json_mode {
        let mut violations: Vec<Value> = report
            .conformance
            .violations
            .iter()
            .map(|v| {
                json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| format!("{} {} R", id.number, id.generation)),
                })
            })
            .collect();
        for (_, ext_rep) in &extended_reports {
            for v in &ext_rep.violations {
                violations.push(json!({
                    "standard": v.standard,
                    "clause": v.clause,
                    "message": v.message,
                    "object": v.object.map(|id| format!("{} {} R", id.number, id.generation)),
                }));
            }
        }
        let syntax_problems: Vec<Value> = report
            .syntax
            .problems
            .iter()
            .map(|p| {
                json!({
                    "message": p.message,
                    "object": p.object.map(|id| format!("{} {} R", id.number, id.generation)),
                    "is_fixed": p.is_fixed,
                })
            })
            .collect();
        let policy_json: Option<Value> = policy_report.as_ref().map(|rep| {
            let items: Vec<Value> = rep
                .findings
                .iter()
                .map(|f| {
                    json!({
                        "rule": format!("{:?}", f.rule),
                        "passed": f.passed,
                        "message": f.message,
                    })
                })
                .collect();
            json!({
                "passed": rep.passed,
                "findings": items,
            })
        });
        io.write_json(&json!({
            "command": "validate",
            "input": input,
            "valid": valid,
            "pdf_a": target
                .pdf_a
                .map(PdfALevel::label)
                .or_else(|| pdfa_extended.map(ExtendedProfile::label)),
            "pdf_ua": target.pdf_ua.map(PdfUaLevel::label),
            "level": extended_profile.map(ExtendedProfile::label),
            "violation_count": violations.len(),
            "syntax_problem_count": syntax_problems.len(),
            "violations": violations,
            "syntax_problems": syntax_problems,
            "policy": policy_json,
            "metadata_fixes": metadata_fixes,
            "output": fixed_output,
        }))?;
    } else if valid {
        writeln!(io.stdout, "valid: {input} ({display_profile_label})")?;
        if !metadata_fixes.is_empty() {
            writeln!(
                io.stdout,
                "Metadata fixes applied ({}):",
                metadata_fixes.len()
            )?;
            for fix in &metadata_fixes {
                writeln!(io.stdout, "  - {fix}")?;
            }
        }
    } else {
        let mut profile_violations: Vec<_> = report
            .conformance
            .violations
            .iter()
            .filter(|v| v.standard != "PDF" || report.syntax.problems.is_empty())
            .collect();
        for (_, ext_rep) in &extended_reports {
            profile_violations.extend(ext_rep.violations.iter());
        }
        writeln!(
            io.stdout,
            "invalid: {input} ({display_profile_label}) -- {} syntax issue(s), {} conformance violation(s)",
            report.syntax.problems.len(),
            profile_violations.len()
        )?;
        if !report.syntax.problems.is_empty() {
            writeln!(
                io.stdout,
                "Syntax issues ({}):",
                report.syntax.problems.len()
            )?;
            for problem in &report.syntax.problems {
                let status = if problem.is_fixed {
                    " [repairable]"
                } else {
                    ""
                };
                match problem.object {
                    Some(id) => writeln!(
                        io.stdout,
                        "  - object {} {} R: {}{status}",
                        id.number, id.generation, problem.message
                    )?,
                    None => writeln!(io.stdout, "  - {}{status}", problem.message)?,
                }
            }
        }
        if !profile_violations.is_empty() {
            writeln!(
                io.stdout,
                "Conformance violations ({}):",
                profile_violations.len()
            )?;
            for violation in profile_violations {
                match violation.object {
                    Some(id) => writeln!(
                        io.stdout,
                        "  - [{} ({})] {} (object {} {} R)",
                        violation.standard,
                        violation.clause,
                        violation.message,
                        id.number,
                        id.generation
                    )?,
                    None => writeln!(
                        io.stdout,
                        "  - [{} ({})] {}",
                        violation.standard, violation.clause, violation.message
                    )?,
                }
            }
        }
        if let Some(ref pol) = policy_report {
            let failed: Vec<_> = pol.findings.iter().filter(|f| !f.passed).collect();
            if !failed.is_empty() {
                writeln!(io.stdout, "Policy failures ({}):", failed.len())?;
                for finding in failed {
                    writeln!(io.stdout, "  - {}", finding.message)?;
                }
            }
        }
    }

    Ok(exit_code)
}

fn parse_extended_profile(raw: &str) -> CliResult<ExtendedProfile> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1a" | "pdfa-1a" | "pdf/a-1a" | "a-1a" => Ok(ExtendedProfile::PdfA1a),
        "2a" | "pdfa-2a" | "pdf/a-2a" | "a-2a" => Ok(ExtendedProfile::PdfA2a),
        "3a" | "pdfa-3a" | "pdf/a-3a" | "a-3a" => Ok(ExtendedProfile::PdfA3a),
        "3u" | "pdfa-3u" | "pdf/a-3u" | "a-3u" => Ok(ExtendedProfile::PdfA3u),
        "4e" | "pdfa-4e" | "pdf/a-4e" | "a-4e" => Ok(ExtendedProfile::PdfA4e),
        "4f" | "pdfa-4f" | "pdf/a-4f" | "a-4f" => Ok(ExtendedProfile::PdfA4f),
        "wtpdf" | "wtpdf-accessibility" | "wtpdf-1.0" => Ok(ExtendedProfile::WtpdfAccessibility),
        "wtpdf-reuse" => Ok(ExtendedProfile::WtpdfReuse),
        "pdfx-1a" | "pdf/x-1a" | "x1a" | "x-1a" => Ok(ExtendedProfile::PdfX1a),
        "pdfx-3" | "pdf/x-3" | "x3" | "x-3" => Ok(ExtendedProfile::PdfX3),
        "pdfx-4" | "pdf/x-4" | "x4" | "x-4" => Ok(ExtendedProfile::PdfX4),
        other => Err(CliError::usage(format!(
            "unknown --level profile {other:?}; expected 1a, 2a, 3a, 3u, 4e, 4f, wtpdf, wtpdf-reuse, pdfx-1a, pdfx-3, or pdfx-4"
        ))),
    }
}

fn load_policy_rules(path: &str) -> CliResult<Vec<PolicyRule>> {
    let raw = fs::read_to_string(path)
        .map_err(|err| CliError::runtime(format!("cannot read policy file {path:?}: {err}")))?;
    let val: Value = serde_json::from_str(&raw)?;
    let arr = if let Some(a) = val.as_array() {
        a
    } else if let Some(a) = val.get("rules").and_then(Value::as_array) {
        a
    } else {
        return Err(CliError::usage(
            "policy JSON must be an array of rule objects or {\"rules\": [...]}",
        ));
    };

    let mut rules = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(s) = item.as_str() {
            rules.push(parse_simple_policy_rule(s)?);
            continue;
        }
        let obj = item
            .as_object()
            .ok_or_else(|| CliError::usage("each policy rule must be a string or JSON object"))?;
        let rule_type = obj
            .get("rule")
            .or_else(|| obj.get("type"))
            .and_then(Value::as_str)
            .ok_or_else(|| CliError::usage("policy rule object requires string \"rule\" field"))?;
        let parsed_rule = match rule_type.trim().to_ascii_lowercase().as_str() {
            "require_pdfa" | "pdfa" => PolicyRule::RequirePdfA,
            "require_pdfa_profile" | "pdfa_profile" => {
                let level = obj
                    .get("profile")
                    .or_else(|| obj.get("level"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        CliError::usage("require_pdfa_profile requires string \"profile\"")
                    })?;
                PolicyRule::RequirePdfAProfile(parse_policy_pdfa_profile(level)?)
            }
            "forbid_encryption" | "no_encryption" => PolicyRule::ForbidEncryption,
            "forbid_javascript" | "forbid_js" | "no_js" => PolicyRule::ForbidJavaScript,
            "max_page_count" | "max_pages" => {
                let max = obj
                    .get("max")
                    .or_else(|| obj.get("limit"))
                    .and_then(Value::as_u64)
                    .ok_or_else(|| CliError::usage("max_page_count requires integer \"max\""))?;
                PolicyRule::MaxPageCount(max as usize)
            }
            "require_metadata_field" | "require_metadata" => {
                let field = obj.get("field").and_then(Value::as_str).ok_or_else(|| {
                    CliError::usage("require_metadata_field requires string \"field\"")
                })?;
                PolicyRule::RequireMetadataField(field.to_owned())
            }
            "require_tagged" | "tagged" => PolicyRule::RequireTagged,
            "forbid_unembedded_fonts" | "embed_fonts" => PolicyRule::ForbidUnembeddedFonts,
            "custom_info_match" => {
                let key = obj
                    .get("key")
                    .and_then(Value::as_str)
                    .ok_or_else(|| CliError::usage("custom_info_match requires string \"key\""))?;
                let expected = obj
                    .get("expected")
                    .or_else(|| obj.get("value"))
                    .and_then(Value::as_str)
                    .ok_or_else(|| {
                        CliError::usage("custom_info_match requires string \"expected\"")
                    })?;
                PolicyRule::CustomInfoMatch {
                    key: key.to_owned(),
                    expected_substring: expected.to_owned(),
                }
            }
            other => {
                return Err(CliError::usage(format!("unknown policy rule {other:?}")));
            }
        };
        rules.push(parsed_rule);
    }
    Ok(rules)
}

fn parse_simple_policy_rule(name: &str) -> CliResult<PolicyRule> {
    match name.trim().to_ascii_lowercase().as_str() {
        "require_pdfa" | "pdfa" => Ok(PolicyRule::RequirePdfA),
        "forbid_encryption" | "no_encryption" => Ok(PolicyRule::ForbidEncryption),
        "forbid_javascript" | "forbid_js" | "no_js" => Ok(PolicyRule::ForbidJavaScript),
        "require_tagged" | "tagged" => Ok(PolicyRule::RequireTagged),
        "forbid_unembedded_fonts" | "embed_fonts" => Ok(PolicyRule::ForbidUnembeddedFonts),
        other => Err(CliError::usage(format!(
            "unknown simple policy rule {other:?}"
        ))),
    }
}

fn parse_policy_pdfa_profile(raw: &str) -> CliResult<ExtendedPdfAProfile> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "1b" | "pdf/a-1b" => Ok(ExtendedPdfAProfile::A1b),
        "1a" | "pdf/a-1a" => Ok(ExtendedPdfAProfile::A1a),
        "2b" | "pdf/a-2b" => Ok(ExtendedPdfAProfile::A2b),
        "2u" | "pdf/a-2u" => Ok(ExtendedPdfAProfile::A2u),
        "2a" | "pdf/a-2a" => Ok(ExtendedPdfAProfile::A2a),
        "3b" | "pdf/a-3b" => Ok(ExtendedPdfAProfile::A3b),
        "3u" | "pdf/a-3u" => Ok(ExtendedPdfAProfile::A3u),
        "3a" | "pdf/a-3a" => Ok(ExtendedPdfAProfile::A3a),
        "4" | "pdf/a-4" => Ok(ExtendedPdfAProfile::A4),
        "4e" | "pdf/a-4e" => Ok(ExtendedPdfAProfile::A4e),
        "4f" | "pdf/a-4f" => Ok(ExtendedPdfAProfile::A4f),
        other => Err(CliError::usage(format!(
            "unknown PDF/A policy profile {other:?}"
        ))),
    }
}
