//! External-judge CI gates (Audit Sec 9.2 & Sec 9.3 Step 1):
//!
//! 1. `pdfua-writer-matrix`: converts 37 HTML/Markdown page elements with `rupdf convert --pdfua 1`
//!    and `--pdfua 2` and validates every output PDF with external `veraPDF`.
//! 2. `cff-subset-check` (`V-17`): runs `rupdf clean -S` on a custom-SID Turkish `Type1C` CFF PDF
//!    and judges visual + text preservation with external `mutool` and `pdftoppm`.
//! 3. `cmyk-500-check` (`V-18`): renders a 500-patch unprofiled `DeviceCMYK` grid PDF and measures
//!    `CIE76` colour difference of `RuPDF` against external `mutool` (and optional `PDFium`).

use std::collections::HashMap;
use std::env;
use std::fmt::{self, Write as _};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use rupdf_codec::encode_flate;

use crate::pnm;
use crate::program::{self, Pdfium};
use crate::tsv;

/// Minimal valid 2x2 solid blue PNG (69 bytes), base64-encoded for self-contained HTML fixtures.
const SAMPLE_PNG_BASE64: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGP4z8AARAwQCgAf7gP9i18U1AAAAABJRU5ErkJggg==";

/// Runs `rupdf-parity pdfua-writer-matrix`.
///
/// # Errors
///
/// Fails on invalid arguments, missing `rupdf`/`veraPDF` binaries, or when UA-1 / UA-2 pass
/// counts fall below `--min-ua1` / `--min-ua2`.
pub(crate) fn run_pdfua_writer_matrix(root: &Path, args: &[&str]) -> Result<(), String> {
    let opts = parse_pdfua_matrix_args(root, args)?;
    let rupdf_bin = resolve_rupdf_bin(root, opts.rupdf.as_deref())?;
    let verapdf_bin = resolve_verapdf_bin(opts.verapdf.as_deref());
    let Some(verapdf_bin) = verapdf_bin else {
        if opts.min_ua1 > 0 || opts.min_ua2 > 0 {
            return Err(
                "veraPDF binary not found (pass --verapdf BIN or set VERAPDF_BIN)".to_owned(),
            );
        }
        println!("pdfua-writer-matrix: veraPDF unavailable and thresholds are 0; skipping");
        return Ok(());
    };

    fs::create_dir_all(&opts.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", opts.out_dir.display()))?;
    let work_dir = opts.out_dir.join("pdfua-writer-matrix-work");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)
        .map_err(|err| format!("cannot create {}: {err}", work_dir.display()))?;

    let cases = build_37_pdfua_cases();
    let mut ua1_pdfs: Vec<(usize, PathBuf)> = Vec::new();
    let mut ua2_pdfs: Vec<(usize, PathBuf)> = Vec::new();
    let mut ua1_status: Vec<(&'static str, String)> = vec![("PENDING", String::new()); cases.len()];
    let mut ua2_status: Vec<(&'static str, String)> = vec![("PENDING", String::new()); cases.len()];

    for (idx, case) in cases.iter().enumerate() {
        let src_path = work_dir.join(case.filename);
        fs::write(&src_path, case.content.as_bytes())
            .map_err(|err| format!("cannot write {}: {err}", src_path.display()))?;

        for (level, out_list, status_vec) in [
            ("1", &mut ua1_pdfs, &mut ua1_status),
            ("2", &mut ua2_pdfs, &mut ua2_status),
        ] {
            let pdf_path = work_dir.join(format!("{}.ua{level}.pdf", case.id));
            let output = Command::new(&rupdf_bin)
                .args([
                    "convert",
                    "--pdfua",
                    level,
                    &src_path.to_string_lossy(),
                    "-o",
                    &pdf_path.to_string_lossy(),
                ])
                .stdin(Stdio::null())
                .output()
                .map_err(|err| format!("failed to run {}: {err}", rupdf_bin.display()))?;
            if output.status.success() && pdf_path.is_file() {
                out_list.push((idx, pdf_path));
            } else {
                // Verify refused conversion did not leave a partial/broken file behind (V-16).
                if pdf_path.exists() {
                    status_vec[idx] = (
                        "LEAKED_BROKEN_FILE",
                        format!(
                            "convert exited {:?} but left {}",
                            output.status.code(),
                            pdf_path.display()
                        ),
                    );
                } else {
                    let msg = join_nonempty_lines(&output.stderr, 3)
                        .or_else(|| join_nonempty_lines(&output.stdout, 3))
                        .unwrap_or_else(|| format!("exit {:?}", output.status.code()));
                    status_vec[idx] = ("CONVERT_REFUSED", msg);
                }
            }
        }
    }

    // Batch-validate all generated UA-1 and UA-2 PDFs in 2 fast JVM calls.
    validate_verapdf_batch(&verapdf_bin, "ua1", &ua1_pdfs, &mut ua1_status)?;
    validate_verapdf_batch(&verapdf_bin, "ua2", &ua2_pdfs, &mut ua2_status)?;

    let mut ua1_pass = 0usize;
    let mut ua2_pass = 0usize;
    let mut tsv_rows: Vec<[String; 5]> = Vec::with_capacity(cases.len());
    for (idx, case) in cases.iter().enumerate() {
        if ua1_status[idx].0 == "PASS" {
            ua1_pass += 1;
        }
        if ua2_status[idx].0 == "PASS" {
            ua2_pass += 1;
        }
        tsv_rows.push([
            case.id.to_owned(),
            ua1_status[idx].0.to_owned(),
            ua1_status[idx].1.clone(),
            ua2_status[idx].0.to_owned(),
            ua2_status[idx].1.clone(),
        ]);
    }

    let tsv_path = opts.out_dir.join("pdfua-writer-matrix.tsv");
    tsv::write(
        &tsv_path,
        [
            "case",
            "ua1_status",
            "ua1_detail",
            "ua2_status",
            "ua2_detail",
        ],
        tsv_rows,
    )?;

    let total = cases.len();
    println!(
        "pdfua-writer-matrix: PDF/UA-1 {ua1_pass}/{total} PASS, PDF/UA-2 {ua2_pass}/{total} PASS (report: {})",
        tsv_path.display()
    );
    for (idx, case) in cases.iter().enumerate() {
        if ua1_status[idx].0 != "PASS" || ua2_status[idx].0 != "PASS" {
            println!(
                "  {:<28} UA-1={:<16} ({}) | UA-2={:<16} ({})",
                case.id, ua1_status[idx].0, ua1_status[idx].1, ua2_status[idx].0, ua2_status[idx].1
            );
        }
    }

    if let Some(md_path) = &opts.summary_md {
        let mut md = String::new();
        let _ = writeln!(
            md,
            "### External veraPDF 37-Element PDF/UA Writer Matrix (V-06)\n"
        );
        let _ = writeln!(md, "| Standard | Passed | Total | Minimum Gate |");
        let _ = writeln!(md, "|---|---:|---:|---:|");
        let _ = writeln!(
            md,
            "| PDF/UA-1 (`ua1`) | **{ua1_pass}** | {total} | {} |",
            opts.min_ua1
        );
        let _ = writeln!(
            md,
            "| PDF/UA-2 (`ua2`) | **{ua2_pass}** | {total} | {} |",
            opts.min_ua2
        );
        let failures: Vec<_> = cases
            .iter()
            .enumerate()
            .filter(|(i, _)| ua1_status[*i].0 != "PASS" || ua2_status[*i].0 != "PASS")
            .collect();
        if !failures.is_empty() {
            let _ = writeln!(
                md,
                "\n<details><summary>Non-passing cases ({})</summary>\n",
                failures.len()
            );
            let _ = writeln!(md, "| Case | UA-1 | UA-2 |");
            let _ = writeln!(md, "|---|---|---|");
            for (i, case) in failures {
                let _ = writeln!(
                    md,
                    "| `{}` | `{}` {} | `{}` {} |",
                    case.id,
                    ua1_status[i].0,
                    sanitize_md(&ua1_status[i].1),
                    ua2_status[i].0,
                    sanitize_md(&ua2_status[i].1)
                );
            }
            let _ = writeln!(md, "\n</details>");
        }
        if let Some(parent) = md_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(md_path, md)
            .map_err(|err| format!("cannot write {}: {err}", md_path.display()))?;
    }

    let _ = fs::remove_dir_all(&work_dir);

    let leaked_count = ua1_status
        .iter()
        .chain(ua2_status.iter())
        .filter(|(s, _)| *s == "LEAKED_BROKEN_FILE")
        .count();
    if leaked_count > 0 {
        return Err(format!(
            "pdfua-writer-matrix failed: {leaked_count} refused conversion(s) left a broken PDF file on disk"
        ));
    }
    if ua1_pass < opts.min_ua1 {
        return Err(format!(
            "pdfua-writer-matrix failed: PDF/UA-1 passed {ua1_pass}/{total} < --min-ua1 {}",
            opts.min_ua1
        ));
    }
    if ua2_pass < opts.min_ua2 {
        return Err(format!(
            "pdfua-writer-matrix failed: PDF/UA-2 passed {ua2_pass}/{total} < --min-ua2 {}",
            opts.min_ua2
        ));
    }
    Ok(())
}

/// Runs `rupdf-parity cff-subset-check` (`V-17`).
///
/// # Errors
///
/// Fails if `rupdf` or `mutool` is unavailable, if `clean -S` fails, if rendered pixels diverge
/// beyond `--max-diff-pct`, or if Turkish custom-SID glyphs vanish in external text extraction.
pub(crate) fn run_cff_subset_check(root: &Path, args: &[&str]) -> Result<(), String> {
    let opts = parse_cff_subset_args(root, args)?;
    let rupdf_bin = resolve_rupdf_bin(root, opts.rupdf.as_deref())?;
    let mutool_bin = resolve_mutool_bin(opts.mutool.as_deref())?;
    let pdftoppm_bin = resolve_optional_bin(opts.pdftoppm.as_deref(), "PDFTOPPM_BIN", "pdftoppm");

    fs::create_dir_all(&opts.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", opts.out_dir.display()))?;
    let work_dir = opts.out_dir.join("cff-subset-check-work");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)
        .map_err(|err| format!("cannot create {}: {err}", work_dir.display()))?;

    let input_pdf = work_dir.join("turkish-custom-sid-cff.pdf");
    let subset_pdf = work_dir.join("turkish-custom-sid-cff.subset.pdf");
    fs::write(&input_pdf, build_turkish_custom_sid_cff_pdf())
        .map_err(|err| format!("cannot write {}: {err}", input_pdf.display()))?;

    let clean_out = Command::new(&rupdf_bin)
        .args([
            "clean",
            "-S",
            &input_pdf.to_string_lossy(),
            &subset_pdf.to_string_lossy(),
        ])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("failed to run {}: {err}", rupdf_bin.display()))?;
    if !clean_out.status.success() {
        return Err(format!(
            "rupdf clean -S failed ({:?}): {}",
            clean_out.status.code(),
            String::from_utf8_lossy(&clean_out.stderr)
        ));
    }

    // 1. External MuPDF pixel comparison (before vs after `clean -S`).
    let dpi_s = opts.dpi.to_string();
    let mu_orig_ppm = work_dir.join("mutool-orig.ppm");
    let mu_sub_ppm = work_dir.join("mutool-sub.ppm");
    run_checked(
        &mutool_bin,
        &[
            "draw",
            "-q",
            "-r",
            &dpi_s,
            "-F",
            "ppm",
            "-o",
            &mu_orig_ppm.to_string_lossy(),
            &input_pdf.to_string_lossy(),
            "1",
        ],
        "mutool draw original",
    )?;
    run_checked(
        &mutool_bin,
        &[
            "draw",
            "-q",
            "-r",
            &dpi_s,
            "-F",
            "ppm",
            "-o",
            &mu_sub_ppm.to_string_lossy(),
            &subset_pdf.to_string_lossy(),
            "1",
        ],
        "mutool draw subset",
    )?;
    let (mu_diff_pct, mu_ink_orig, mu_ink_sub) = compare_ppm_pair(&mu_orig_ppm, &mu_sub_ppm)?;
    if mu_ink_orig == 0 {
        return Err(
            "cff-subset-check internal error: original CFF PDF drew 0 ink pixels".to_owned(),
        );
    }
    println!(
        "cff-subset-check (mutool @ {} DPI): diff={mu_diff_pct:.4}% (ink pixels orig={mu_ink_orig}, subset={mu_ink_sub})",
        opts.dpi
    );
    if mu_diff_pct > opts.max_diff_pct {
        return Err(format!(
            "cff-subset-check failed (V-17): mutool pixel diff {mu_diff_pct:.4}% exceeds --max-diff-pct {:.4}% (ink orig={mu_ink_orig}, subset={mu_ink_sub})",
            opts.max_diff_pct
        ));
    }

    // 2. External MuPDF text extraction verification for Turkish characters.
    let mu_txt_path = work_dir.join("mutool-sub.txt");
    run_checked(
        &mutool_bin,
        &[
            "draw",
            "-q",
            "-F",
            "txt",
            "-o",
            &mu_txt_path.to_string_lossy(),
            &subset_pdf.to_string_lossy(),
            "1",
        ],
        "mutool text subset",
    )?;
    let mu_text = fs::read_to_string(&mu_txt_path)
        .map_err(|err| format!("cannot read {}: {err}", mu_txt_path.display()))?;
    for expected in ["program\u{0131}", "de\u{011F}ildir", "\u{015F}", "\u{0130}"] {
        if !mu_text.contains(expected) {
            return Err(format!(
                "cff-subset-check failed (V-17): mutool text missing {expected:?} in {mu_text:?}"
            ));
        }
    }

    // 3. External Poppler (`pdftoppm`) pixel comparison when available.
    if let Some(ppm_bin) = pdftoppm_bin {
        let pop_orig_prefix = work_dir.join("poppler-orig");
        let pop_sub_prefix = work_dir.join("poppler-sub");
        run_checked(
            &ppm_bin,
            &[
                "-r",
                &dpi_s,
                "-f",
                "1",
                "-l",
                "1",
                "-ppm",
                &input_pdf.to_string_lossy(),
                &pop_orig_prefix.to_string_lossy(),
            ],
            "pdftoppm original",
        )?;
        run_checked(
            &ppm_bin,
            &[
                "-r",
                &dpi_s,
                "-f",
                "1",
                "-l",
                "1",
                "-ppm",
                &subset_pdf.to_string_lossy(),
                &pop_sub_prefix.to_string_lossy(),
            ],
            "pdftoppm subset",
        )?;
        let pop_orig_ppm = find_single_ppm(&work_dir, "poppler-orig-")?;
        let pop_sub_ppm = find_single_ppm(&work_dir, "poppler-sub-")?;
        let (pop_diff_pct, pop_ink_orig, pop_ink_sub) =
            compare_ppm_pair(&pop_orig_ppm, &pop_sub_ppm)?;
        println!(
            "cff-subset-check (pdftoppm @ {} DPI): diff={pop_diff_pct:.4}% (ink pixels orig={pop_ink_orig}, subset={pop_ink_sub})",
            opts.dpi
        );
        if pop_diff_pct > opts.max_diff_pct {
            return Err(format!(
                "cff-subset-check failed (V-17): pdftoppm pixel diff {pop_diff_pct:.4}% exceeds --max-diff-pct {:.4}%",
                opts.max_diff_pct
            ));
        }
    }

    let _ = fs::remove_dir_all(&work_dir);
    Ok(())
}

/// Runs `rupdf-parity cmyk-500-check` (`V-18`).
///
/// # Errors
///
/// Fails if `rupdf` or `mutool` is unavailable, rendering fails, or overall / K=100% mean `CIE76`
/// exceeds `--max-mean-de` / `--max-k100-de`.
pub(crate) fn run_cmyk_500_check(root: &Path, args: &[&str]) -> Result<(), String> {
    let opts = parse_cmyk_500_args(root, args)?;
    let rupdf_bin = resolve_rupdf_bin(root, opts.rupdf.as_deref())?;
    let mutool_bin = resolve_mutool_bin(opts.mutool.as_deref())?;
    let pdfium_bin = opts
        .pdfium
        .clone()
        .filter(|p| !p.as_os_str().is_empty() && p.is_file())
        .or_else(|| program::detect_pdfium_binary().map(|(p, _)| p));

    fs::create_dir_all(&opts.out_dir)
        .map_err(|err| format!("cannot create {}: {err}", opts.out_dir.display()))?;
    let work_dir = opts.out_dir.join("cmyk-500-check-work");
    let _ = fs::remove_dir_all(&work_dir);
    fs::create_dir_all(&work_dir)
        .map_err(|err| format!("cannot create {}: {err}", work_dir.display()))?;

    let (pdf_bytes, patches) = build_cmyk_500_pdf();
    let pdf_path = work_dir.join("cmyk-500.pdf");
    fs::write(&pdf_path, pdf_bytes)
        .map_err(|err| format!("cannot write {}: {err}", pdf_path.display()))?;

    let rupdf_ppm = work_dir.join("rupdf.ppm");
    let mutool_ppm = work_dir.join("mutool.ppm");
    run_checked(
        &rupdf_bin,
        &[
            "draw",
            "-q",
            "-r",
            "72",
            "-F",
            "ppm",
            "-o",
            &rupdf_ppm.to_string_lossy(),
            &pdf_path.to_string_lossy(),
            "1",
        ],
        "rupdf draw cmyk-500",
    )?;
    run_checked(
        &mutool_bin,
        &[
            "draw",
            "-q",
            "-r",
            "72",
            "-F",
            "ppm",
            "-o",
            &mutool_ppm.to_string_lossy(),
            &pdf_path.to_string_lossy(),
            "1",
        ],
        "mutool draw cmyk-500",
    )?;

    let rupdf_img = read_first_ppm(&rupdf_ppm)?;
    let mutool_img = read_first_ppm(&mutool_ppm)?;
    let pdfium_img = if let Some(bin) = pdfium_bin {
        let pdir = work_dir.join("pdfium");
        fs::create_dir_all(&pdir)
            .map_err(|err| format!("cannot create {}: {err}", pdir.display()))?;
        let p_args = Pdfium::draw_args(
            &pdf_path.to_string_lossy(),
            72,
            1,
            &pdir.to_string_lossy(),
            None,
        );
        let p_arg_refs: Vec<&str> = p_args.iter().map(String::as_str).collect();
        match run_checked(&bin, &p_arg_refs, "pdfium draw cmyk-500") {
            Ok(()) => find_first_ppm_in_dir(&pdir).and_then(|p| read_first_ppm(&p).ok()),
            Err(err) => {
                eprintln!("cmyk-500-check: optional pdfium failed ({err}); using mutool reference");
                None
            }
        }
    } else {
        None
    };

    let rupdf_rgb = rupdf_img.to_rgb();
    let mutool_rgb = mutool_img.to_rgb();
    let pdfium_rgb = pdfium_img.as_ref().map(pnm::Image::to_rgb);

    let mut bucket_sum = [0.0_f64; 4];
    let mut bucket_cnt = [0usize; 4];
    let mut max_de = 0.0_f64;
    let mut tsv_rows: Vec<[String; 8]> = Vec::with_capacity(patches.len());

    for patch in &patches {
        let ru = sample_patch_rgb(
            &rupdf_rgb,
            rupdf_img.width,
            rupdf_img.height,
            patch.cx,
            patch.cy,
        );
        let mu = sample_patch_rgb(
            &mutool_rgb,
            mutool_img.width,
            mutool_img.height,
            patch.cx,
            patch.cy,
        );
        let ref_rgb = match (&pdfium_img, &pdfium_rgb) {
            (Some(pimg), Some(prgb)) => {
                let pf = sample_patch_rgb(prgb, pimg.width, pimg.height, patch.cx, patch.cy);
                [
                    u8::midpoint(mu[0], pf[0]),
                    u8::midpoint(mu[1], pf[1]),
                    u8::midpoint(mu[2], pf[2]),
                ]
            }
            _ => mu,
        };
        let de = cie76_srgb(ru, ref_rgb);
        bucket_sum[patch.k_bucket] += de;
        bucket_cnt[patch.k_bucket] += 1;
        if de > max_de {
            max_de = de;
        }
        tsv_rows.push([
            format!("{:.2}", patch.c),
            format!("{:.2}", patch.m),
            format!("{:.2}", patch.y),
            format!("{:.2}", patch.k),
            format!("{},{},{}", ru[0], ru[1], ru[2]),
            format!("{},{},{}", ref_rgb[0], ref_rgb[1], ref_rgb[2]),
            format!("{de:.3}"),
            format!("{}%", [0, 25, 50, 100][patch.k_bucket]),
        ]);
    }

    let k_means: [f64; 4] = std::array::from_fn(|i| {
        if bucket_cnt[i] == 0 {
            0.0
        } else {
            bucket_sum[i] / (bucket_cnt[i] as f64)
        }
    });
    let total_sum: f64 = bucket_sum.iter().sum();
    let total_cnt: usize = bucket_cnt.iter().sum();
    let overall_mean = if total_cnt == 0 {
        0.0
    } else {
        total_sum / (total_cnt as f64)
    };
    let ref_label = if pdfium_img.is_some() {
        "MuPDF + PDFium"
    } else {
        "MuPDF"
    };

    let tsv_path = opts.out_dir.join("cmyk-500.tsv");
    tsv::write(
        &tsv_path,
        [
            "c",
            "m",
            "y",
            "k",
            "rupdf_rgb",
            "ref_rgb",
            "cie76",
            "k_bucket",
        ],
        tsv_rows,
    )?;

    println!(
        "cmyk-500-check (vs {ref_label}, 500 patches): overall={overall_mean:.3} (K0={:.3}, K25={:.3}, K50={:.3}, K100={:.3}, max={max_de:.3})",
        k_means[0], k_means[1], k_means[2], k_means[3]
    );

    if let Some(md_path) = &opts.summary_md {
        let mut md = String::new();
        let _ = writeln!(
            md,
            "### External 500-Patch DeviceCMYK CIE76 Gate (V-18, vs {ref_label})\n"
        );
        let _ = writeln!(md, "| Slice | Mean CIE76 | Limit |");
        let _ = writeln!(md, "|---|---:|---:|");
        let _ = writeln!(md, "| K = 0% (125 patches) | {:.3} | - |", k_means[0]);
        let _ = writeln!(md, "| K = 25% (125 patches) | {:.3} | - |", k_means[1]);
        let _ = writeln!(md, "| K = 50% (125 patches) | {:.3} | - |", k_means[2]);
        let _ = writeln!(
            md,
            "| K = 100% (125 patches) | **{:.3}** | {:.2} |",
            k_means[3], opts.max_k100_de
        );
        let _ = writeln!(
            md,
            "| **All 500 patches** | **{overall_mean:.3}** (max {max_de:.3}) | {:.2} |",
            opts.max_mean_de
        );
        if let Some(parent) = md_path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(md_path, md)
            .map_err(|err| format!("cannot write {}: {err}", md_path.display()))?;
    }

    let _ = fs::remove_dir_all(&work_dir);

    if overall_mean > opts.max_mean_de {
        return Err(format!(
            "cmyk-500-check failed (V-18): overall mean CIE76 {overall_mean:.3} exceeds --max-mean-de {:.2}",
            opts.max_mean_de
        ));
    }
    if k_means[3] > opts.max_k100_de {
        return Err(format!(
            "cmyk-500-check failed (V-18): K=100% mean CIE76 {:.3} exceeds --max-k100-de {:.2}",
            k_means[3], opts.max_k100_de
        ));
    }
    Ok(())
}

// ============================================================================
// Argument parsing & binary resolution helpers
// ============================================================================

struct PdfUaMatrixOptions {
    out_dir: PathBuf,
    rupdf: Option<PathBuf>,
    verapdf: Option<PathBuf>,
    min_ua1: usize,
    min_ua2: usize,
    summary_md: Option<PathBuf>,
}

fn parse_pdfua_matrix_args(root: &Path, args: &[&str]) -> Result<PdfUaMatrixOptions, String> {
    let mut out_dir = root.join("target/parity");
    let mut rupdf = None;
    let mut verapdf = None;
    let mut min_ua1 = 0usize;
    let mut min_ua2 = 0usize;
    let mut summary_md = None;
    let mut i = 0;
    while let Some(&arg) = args.get(i) {
        if let Some(v) = arg.strip_prefix("--out-dir=") {
            out_dir = resolve_rel(root, v);
            i += 1;
        } else if arg == "--out-dir" {
            let v = next_val(args, i, "--out-dir")?;
            out_dir = resolve_rel(root, v);
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--rupdf=") {
            rupdf = Some(resolve_rel(root, v));
            i += 1;
        } else if arg == "--rupdf" {
            let v = next_val(args, i, "--rupdf")?;
            rupdf = Some(resolve_rel(root, v));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--verapdf=") {
            verapdf = Some(PathBuf::from(v));
            i += 1;
        } else if arg == "--verapdf" {
            let v = next_val(args, i, "--verapdf")?;
            verapdf = Some(PathBuf::from(v));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--min-ua1=") {
            min_ua1 = parse_usize(v, "--min-ua1")?;
            i += 1;
        } else if arg == "--min-ua1" {
            let v = next_val(args, i, "--min-ua1")?;
            min_ua1 = parse_usize(v, "--min-ua1")?;
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--min-ua2=") {
            min_ua2 = parse_usize(v, "--min-ua2")?;
            i += 1;
        } else if arg == "--min-ua2" {
            let v = next_val(args, i, "--min-ua2")?;
            min_ua2 = parse_usize(v, "--min-ua2")?;
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--summary-md=") {
            summary_md = Some(resolve_rel(root, v));
            i += 1;
        } else if arg == "--summary-md" {
            let v = next_val(args, i, "--summary-md")?;
            summary_md = Some(resolve_rel(root, v));
            i += 2;
        } else {
            return Err(format!("unknown pdfua-writer-matrix option '{arg}'"));
        }
    }
    Ok(PdfUaMatrixOptions {
        out_dir,
        rupdf,
        verapdf,
        min_ua1,
        min_ua2,
        summary_md,
    })
}

struct CffSubsetOptions {
    out_dir: PathBuf,
    rupdf: Option<PathBuf>,
    mutool: Option<PathBuf>,
    pdftoppm: Option<PathBuf>,
    dpi: u32,
    max_diff_pct: f64,
}

fn parse_cff_subset_args(root: &Path, args: &[&str]) -> Result<CffSubsetOptions, String> {
    let mut out_dir = root.join("target/parity");
    let mut rupdf = None;
    let mut mutool = None;
    let mut pdftoppm = None;
    let mut dpi = 150_u32;
    let mut max_diff_pct = 0.1_f64;
    let mut i = 0;
    while let Some(&arg) = args.get(i) {
        if let Some(v) = arg.strip_prefix("--out-dir=") {
            out_dir = resolve_rel(root, v);
            i += 1;
        } else if arg == "--out-dir" {
            out_dir = resolve_rel(root, next_val(args, i, "--out-dir")?);
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--rupdf=") {
            rupdf = Some(resolve_rel(root, v));
            i += 1;
        } else if arg == "--rupdf" {
            rupdf = Some(resolve_rel(root, next_val(args, i, "--rupdf")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--mutool=") {
            mutool = Some(PathBuf::from(v));
            i += 1;
        } else if arg == "--mutool" {
            mutool = Some(PathBuf::from(next_val(args, i, "--mutool")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--pdftoppm=") {
            pdftoppm = Some(PathBuf::from(v));
            i += 1;
        } else if arg == "--pdftoppm" {
            pdftoppm = Some(PathBuf::from(next_val(args, i, "--pdftoppm")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--dpi=") {
            dpi = parse_u32(v, "--dpi")?;
            i += 1;
        } else if arg == "--dpi" {
            dpi = parse_u32(next_val(args, i, "--dpi")?, "--dpi")?;
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--max-diff-pct=") {
            max_diff_pct = parse_nonneg_f64(v, "--max-diff-pct")?;
            i += 1;
        } else if arg == "--max-diff-pct" {
            max_diff_pct =
                parse_nonneg_f64(next_val(args, i, "--max-diff-pct")?, "--max-diff-pct")?;
            i += 2;
        } else {
            return Err(format!("unknown cff-subset-check option '{arg}'"));
        }
    }
    Ok(CffSubsetOptions {
        out_dir,
        rupdf,
        mutool,
        pdftoppm,
        dpi,
        max_diff_pct,
    })
}

struct Cmyk500Options {
    out_dir: PathBuf,
    rupdf: Option<PathBuf>,
    mutool: Option<PathBuf>,
    pdfium: Option<PathBuf>,
    max_mean_de: f64,
    max_k100_de: f64,
    summary_md: Option<PathBuf>,
}

fn parse_cmyk_500_args(root: &Path, args: &[&str]) -> Result<Cmyk500Options, String> {
    let mut out_dir = root.join("target/parity");
    let mut rupdf = None;
    let mut mutool = None;
    let mut pdfium = None;
    let mut max_mean_de = 2.0_f64;
    let mut max_k100_de = 3.0_f64;
    let mut summary_md = None;
    let mut i = 0;
    while let Some(&arg) = args.get(i) {
        if let Some(v) = arg.strip_prefix("--out-dir=") {
            out_dir = resolve_rel(root, v);
            i += 1;
        } else if arg == "--out-dir" {
            out_dir = resolve_rel(root, next_val(args, i, "--out-dir")?);
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--rupdf=") {
            rupdf = Some(resolve_rel(root, v));
            i += 1;
        } else if arg == "--rupdf" {
            rupdf = Some(resolve_rel(root, next_val(args, i, "--rupdf")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--mutool=") {
            mutool = Some(PathBuf::from(v));
            i += 1;
        } else if arg == "--mutool" {
            mutool = Some(PathBuf::from(next_val(args, i, "--mutool")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--pdfium=") {
            pdfium = Some(PathBuf::from(v));
            i += 1;
        } else if arg == "--pdfium" {
            pdfium = Some(PathBuf::from(next_val(args, i, "--pdfium")?));
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--max-mean-de=") {
            max_mean_de = parse_nonneg_f64(v, "--max-mean-de")?;
            i += 1;
        } else if arg == "--max-mean-de" {
            max_mean_de = parse_nonneg_f64(next_val(args, i, "--max-mean-de")?, "--max-mean-de")?;
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--max-k100-de=") {
            max_k100_de = parse_nonneg_f64(v, "--max-k100-de")?;
            i += 1;
        } else if arg == "--max-k100-de" {
            max_k100_de = parse_nonneg_f64(next_val(args, i, "--max-k100-de")?, "--max-k100-de")?;
            i += 2;
        } else if let Some(v) = arg.strip_prefix("--summary-md=") {
            summary_md = Some(resolve_rel(root, v));
            i += 1;
        } else if arg == "--summary-md" {
            summary_md = Some(resolve_rel(root, next_val(args, i, "--summary-md")?));
            i += 2;
        } else {
            return Err(format!("unknown cmyk-500-check option '{arg}'"));
        }
    }
    Ok(Cmyk500Options {
        out_dir,
        rupdf,
        mutool,
        pdfium,
        max_mean_de,
        max_k100_de,
        summary_md,
    })
}

fn next_val<'a>(args: &[&'a str], i: usize, flag: &str) -> Result<&'a str, String> {
    args.get(i + 1)
        .copied()
        .ok_or_else(|| format!("expected value after {flag}"))
}

fn resolve_rel(root: &Path, raw: &str) -> PathBuf {
    let p = PathBuf::from(raw);
    if p.is_absolute() { p } else { root.join(p) }
}

fn parse_usize(raw: &str, flag: &str) -> Result<usize, String> {
    raw.parse::<usize>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))
}

fn parse_u32(raw: &str, flag: &str) -> Result<u32, String> {
    let val = raw
        .parse::<u32>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))?;
    if val == 0 {
        return Err(format!("{flag} must be positive"));
    }
    Ok(val)
}

fn parse_nonneg_f64(raw: &str, flag: &str) -> Result<f64, String> {
    let val = raw
        .parse::<f64>()
        .map_err(|_| format!("invalid {flag} value '{raw}'"))?;
    if !val.is_finite() || val < 0.0 {
        return Err(format!("{flag} must be a non-negative finite number"));
    }
    Ok(val)
}

fn resolve_rupdf_bin(root: &Path, explicit: Option<&Path>) -> Result<PathBuf, String> {
    if let Some(p) = explicit {
        return Ok(p.to_path_buf());
    }
    if let Ok(env_bin) = env::var("RUPDF_BIN")
        && !env_bin.trim().is_empty()
    {
        return Ok(PathBuf::from(env_bin.trim()));
    }
    let suffix = env::consts::EXE_SUFFIX;
    for candidate in [
        root.join(format!("target/release/rupdf{suffix}")),
        root.join(format!("target/debug/rupdf{suffix}")),
    ] {
        if candidate.is_file() {
            return Ok(candidate);
        }
    }
    Ok(PathBuf::from(format!("rupdf{suffix}")))
}

fn resolve_verapdf_bin(explicit: Option<&Path>) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit {
        candidates.push(p.to_path_buf());
    }
    if let Ok(v) = env::var("VERAPDF_BIN")
        && !v.trim().is_empty()
    {
        candidates.push(PathBuf::from(v.trim()));
    }
    candidates.push(PathBuf::from("verapdf"));
    candidates.into_iter().find(|cand| {
        Command::new(cand)
            .arg("--version")
            .stdin(Stdio::null())
            .output()
            .is_ok_and(|out| out.status.success())
    })
}

fn resolve_mutool_bin(explicit: Option<&Path>) -> Result<PathBuf, String> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit
        && !p.as_os_str().is_empty()
    {
        candidates.push(p.to_path_buf());
    }
    if let Ok(v) = env::var("MUTOOL_BIN")
        && !v.trim().is_empty()
    {
        candidates.push(PathBuf::from(v.trim()));
    }
    candidates.push(PathBuf::from("mutool"));
    for cand in candidates {
        if let Ok(out) = Command::new(&cand).arg("-v").stdin(Stdio::null()).output() {
            let text = format!(
                "{}\n{}",
                String::from_utf8_lossy(&out.stdout),
                String::from_utf8_lossy(&out.stderr)
            )
            .to_ascii_lowercase();
            if text.contains("mutool") || text.contains("mupdf") {
                return Ok(cand);
            }
        }
    }
    Err("mutool binary not found (pass --mutool BIN or set MUTOOL_BIN)".to_owned())
}

fn resolve_optional_bin(
    explicit: Option<&Path>,
    env_key: &str,
    default_name: &str,
) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit
        && !p.as_os_str().is_empty()
    {
        candidates.push(p.to_path_buf());
    }
    if let Ok(v) = env::var(env_key)
        && !v.trim().is_empty()
    {
        candidates.push(PathBuf::from(v.trim()));
    }
    candidates.push(PathBuf::from(default_name));
    candidates.into_iter().find(|cand| {
        Command::new(cand)
            .arg("-v")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok()
    })
}

fn run_checked(bin: &Path, args: &[&str], label: &str) -> Result<(), String> {
    let output = Command::new(bin)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("{label}: failed to spawn {}: {err}", bin.display()))?;
    if !output.status.success() {
        return Err(format!(
            "{label}: {} exited {:?}: {}",
            bin.display(),
            output.status.code(),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(())
}

// ============================================================================
// PDF/UA 37-element matrix cases & veraPDF batch runner
// ============================================================================

struct PdfUaCase {
    id: &'static str,
    filename: &'static str,
    content: String,
}

fn wrap_html(title: &str, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head><meta charset=\"utf-8\"><title>{title}</title></head>\n<body>\n{body}\n</body>\n</html>\n"
    )
}

fn build_37_pdfua_cases() -> Vec<PdfUaCase> {
    let png_uri = format!("data:image/png;base64,{SAMPLE_PNG_BASE64}");
    let mut long_rows = String::new();
    for r in 1..=55 {
        let _ = writeln!(
            long_rows,
            "<tr><td>Row {r}</td><td>Value {}</td></tr>",
            r * 10
        );
    }
    let long_table = format!(
        "<h1>Long Table</h1><table><thead><tr><th scope=\"col\">Item</th><th scope=\"col\">Amount</th></tr></thead><tbody>{long_rows}</tbody></table>"
    );

    vec![
        PdfUaCase {
            id: "01-paragraph",
            filename: "01-paragraph.html",
            content: wrap_html("Paragraph", "<p>Plain accessible paragraph text.</p>"),
        },
        PdfUaCase {
            id: "02-headings-h1-h3",
            filename: "02-headings-h1-h3.html",
            content: wrap_html(
                "Headings",
                "<h1>Title</h1><p>Intro.</p><h2>Section</h2><p>Body.</p><h3>Subsection</h3><p>Detail.</p>",
            ),
        },
        PdfUaCase {
            id: "03-strong-em",
            filename: "03-strong-em.html",
            content: wrap_html(
                "Strong and Em",
                "<p>This has <strong>bold emphasis</strong> and <em>italic emphasis</em>.</p>",
            ),
        },
        PdfUaCase {
            id: "04-code-block",
            filename: "04-code-block.html",
            content: wrap_html(
                "Code Block",
                "<pre><code>fn main() { println!(\"ok\"); }</code></pre>",
            ),
        },
        PdfUaCase {
            id: "05-horizontal-rule",
            filename: "05-horizontal-rule.html",
            content: wrap_html(
                "Horizontal Rule",
                "<p>Above divider.</p><hr><p>Below divider.</p>",
            ),
        },
        PdfUaCase {
            id: "06-sub-sup",
            filename: "06-sub-sup.html",
            content: wrap_html(
                "Sub and Sup",
                "<p>Water is H<sub>2</sub>O and area is r<sup>2</sup>.</p>",
            ),
        },
        PdfUaCase {
            id: "07-multilingual-utf8",
            filename: "07-multilingual-utf8.html",
            content: wrap_html(
                "Multilingual UTF-8",
                "<p>Caf\u{00E9} na\u{00EF}ve r\u{00E9}sum\u{00E9} \u{00FC}ber Stra\u{00DF}e.</p>",
            ),
        },
        PdfUaCase {
            id: "08-unordered-list",
            filename: "08-unordered-list.html",
            content: wrap_html(
                "Unordered List",
                "<ul><li>Alpha</li><li>Beta</li><li>Gamma</li></ul>",
            ),
        },
        PdfUaCase {
            id: "09-ordered-list",
            filename: "09-ordered-list.html",
            content: wrap_html(
                "Ordered List",
                "<ol><li>First</li><li>Second</li><li>Third</li></ol>",
            ),
        },
        PdfUaCase {
            id: "10-nested-list",
            filename: "10-nested-list.html",
            content: wrap_html(
                "Nested List",
                "<ul><li>Outer<ul><li>Inner One</li><li>Inner Two</li></ul></li></ul>",
            ),
        },
        PdfUaCase {
            id: "11-definition-list",
            filename: "11-definition-list.html",
            content: wrap_html(
                "Definition List",
                "<dl><dt>PDF</dt><dd>Portable Document Format</dd><dt>UA</dt><dd>Universal Accessibility</dd></dl>",
            ),
        },
        PdfUaCase {
            id: "12-table-headers-col",
            filename: "12-table-headers-col.html",
            content: wrap_html(
                "Column Header Table",
                "<table><thead><tr><th scope=\"col\">Metric</th><th scope=\"col\">Score</th></tr></thead><tbody><tr><td>Speed</td><td>99</td></tr></tbody></table>",
            ),
        },
        PdfUaCase {
            id: "13-table-headers-row",
            filename: "13-table-headers-row.html",
            content: wrap_html(
                "Row Header Table",
                "<table><tbody><tr><th scope=\"row\">Total</th><td>42</td></tr><tr><th scope=\"row\">Delta</th><td>5</td></tr></tbody></table>",
            ),
        },
        PdfUaCase {
            id: "14-table-data-only",
            filename: "14-table-data-only.html",
            content: wrap_html(
                "Data Only Table",
                "<table><tr><td>One</td><td>Two</td></tr><tr><td>Three</td><td>Four</td></tr></table>",
            ),
        },
        PdfUaCase {
            id: "15-table-colspan",
            filename: "15-table-colspan.html",
            content: wrap_html(
                "Colspan Table",
                "<table><thead><tr><th scope=\"col\" colspan=\"2\">Combined</th></tr></thead><tbody><tr><td>Left</td><td>Right</td></tr></tbody></table>",
            ),
        },
        PdfUaCase {
            id: "16-table-rowspan",
            filename: "16-table-rowspan.html",
            content: wrap_html(
                "Rowspan Table",
                "<table><thead><tr><th scope=\"col\">Group</th><th scope=\"col\">Item</th></tr></thead><tbody><tr><td rowspan=\"2\">A</td><td>First</td></tr><tr><td>Second</td></tr></tbody></table>",
            ),
        },
        PdfUaCase {
            id: "17-table-bordered",
            filename: "17-table-bordered.html",
            content: wrap_html(
                "Bordered Table",
                "<table style=\"border-collapse:collapse;border:1px solid #333\"><thead><tr><th scope=\"col\" style=\"border:1px solid #333;padding:4px\">Key</th><th scope=\"col\" style=\"border:1px solid #333;padding:4px\">Val</th></tr></thead><tbody><tr><td style=\"border:1px solid #333;padding:4px\">X</td><td style=\"border:1px solid #333;padding:4px\">10</td></tr></tbody></table>",
            ),
        },
        PdfUaCase {
            id: "18-table-long-multipage",
            filename: "18-table-long-multipage.html",
            content: wrap_html("Long Table", &long_table),
        },
        PdfUaCase {
            id: "19-table-caption-tfoot",
            filename: "19-table-caption-tfoot.html",
            content: wrap_html(
                "Table Caption TFoot",
                "<table><caption>Quarterly Summary</caption><thead><tr><th scope=\"col\">Q</th><th scope=\"col\">Rev</th></tr></thead><tbody><tr><td>Q1</td><td>100</td></tr></tbody><tfoot><tr><td>Sum</td><td>100</td></tr></tfoot></table>",
            ),
        },
        PdfUaCase {
            id: "20-figure-alt-image",
            filename: "20-figure-alt-image.html",
            content: wrap_html(
                "Image With Alt",
                &format!(
                    "<p><img src=\"{png_uri}\" width=\"24\" height=\"24\" alt=\"Blue test swatch\"></p>"
                ),
            ),
        },
        PdfUaCase {
            id: "21-decorative-image",
            filename: "21-decorative-image.html",
            content: wrap_html(
                "Decorative Image",
                &format!(
                    "<p>Before <img src=\"{png_uri}\" width=\"16\" height=\"16\" alt=\"\"> after.</p>"
                ),
            ),
        },
        PdfUaCase {
            id: "22-figure-figcaption",
            filename: "22-figure-figcaption.html",
            content: wrap_html(
                "Figure Caption",
                &format!(
                    "<figure><img src=\"{png_uri}\" width=\"32\" height=\"32\" alt=\"Sample blue tile\"><figcaption>Figure 1: Sample blue tile.</figcaption></figure>"
                ),
            ),
        },
        PdfUaCase {
            id: "23-inline-svg",
            filename: "23-inline-svg.html",
            content: wrap_html(
                "Inline SVG",
                "<p><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"32\" height=\"32\" role=\"img\" aria-label=\"Green square\"><rect width=\"32\" height=\"32\" fill=\"#2e7d32\"/></svg></p>",
            ),
        },
        PdfUaCase {
            id: "24-link-with-title",
            filename: "24-link-with-title.html",
            content: wrap_html(
                "Link With Title",
                "<p>Visit <a href=\"https://example.org\" title=\"Example Domain\">Example</a>.</p>",
            ),
        },
        PdfUaCase {
            id: "25-link-without-title",
            filename: "25-link-without-title.html",
            content: wrap_html(
                "Link Without Title",
                "<p>Visit <a href=\"https://example.org\">Example Domain</a>.</p>",
            ),
        },
        PdfUaCase {
            id: "26-internal-link",
            filename: "26-internal-link.html",
            content: wrap_html(
                "Internal Link",
                "<h1>Top</h1><p><a href=\"#sec2\">Jump to section two</a></p><h2 id=\"sec2\">Section Two</h2><p>Destination body.</p>",
            ),
        },
        PdfUaCase {
            id: "27-background-and-border",
            filename: "27-background-and-border.html",
            content: wrap_html(
                "Background And Border",
                "<div style=\"background:#eef3f7;border:1px solid #8899aa;padding:8px\"><p>Highlighted callout box.</p></div>",
            ),
        },
        PdfUaCase {
            id: "28-blockquote",
            filename: "28-blockquote.html",
            content: wrap_html(
                "Blockquote",
                "<blockquote><p>Clear structure aids every reader.</p></blockquote>",
            ),
        },
        PdfUaCase {
            id: "29-abbreviation",
            filename: "29-abbreviation.html",
            content: wrap_html(
                "Abbreviation",
                "<p>The <abbr title=\"International Organization for Standardization\">ISO</abbr> specification.</p>",
            ),
        },
        PdfUaCase {
            id: "30-lang-span",
            filename: "30-lang-span.html",
            content: wrap_html(
                "Language Span",
                "<p>English sentence with <span lang=\"fr\">bonjour le monde</span> inside.</p>",
            ),
        },
        PdfUaCase {
            id: "31-mathml-formula",
            filename: "31-mathml-formula.html",
            content: wrap_html(
                "MathML Formula",
                "<p>Mass-energy equivalence: <math xmlns=\"http://www.w3.org/1998/Math/MathML\"><mi>E</mi><mo>=</mo><mi>m</mi><msup><mi>c</mi><mn>2</mn></msup></math></p>",
            ),
        },
        PdfUaCase {
            id: "32-footnote-aside",
            filename: "32-footnote-aside.html",
            content: wrap_html(
                "Footnote Aside",
                "<p>Main statement<sup>1</sup>.</p><aside><p>1. Supporting note.</p></aside>",
            ),
        },
        PdfUaCase {
            id: "33-article-section",
            filename: "33-article-section.html",
            content: wrap_html(
                "Article Section",
                "<article><section><h1>Report</h1><p>Executive summary.</p></section></article>",
            ),
        },
        PdfUaCase {
            id: "34-inline-code-quote",
            filename: "34-inline-code-quote.html",
            content: wrap_html(
                "Inline Code Quote",
                "<p>Execute <code>rupdf info</code> and check <q>zero issues</q>.</p>",
            ),
        },
        PdfUaCase {
            id: "35-markdown-basic",
            filename: "35-markdown-basic.md",
            content: "---\nlang: en\n---\n\n# Document Title\n\nA **bold** and *italic* sentence.\n\n- Alpha\n- Beta\n"
                .to_owned(),
        },
        PdfUaCase {
            id: "36-markdown-link",
            filename: "36-markdown-link.md",
            content: "---\nlang: en\n---\n\n# Links\n\nVisit [Example Domain](https://example.org) for documentation.\n"
                .to_owned(),
        },
        PdfUaCase {
            id: "37-markdown-table",
            filename: "37-markdown-table.md",
            content: "---\nlang: en\n---\n\n# Metrics\n\n| Item | Score |\n|---|---|\n| Alpha | 98 |\n| Beta | 99 |\n"
                .to_owned(),
        },
    ]
}

fn ends_with_pdf_ext(path: &str) -> bool {
    Path::new(path)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

fn parse_verapdf_text_verdict(line: &str, flavour: &str) -> Option<(String, &'static str)> {
    let trimmed = line.trim();
    let (verdict, rest) = if let Some(rest) = trimmed.strip_prefix("PASS ") {
        ("PASS", rest.trim())
    } else if let Some(rest) = trimmed.strip_prefix("FAIL ") {
        ("FAIL", rest.trim())
    } else {
        return None;
    };
    let path_str = if let Some((head, tail)) = rest.rsplit_once(char::is_whitespace) {
        let head = head.trim_end();
        if tail.eq_ignore_ascii_case(flavour)
            || (!ends_with_pdf_ext(rest) && ends_with_pdf_ext(head))
        {
            head
        } else {
            rest
        }
    } else {
        rest
    };
    let fname = Path::new(path_str).file_name()?.to_str()?;
    Some((fname.to_owned(), verdict))
}

fn validate_verapdf_batch(
    verapdf_bin: &Path,
    flavour: &str,
    items: &[(usize, PathBuf)],
    status_vec: &mut [(&'static str, String)],
) -> Result<(), String> {
    if items.is_empty() {
        return Ok(());
    }
    let mut cmd = Command::new(verapdf_bin);
    cmd.args(["--flavour", flavour, "--format", "text"]);
    for (_, path) in items {
        cmd.arg(path);
    }
    let output = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("failed to run {}: {err}", verapdf_bin.display()))?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut by_name: HashMap<String, (&'static str, String)> = HashMap::new();
    for line in stdout.lines() {
        if let Some((fname, verdict)) = parse_verapdf_text_verdict(line, flavour) {
            by_name.insert(fname, (verdict, String::new()));
        }
    }

    for (idx, path) in items {
        let fname = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        match by_name.get(fname) {
            Some((st, _)) if *st == "PASS" => {
                status_vec[*idx] = ("PASS", String::new());
            }
            Some(_) => {
                let detail = fetch_verapdf_failure_clauses(verapdf_bin, flavour, path);
                status_vec[*idx] = ("FAIL", detail);
            }
            None => {
                let err_msg = join_nonempty_lines(&output.stderr, 3)
                    .or_else(|| join_nonempty_lines(&output.stdout, 3))
                    .unwrap_or_else(|| "no veraPDF verdict".to_owned());
                status_vec[*idx] = ("VERAPDF_ERR", err_msg);
            }
        }
    }
    Ok(())
}

fn extract_verapdf_failure_detail(stdout: &str, stderr: &str) -> String {
    let mut clauses: Vec<String> = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.contains("clause=") || trimmed.starts_with("Rule ") {
            clauses.push(trimmed.chars().take(160).collect());
            if clauses.len() >= 3 {
                break;
            }
        }
    }
    if !clauses.is_empty() {
        return clauses.join("; ");
    }
    let mut lines = stdout
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .peekable();
    if lines
        .peek()
        .is_some_and(|l| l.starts_with("PASS ") || l.starts_with("FAIL "))
    {
        let _ = lines.next();
    }
    let fallback: Vec<String> = lines
        .take(3)
        .map(|l| l.chars().take(160).collect())
        .collect();
    if !fallback.is_empty() {
        return fallback.join("; ");
    }
    join_nonempty_lines(stderr.as_bytes(), 3)
        .or_else(|| join_nonempty_lines(stdout.as_bytes(), 3))
        .unwrap_or_else(|| "veraPDF FAIL".to_owned())
}

fn fetch_verapdf_failure_clauses(verapdf_bin: &Path, flavour: &str, pdf: &Path) -> String {
    let Ok(out) = Command::new(verapdf_bin)
        .args(["--flavour", flavour, "--format", "text", "-v"])
        .arg(pdf)
        .stdin(Stdio::null())
        .output()
    else {
        return "failed".to_owned();
    };
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    extract_verapdf_failure_detail(&stdout, &stderr)
}

fn join_nonempty_lines(bytes: &[u8], max_lines: usize) -> Option<String> {
    let text = String::from_utf8_lossy(bytes);
    let lines: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .take(max_lines)
        .map(|l| l.chars().take(120).collect())
        .collect();
    if lines.is_empty() {
        None
    } else {
        Some(lines.join(" | "))
    }
}

fn sanitize_md(s: &str) -> String {
    s.replace('|', "/").replace(['\r', '\n'], " ")
}

// ============================================================================
// V-17 Turkish custom-SID CFF font PDF builder & PPM comparison
// ============================================================================

fn encode_cff_index(entries: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    let count = u16::try_from(entries.len()).unwrap_or(0);
    out.extend_from_slice(&count.to_be_bytes());
    if entries.is_empty() {
        return out;
    }
    let total_data: usize = entries.iter().map(|e| e.len()).sum();
    let off_size: u8 = if total_data < 0xFF {
        1
    } else if total_data < 0xFFFF {
        2
    } else {
        4
    };
    out.push(off_size);
    let mut offset = 1usize;
    let push_off = |buf: &mut Vec<u8>, off: usize, sz: u8| match sz {
        1 => buf.push(off as u8),
        2 => buf.extend_from_slice(&(off as u16).to_be_bytes()),
        _ => buf.extend_from_slice(&(off as u32).to_be_bytes()),
    };
    push_off(&mut out, offset, off_size);
    for entry in entries {
        offset += entry.len();
        push_off(&mut out, offset, off_size);
    }
    for entry in entries {
        out.extend_from_slice(entry);
    }
    out
}

fn push_t2_int(out: &mut Vec<u8>, v: i32) {
    if (-107..=107).contains(&v) {
        out.push((v + 139) as u8);
    } else if (108..=1131).contains(&v) {
        let d = v - 108;
        out.push((d / 256 + 247) as u8);
        out.push((d % 256) as u8);
    } else if (-1131..=-108).contains(&v) {
        let d = -v - 108;
        out.push((d / 256 + 251) as u8);
        out.push((d % 256) as u8);
    } else {
        out.push(28);
        out.extend_from_slice(&(v as i16).to_be_bytes());
    }
}

fn make_t2_rect_charstring(x: i32, y: i32, w: i32, h: i32) -> Vec<u8> {
    let mut cs = Vec::new();
    push_t2_int(&mut cs, x);
    push_t2_int(&mut cs, y);
    cs.push(21); // rmoveto
    push_t2_int(&mut cs, w);
    cs.push(6); // hlineto
    push_t2_int(&mut cs, h);
    cs.push(7); // vlineto
    push_t2_int(&mut cs, -w);
    cs.push(6); // hlineto
    cs.push(14); // endchar
    cs
}

fn make_t2_zigzag_charstring(seed: i32) -> Vec<u8> {
    let mut cs = Vec::new();
    push_t2_int(&mut cs, 50 + (seed * 17) % 120);
    push_t2_int(&mut cs, 40 + (seed * 23) % 100);
    cs.push(21); // rmoveto
    for step in 0..12_i32 {
        let dx = 25 + ((seed * 31 + step * 47) % 190);
        let dy = 30 + ((seed * 29 + step * 53) % 170);
        push_t2_int(&mut cs, dx);
        push_t2_int(&mut cs, if step & 1 == 0 { dy } else { -dy });
        cs.push(5); // rlineto
    }
    push_t2_int(&mut cs, -200);
    push_t2_int(&mut cs, -150);
    cs.push(5); // rlineto
    cs.push(14); // endchar
    cs
}

fn push_cff_i32(out: &mut Vec<u8>, v: i32) {
    out.push(29);
    out.extend_from_slice(&v.to_be_bytes());
}

/// Builds a self-contained PDF embedding a valid `Type1C` CFF font with 40 bulky unused custom
/// strings/glyphs interleaved BEFORE and BETWEEN the Turkish custom glyph SIDs (`dotlessi`,
/// `scedilla`, `gbreve`, `Idotaccent`), reproducing the exact `261808.pdf` `FreeType`
/// empty-string-INDEX aliasing failure caught by `V-17` while ensuring `clean -S` strictly
/// shrinks and rewrites the CFF stream.
fn build_turkish_custom_sid_cff_pdf() -> Vec<u8> {
    // Custom strings starting at SID 391: 40 unused strings sit before and between the 4 used
    // Turkish SIDs so subsetting strips a large payload and always triggers stream replacement.
    let mut custom_strings_owned: Vec<Vec<u8>> = Vec::with_capacity(44);
    let mut is_used_custom: Vec<bool> = Vec::with_capacity(44);
    fn push_unused(strings: &mut Vec<Vec<u8>>, used: &mut Vec<bool>, start: usize, count: usize) {
        for n in start..start + count {
            strings.push(format!("unusedGlyphName{n:03}").into_bytes());
            used.push(false);
        }
    }
    push_unused(&mut custom_strings_owned, &mut is_used_custom, 0, 20);
    custom_strings_owned.push(b"dotlessi".to_vec());
    is_used_custom.push(true);
    push_unused(&mut custom_strings_owned, &mut is_used_custom, 20, 6);
    custom_strings_owned.push(b"scedilla".to_vec());
    is_used_custom.push(true);
    push_unused(&mut custom_strings_owned, &mut is_used_custom, 26, 6);
    custom_strings_owned.push(b"gbreve".to_vec());
    is_used_custom.push(true);
    push_unused(&mut custom_strings_owned, &mut is_used_custom, 32, 6);
    custom_strings_owned.push(b"Idotaccent".to_vec());
    is_used_custom.push(true);
    push_unused(&mut custom_strings_owned, &mut is_used_custom, 38, 2);

    let custom_strings: Vec<&[u8]> = custom_strings_owned.iter().map(Vec::as_slice).collect();

    // Standard ASCII SIDs (Adobe Tech Note #5176 Annex A: printable ASCII c -> SID c - 31).
    let ascii_chars: [u8; 11] = *b" adegilmopr";
    let mut charset_sids: Vec<u16> = Vec::new();
    for ch in ascii_chars {
        charset_sids.push(u16::from(ch - 31));
    }
    for i in 0..custom_strings.len() {
        charset_sids.push(391 + i as u16);
    }

    let mut charstrings_owned: Vec<Vec<u8>> = Vec::with_capacity(1 + charset_sids.len());
    charstrings_owned.push(vec![14]); // GID 0 (.notdef)
    for (idx, &sid) in charset_sids.iter().enumerate() {
        if sid == 1 {
            // space: empty outline, advances by defaultWidthX (600)
            charstrings_owned.push(vec![14]);
        } else if idx >= ascii_chars.len() && !is_used_custom[idx - ascii_chars.len()] {
            // Unused custom glyphs carry non-trivial outlines so `clean -S` shrinks the font.
            charstrings_owned.push(make_t2_zigzag_charstring(idx as i32));
        } else {
            let x = 60 + ((idx as i32 % 4) * 20);
            let y = 50 + ((idx as i32 % 3) * 30);
            let w = 260 + ((idx as i32 % 5) * 40);
            let h = 480 + ((idx as i32 % 4) * 50);
            charstrings_owned.push(make_t2_rect_charstring(x, y, w, h));
        }
    }

    let header: [u8; 4] = [1, 0, 4, 1];
    let name_idx = encode_cff_index(&[b"TurkCffTest"]);
    let string_idx = encode_cff_index(&custom_strings);
    let global_subr_idx = encode_cff_index(&[]);

    let mut charset = Vec::with_capacity(1 + charset_sids.len() * 2);
    charset.push(0); // format 0
    for sid in &charset_sids {
        charset.extend_from_slice(&sid.to_be_bytes());
    }

    let cs_refs: Vec<&[u8]> = charstrings_owned.iter().map(Vec::as_slice).collect();
    let charstrings_idx = encode_cff_index(&cs_refs);

    let mut private_dict = Vec::new();
    push_t2_int(&mut private_dict, 600);
    private_dict.push(20); // defaultWidthX
    push_t2_int(&mut private_dict, 600);
    private_dict.push(21); // nominalWidthX

    // Build Top DICT with fixed 5-byte integers so its length stays constant.
    let build_top_dict = |charset_off: i32, cs_off: i32, priv_len: i32, priv_off: i32| -> Vec<u8> {
        let mut td = Vec::new();
        push_cff_i32(&mut td, 0);
        push_cff_i32(&mut td, 0);
        push_cff_i32(&mut td, 1000);
        push_cff_i32(&mut td, 1000);
        td.push(5); // FontBBox
        push_cff_i32(&mut td, charset_off);
        td.push(15); // charset
        push_cff_i32(&mut td, cs_off);
        td.push(17); // CharStrings
        push_cff_i32(&mut td, priv_len);
        push_cff_i32(&mut td, priv_off);
        td.push(18); // Private
        td
    };
    let dummy_td_idx = encode_cff_index(&[&build_top_dict(0, 0, 0, 0)]);
    let charset_off = header.len()
        + name_idx.len()
        + dummy_td_idx.len()
        + string_idx.len()
        + global_subr_idx.len();
    let cs_off = charset_off + charset.len();
    let priv_off = cs_off + charstrings_idx.len();
    let real_td_idx = encode_cff_index(&[&build_top_dict(
        charset_off as i32,
        cs_off as i32,
        private_dict.len() as i32,
        priv_off as i32,
    )]);
    assert_eq!(dummy_td_idx.len(), real_td_idx.len());

    let mut cff = Vec::new();
    cff.extend_from_slice(&header);
    cff.extend_from_slice(&name_idx);
    cff.extend_from_slice(&real_td_idx);
    cff.extend_from_slice(&string_idx);
    cff.extend_from_slice(&global_subr_idx);
    cff.extend_from_slice(&charset);
    cff.extend_from_slice(&charstrings_idx);
    cff.extend_from_slice(&private_dict);

    let cff_compressed = encode_flate(&cff, 6);
    let mut widths_str = String::new();
    for code in 32..=131 {
        if code > 32 {
            widths_str.push(' ');
        }
        widths_str.push_str("600");
    }

    let tounicode_cmap = b"/CIDInit /ProcSet findresource begin\n\
12 dict begin\n\
begincmap\n\
/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
/CMapName /TurkCff-UTF16 def\n\
/CMapType 2 def\n\
1 begincodespacerange\n\
<20> <83>\n\
endcodespacerange\n\
15 beginbfchar\n\
<20> <0020>\n\
<61> <0061>\n\
<64> <0064>\n\
<65> <0065>\n\
<67> <0067>\n\
<69> <0069>\n\
<6C> <006C>\n\
<6D> <006D>\n\
<6F> <006F>\n\
<70> <0070>\n\
<72> <0072>\n\
<80> <0131>\n\
<81> <015F>\n\
<82> <011F>\n\
<83> <0130>\n\
endbfchar\n\
endcmap\n\
CMapName currentdict /CMap defineresource pop\n\
end\n\
end\n";
    let tu_compressed = encode_flate(tounicode_cmap, 6);

    let content_stream = b"BT /F1 24 Tf 36 110 Td (program\\200 de\\202ildir \\201 \\203) Tj ET\n";
    let content_compressed = encode_flate(content_stream, 6);

    let mut obj4 = format!(
        "<< /Subtype /Type1C /Filter /FlateDecode /Length {} >>\nstream\n",
        cff_compressed.len()
    )
    .into_bytes();
    obj4.extend_from_slice(&cff_compressed);
    obj4.extend_from_slice(b"\nendstream");

    let mut obj6 = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        tu_compressed.len()
    )
    .into_bytes();
    obj6.extend_from_slice(&tu_compressed);
    obj6.extend_from_slice(b"\nendstream");

    let mut obj8 = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        content_compressed.len()
    )
    .into_bytes();
    obj8.extend_from_slice(&content_compressed);
    obj8.extend_from_slice(b"\nendstream");

    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [7 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Font /Subtype /Type1 /BaseFont /TurkCffTest \
             /FirstChar 32 /LastChar 131 /Widths [{widths_str}] \
             /Encoding << /Type /Encoding /BaseEncoding /WinAnsiEncoding \
               /Differences [128 /dotlessi /scedilla /gbreve /Idotaccent] >> \
             /FontDescriptor 5 0 R /ToUnicode 6 0 R >>"
        )
        .into_bytes(),
        obj4,
        b"<< /Type /FontDescriptor /FontName /TurkCffTest /Flags 32 \
          /FontBBox [0 0 1000 1000] /ItalicAngle 0 /Ascent 800 /Descent -200 \
          /CapHeight 700 /StemV 80 /FontFile3 4 0 R >>"
            .to_vec(),
        obj6,
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 420 200] \
          /Resources << /Font << /F1 3 0 R >> >> /Contents 8 0 R >>"
            .to_vec(),
        obj8,
    ];
    assemble_simple_pdf(&objects)
}

fn read_first_ppm(path: &Path) -> Result<pnm::Image, String> {
    let bytes =
        fs::read(path).map_err(|err| format!("cannot read PPM {}: {err}", path.display()))?;
    pnm::Pages::new(&bytes)
        .next()
        .ok_or_else(|| format!("empty PPM {}", path.display()))?
        .map_err(|err| format!("invalid PPM {}: {err}", path.display()))
}

fn find_single_ppm(dir: &Path, prefix: &str) -> Result<PathBuf, String> {
    let entries =
        fs::read_dir(dir).map_err(|err| format!("cannot read {}: {err}", dir.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if let Some(name) = path.file_name().and_then(|s| s.to_str())
            && name.starts_with(prefix)
            && name.ends_with(".ppm")
        {
            return Ok(path);
        }
    }
    Err(format!(
        "no PPM matching '{prefix}*.ppm' in {}",
        dir.display()
    ))
}

fn find_first_ppm_in_dir(dir: &Path) -> Option<PathBuf> {
    let mut ppms: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("ppm"))
        .collect();
    ppms.sort();
    ppms.into_iter().next()
}

fn compare_ppm_pair(a_path: &Path, b_path: &Path) -> Result<(f64, usize, usize), String> {
    let img_a = read_first_ppm(a_path)?;
    let img_b = read_first_ppm(b_path)?;
    if img_a.width != img_b.width || img_a.height != img_b.height {
        return Err(format!(
            "dimension mismatch: {}x{} vs {}x{}",
            img_a.width, img_a.height, img_b.width, img_b.height
        ));
    }
    let rgb_a = img_a.to_rgb();
    let rgb_b = img_b.to_rgb();
    let total_pixels = (img_a.width as usize) * (img_a.height as usize);
    let mut diff_pixels = 0usize;
    let mut ink_a = 0usize;
    let mut ink_b = 0usize;
    for (pa, pb) in rgb_a
        .as_chunks::<3>()
        .0
        .iter()
        .zip(rgb_b.as_chunks::<3>().0)
    {
        if pa[0] < 240 || pa[1] < 240 || pa[2] < 240 {
            ink_a += 1;
        }
        if pb[0] < 240 || pb[1] < 240 || pb[2] < 240 {
            ink_b += 1;
        }
        let max_d = pa[0]
            .abs_diff(pb[0])
            .max(pa[1].abs_diff(pb[1]))
            .max(pa[2].abs_diff(pb[2]));
        if max_d > 16 {
            diff_pixels += 1;
        }
    }
    let diff_pct = if total_pixels == 0 {
        0.0
    } else {
        (diff_pixels as f64) * 100.0 / (total_pixels as f64)
    };
    Ok((diff_pct, ink_a, ink_b))
}

// ============================================================================
// V-18 500-patch DeviceCMYK PDF builder & CIE76 scoring
// ============================================================================

struct CmykPatch {
    c: f32,
    m: f32,
    y: f32,
    k: f32,
    k_bucket: usize,
    cx: u32,
    cy: u32,
}

fn build_cmyk_500_pdf() -> (Vec<u8>, Vec<CmykPatch>) {
    const COLS: u32 = 25;
    const ROWS: u32 = 20;
    const CELL: u32 = 16;
    const PAGE_W: u32 = COLS * CELL; // 400 pt
    const PAGE_H: u32 = ROWS * CELL; // 320 pt
    const CMY_STEPS: [f32; 5] = [0.0, 0.25, 0.50, 0.75, 1.0];
    const K_STEPS: [f32; 4] = [0.0, 0.25, 0.50, 1.0];

    let mut ops = String::with_capacity(500 * 44);
    let mut patches = Vec::with_capacity(500);
    let mut idx = 0_u32;
    for (k_bucket, &k) in K_STEPS.iter().enumerate() {
        for &c in &CMY_STEPS {
            for &m in &CMY_STEPS {
                for &y in &CMY_STEPS {
                    let col = idx % COLS;
                    let row = idx / COLS; // top-down image row (0..20)
                    let pdf_x = col * CELL;
                    let pdf_y = PAGE_H - (row + 1) * CELL;
                    let _ = writeln!(
                        ops,
                        "{c:.2} {m:.2} {y:.2} {k:.2} k {pdf_x} {pdf_y} {CELL} {CELL} re f"
                    );
                    patches.push(CmykPatch {
                        c,
                        m,
                        y,
                        k,
                        k_bucket,
                        cx: col * CELL + CELL / 2,
                        cy: row * CELL + CELL / 2,
                    });
                    idx += 1;
                }
            }
        }
    }

    let compressed = encode_flate(ops.as_bytes(), 6);
    let mut content_obj = format!(
        "<< /Filter /FlateDecode /Length {} >>\nstream\n",
        compressed.len()
    )
    .into_bytes();
    content_obj.extend_from_slice(&compressed);
    content_obj.extend_from_slice(b"\nendstream");

    let objects: Vec<Vec<u8>> = vec![
        b"<< /Type /Catalog /Pages 2 0 R >>".to_vec(),
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec(),
        format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {PAGE_W} {PAGE_H}] \
             /Resources << >> /Contents 4 0 R >>"
        )
        .into_bytes(),
        content_obj,
    ];
    (assemble_simple_pdf(&objects), patches)
}

fn sample_patch_rgb(rgb: &[u8], width: u32, height: u32, cx: u32, cy: u32) -> [u8; 3] {
    let x = cx.min(width.saturating_sub(1)) as usize;
    let y = cy.min(height.saturating_sub(1)) as usize;
    let off = (y * (width as usize) + x) * 3;
    if off + 3 <= rgb.len() {
        [rgb[off], rgb[off + 1], rgb[off + 2]]
    } else {
        [0, 0, 0]
    }
}

fn srgb_to_lab(rgb: [u8; 3]) -> [f64; 3] {
    let to_lin = |v: u8| -> f64 {
        let s = f64::from(v) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let r = to_lin(rgb[0]);
    let g = to_lin(rgb[1]);
    let b = to_lin(rgb[2]);
    // Standard IEC 61966-2-1 sRGB -> D65 XYZ.
    let x = 0.4124564 * r + 0.3575761 * g + 0.1804375 * b;
    let y = 0.2126729 * r + 0.7151522 * g + 0.0721750 * b;
    let z = 0.0193339 * r + 0.1191920 * g + 0.9503041 * b;
    let f = |t: f64| -> f64 {
        const EPS: f64 = 216.0 / 24389.0;
        const KAPPA: f64 = 24389.0 / 27.0;
        if t > EPS {
            t.cbrt()
        } else {
            (KAPPA * t + 16.0) / 116.0
        }
    };
    let fx = f(x / 0.95047);
    let fy = f(y);
    let fz = f(z / 1.08883);
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn cie76_srgb(a: [u8; 3], b: [u8; 3]) -> f64 {
    let la = srgb_to_lab(a);
    let lb = srgb_to_lab(b);
    let dl = la[0] - lb[0];
    let da = la[1] - lb[1];
    let db = la[2] - lb[2];
    (dl * dl + da * da + db * db).sqrt()
}

fn assemble_simple_pdf(objects: &[Vec<u8>]) -> Vec<u8> {
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::with_capacity(objects.len() + 1);
    offsets.push(0usize);
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        let _ = writeln!(out_string_adapter(&mut out), "{} 0 obj", idx + 1);
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_off = out.len();
    let _ = writeln!(
        out_string_adapter(&mut out),
        "xref\n0 {}",
        objects.len() + 1
    );
    out.extend_from_slice(b"0000000000 65535 f \n");
    for &off in &offsets[1..] {
        let _ = writeln!(out_string_adapter(&mut out), "{off:010} 00000 n ");
    }
    let _ = writeln!(
        out_string_adapter(&mut out),
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_off}\n%%EOF",
        objects.len() + 1
    );
    out
}

struct VecByteWriter<'a>(&'a mut Vec<u8>);

impl fmt::Write for VecByteWriter<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

fn out_string_adapter(buf: &mut Vec<u8>) -> VecByteWriter<'_> {
    VecByteWriter(buf)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use rupdf_core::CancelToken;
    use rupdf_font::FontLibrary;
    use rupdf_font::cmap::NoCMaps;
    use rupdf_pdf::protect::{ResubsetOptions, resubset_fonts};
    use rupdf_pdf::resource::{Loader, LoaderOptions};
    use rupdf_pdf::syntax::{File, OpenOptions};

    use super::*;

    #[test]
    fn builds_all_37_pdfua_cases_and_valid_cff_and_cmyk_500_pdfs() {
        let cases = build_37_pdfua_cases();
        assert_eq!(cases.len(), 37);
        for case in cases.iter().filter(|c| c.filename.ends_with(".md")) {
            assert!(
                case.content.starts_with("---\nlang: en\n---\n"),
                "Markdown case {} must declare lang: en frontmatter",
                case.id
            );
        }

        let cff_pdf = build_turkish_custom_sid_cff_pdf();
        let cff_file = File::open(Arc::from(cff_pdf), &OpenOptions::default())
            .expect("Turkish CFF PDF parses cleanly");
        assert_eq!(cff_file.page_count(), 1);

        // Verify `clean -S` (`resubset_fonts`) genuinely shrinks and subsets this CFF font.
        let mut loader_opts = LoaderOptions::default();
        loader_opts.fonts = Arc::new(FontLibrary::new());
        loader_opts.cmaps = Arc::new(NoCMaps);
        let loader = Loader::new(cff_file.clone(), loader_opts);
        let (_subset_file, report) = resubset_fonts(
            &cff_file,
            &loader,
            &ResubsetOptions::new(),
            &CancelToken::new(),
        )
        .expect("Turkish CFF resubset succeeds");
        assert_eq!(
            report.fonts_resubsetted, 1,
            "V-17 fixture must actually trigger CFF resubsetting (not skip via keep_smaller_only)"
        );
        assert!(report.bytes_after < report.bytes_before);

        let (cmyk_pdf, patches) = build_cmyk_500_pdf();
        assert_eq!(patches.len(), 500);
        let cmyk_file = File::open(Arc::from(cmyk_pdf), &OpenOptions::default())
            .expect("500-patch CMYK PDF parses cleanly");
        assert_eq!(cmyk_file.page_count(), 1);

        assert!(cie76_srgb([0, 0, 0], [0, 0, 0]) < 1e-6);
        assert!((cie76_srgb([255, 255, 255], [0, 0, 0]) - 100.0).abs() < 0.1);
    }

    #[test]
    fn parses_external_judge_cli_flags() {
        let root = Path::new("/repo");
        let ua = parse_pdfua_matrix_args(
            root,
            &[
                "--out-dir",
                "target/parity",
                "--rupdf",
                "target/release/rupdf",
                "--verapdf",
                "/tmp/verapdf/verapdf",
                "--min-ua1",
                "30",
                "--min-ua2=32",
                "--summary-md",
                "target/parity/pdfua.md",
            ],
        )
        .expect("parses pdfua-writer-matrix flags");
        assert_eq!(ua.min_ua1, 30);
        assert_eq!(ua.min_ua2, 32);

        let cff = parse_cff_subset_args(
            root,
            &[
                "--out-dir",
                "target/parity",
                "--mutool",
                "mutool",
                "--pdftoppm",
                "pdftoppm",
                "--dpi",
                "150",
                "--max-diff-pct",
                "0.1",
            ],
        )
        .expect("parses cff-subset-check flags");
        assert_eq!(cff.dpi, 150);
        assert!((cff.max_diff_pct - 0.1).abs() < 1e-9);

        let cmyk = parse_cmyk_500_args(
            root,
            &[
                "--out-dir",
                "target/parity",
                "--mutool",
                "mutool",
                "--pdfium",
                "/tmp/pdfium",
                "--max-mean-de",
                "2.0",
                "--max-k100-de",
                "3.0",
                "--summary-md",
                "target/parity/cmyk.md",
            ],
        )
        .expect("parses cmyk-500-check flags");
        assert!((cmyk.max_mean_de - 2.0).abs() < 1e-9);
        assert!((cmyk.max_k100_de - 3.0).abs() < 1e-9);
    }

    #[test]
    fn parses_verapdf_text_verdicts_and_failure_details() {
        assert_eq!(
            parse_verapdf_text_verdict("PASS /tmp/01-paragraph.ua1.pdf ua1", "ua1"),
            Some(("01-paragraph.ua1.pdf".to_owned(), "PASS"))
        );
        assert_eq!(
            parse_verapdf_text_verdict("FAIL /tmp/02-headings.ua2.pdf ua2", "ua2"),
            Some(("02-headings.ua2.pdf".to_owned(), "FAIL"))
        );
        assert_eq!(
            parse_verapdf_text_verdict("PASS /tmp/with spaces/03-strong-em.ua1.pdf ua1", "ua1"),
            Some(("03-strong-em.ua1.pdf".to_owned(), "PASS"))
        );
        assert_eq!(
            parse_verapdf_text_verdict("PASS /tmp/04-code-block.ua1.pdf", "ua1"),
            Some(("04-code-block.ua1.pdf".to_owned(), "PASS"))
        );
        assert_eq!(
            parse_verapdf_text_verdict("FAIL /tmp/05-hr.ua2.pdf pdfua2", "ua2"),
            Some(("05-hr.ua2.pdf".to_owned(), "FAIL"))
        );
        assert_eq!(parse_verapdf_text_verdict("INFO something", "ua1"), None);

        let verbose_fallback =
            "FAIL /tmp/02-headings.ua1.pdf ua1\n  7.2-1: Missing Lang\n  7.1-3: Untagged content\n";
        assert_eq!(
            extract_verapdf_failure_detail(verbose_fallback, ""),
            "7.2-1: Missing Lang; 7.1-3: Untagged content"
        );
        let verbose_rules =
            "FAIL /tmp/02-headings.ua1.pdf ua1\n  Rule 7.2-1 failed\n  clause=7.1 testNumber=3\n";
        assert_eq!(
            extract_verapdf_failure_detail(verbose_rules, ""),
            "Rule 7.2-1 failed; clause=7.1 testNumber=3"
        );

        let refused = b"error: PDF/UA-1 check found 1 violation(s):\n  - [ISO 14289-1, 7.2] Missing /Lang\n\n  - extra\n  - ignored\n";
        assert_eq!(
            join_nonempty_lines(refused, 3),
            Some(
                "error: PDF/UA-1 check found 1 violation(s): | - [ISO 14289-1, 7.2] Missing /Lang | - extra"
                    .to_owned()
            )
        );
    }
}
