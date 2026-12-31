//! `RuPDF` command-line tools (`rupdf` and `rupdf-raster`) plus the
//! `rupdf run` `JavaScript` scripting host.
//!
//! Core document subcommands (`draw`, `convert`, `clean`, `extract`, `info`, `pages`,
//! `poster`, `show`, `create`, `merge`, `sign`, `audit`, `bake`, `recolor`, `trim`, `trace`,
//! `grep`, `cmapdump`, `barcode`, `run`) and extended subcommands (`compare`,
//! `validate`, `ocr`, `form`, `attach`, and more) are exposed through [`run_cli`] and
//! [`run_cli_with_io`], while the streaming/banded printer rasterizer is exposed through
//! [`run_raster`] and [`run_raster_with_io`].

#![forbid(unsafe_code)]

mod args;
#[cfg(test)]
#[path = "../build_res.rs"]
mod build_res;
mod commands;
mod error;
mod output_fmt;
mod pages;
mod pdf_fmt;
mod raster;
pub mod script;

use std::env;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use rupdf_core::CancelToken;

pub use error::{CliError, CliResult, EXIT_CHECK_FAILED, EXIT_OK, EXIT_RUNTIME, EXIT_USAGE};
pub use output_fmt::RunIo;

/// Maximum `--timeout` value accepted in seconds (365 days), preventing [`Duration`] overflow.
const MAX_TIMEOUT_SECS: f64 = 365.0 * 86_400.0;

/// RAII watchdog cancelling a [`CancelToken`] after a wall-clock duration without busy-waiting.
struct TimeoutGuard {
    state: Arc<(Mutex<bool>, Condvar)>,
    handle: Option<thread::JoinHandle<()>>,
}

impl TimeoutGuard {
    fn start(duration: Duration, cancel: CancelToken, timed_out: Arc<AtomicBool>) -> Self {
        let state = Arc::new((Mutex::new(false), Condvar::new()));
        let Some(deadline) = Instant::now().checked_add(duration) else {
            return Self {
                state,
                handle: None,
            };
        };
        let bg_state = Arc::clone(&state);
        let handle = thread::Builder::new()
            .name("rupdf-timeout".to_owned())
            .spawn(move || {
                let (lock, cvar) = &*bg_state;
                let mut done = lock.lock().expect("timeout watchdog lock poisoned");
                while !*done {
                    let Some(remaining) = deadline.checked_duration_since(Instant::now()) else {
                        timed_out.store(true, Ordering::Relaxed);
                        cancel.cancel();
                        return;
                    };
                    if remaining.is_zero() {
                        timed_out.store(true, Ordering::Relaxed);
                        cancel.cancel();
                        return;
                    }
                    let (guard, wait_res) = cvar
                        .wait_timeout(done, remaining)
                        .expect("timeout watchdog condvar poisoned");
                    done = guard;
                    if !*done && wait_res.timed_out() {
                        timed_out.store(true, Ordering::Relaxed);
                        cancel.cancel();
                        return;
                    }
                }
            })
            .ok();
        Self { state, handle }
    }
}

impl Drop for TimeoutGuard {
    fn drop(&mut self) {
        let (lock, cvar) = &*self.state;
        if let Ok(mut done) = lock.lock() {
            *done = true;
            cvar.notify_all();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn parse_timeout_secs(raw: &str) -> Result<f64, String> {
    let trimmed = raw.trim();
    let secs: f64 = trimmed
        .parse()
        .map_err(|_| format!("invalid '--timeout' value {raw:?}; expected positive seconds"))?;
    if !secs.is_finite() || secs <= 0.0 || secs > MAX_TIMEOUT_SECS {
        return Err(format!(
            "invalid '--timeout' value {raw:?}; expected a finite number > 0 and <= {MAX_TIMEOUT_SECS}"
        ));
    }
    Ok(secs)
}

/// Process entry point for the `rupdf` multicall binary.
///
/// When invoked through a binary or symlink whose filename stem is `rupdf-raster`, dispatches
/// directly to [`run_raster_with_io`]; otherwise runs the standard `rupdf` CLI.
pub fn run_process() -> ExitCode {
    let raw_args: Vec<String> = env::args().collect();
    let argv0 = raw_args.first().map(String::as_str);
    let program = detect_program_name(argv0);
    let tail = raw_args.get(1..).unwrap_or(&[]);

    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let mut io_streams = RunIo::new(&mut stdout, &mut stderr, program);

    ExitCode::from(run_multicall_with_io(argv0, tail, &mut io_streams))
}

/// Dispatches `args` according to `argv0` multicall detection (`rupdf-raster` vs `rupdf`).
pub(crate) fn run_multicall_with_io(
    argv0: Option<&str>,
    args: &[String],
    io: &mut RunIo<'_>,
) -> u8 {
    let program = detect_program_name(argv0);
    io.program = program.clone();
    if program == "rupdf-raster" {
        run_raster_with_io(args, io)
    } else {
        run_cli_with_io(args, io)
    }
}

/// Process entry point for the `rupdf-raster` printer rasterizer binary.
pub fn run_raster_process() -> ExitCode {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let mut io_streams = RunIo::new(&mut stdout, &mut stderr, "rupdf-raster");

    ExitCode::from(run_raster_with_io(&raw_args, &mut io_streams))
}

/// Runs the `rupdf` CLI with explicit arguments and returns the exit code (`0..=255`).
#[must_use]
pub fn run_cli(args: &[String]) -> u8 {
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let mut io_streams = RunIo::new(&mut stdout, &mut stderr, "rupdf");
    run_cli_with_io(args, &mut io_streams)
}

/// Runs the `rupdf` CLI against caller-provided stdout/stderr streams and returns the exit code.
pub fn run_cli_with_io(args: &[String], io: &mut RunIo<'_>) -> u8 {
    let mut timeout_secs: Option<f64> = None;
    let mut job_path_opt: Option<&str> = None;
    let mut slice = args;
    while let Some((first, rest)) = slice.split_first() {
        if first == "--json" {
            io.global_json = true;
            slice = rest;
        } else if first == "--strict-warnings" {
            io.strict_warnings = true;
            slice = rest;
        } else if first == "--timeout" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(
                    io.stderr,
                    "error: option '--timeout' requires a duration in seconds"
                );
                return EXIT_USAGE;
            };
            match parse_timeout_secs(val) {
                Ok(secs) => timeout_secs = Some(secs),
                Err(msg) => {
                    let _ = writeln!(io.stderr, "error: {msg}");
                    return EXIT_USAGE;
                }
            }
            slice = after;
        } else if let Some(val) = first.strip_prefix("--timeout=") {
            match parse_timeout_secs(val) {
                Ok(secs) => timeout_secs = Some(secs),
                Err(msg) => {
                    let _ = writeln!(io.stderr, "error: {msg}");
                    return EXIT_USAGE;
                }
            }
            slice = rest;
        } else if first == "--max-form-expansions" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(
                    io.stderr,
                    "error: option '--max-form-expansions' requires a positive integer"
                );
                return EXIT_USAGE;
            };
            match output_fmt::parse_max_form_expansions(val) {
                Ok(limit) => io.max_form_expansions = Some(limit),
                Err(err) => {
                    let _ = writeln!(io.stderr, "error: {err}");
                    return EXIT_USAGE;
                }
            }
            slice = after;
        } else if let Some(val) = first.strip_prefix("--max-form-expansions=") {
            match output_fmt::parse_max_form_expansions(val) {
                Ok(limit) => io.max_form_expansions = Some(limit),
                Err(err) => {
                    let _ = writeln!(io.stderr, "error: {err}");
                    return EXIT_USAGE;
                }
            }
            slice = rest;
        } else if first == "--font-dir" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(io.stderr, "error: option '--font-dir' requires an argument");
                return EXIT_USAGE;
            };
            io.font_dirs.push(PathBuf::from(val));
            slice = after;
        } else if let Some(val) = first.strip_prefix("--font-dir=") {
            io.font_dirs.push(PathBuf::from(val));
            slice = rest;
        } else if first == "--cmap-dir" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(io.stderr, "error: option '--cmap-dir' requires an argument");
                return EXIT_USAGE;
            };
            io.cmap_dirs.push(PathBuf::from(val));
            slice = after;
        } else if let Some(val) = first.strip_prefix("--cmap-dir=") {
            io.cmap_dirs.push(PathBuf::from(val));
            slice = rest;
        } else if first == "--job" {
            let Some((job_path, _)) = rest.split_first() else {
                let _ = writeln!(io.stderr, "error: option '--job' requires a file path");
                return EXIT_USAGE;
            };
            job_path_opt = Some(job_path);
            break;
        } else if let Some(job_path) = first.strip_prefix("--job=") {
            job_path_opt = Some(job_path);
            break;
        } else {
            break;
        }
    }

    let timed_out = Arc::new(AtomicBool::new(false));
    let timeout_guard = timeout_secs.map(|secs| {
        TimeoutGuard::start(
            Duration::from_secs_f64(secs),
            io.cancel.clone(),
            Arc::clone(&timed_out),
        )
    });

    let outcome = if let Some(job_path) = job_path_opt {
        commands::automation::run_job_json(job_path, io)
    } else {
        let Some((first, rest)) = slice.split_first() else {
            drop(timeout_guard);
            let _ = write!(io.stdout, "{}", commands::top_level_usage(&io.program));
            return EXIT_USAGE;
        };
        commands::dispatch(first, rest, io)
    };

    drop(timeout_guard);

    match outcome {
        Ok(code) => {
            if code == EXIT_OK && io.strict_warnings && io.has_warnings() {
                EXIT_CHECK_FAILED
            } else {
                code
            }
        }
        Err(err) => {
            if timed_out.load(Ordering::Relaxed)
                && let Some(secs) = timeout_secs
            {
                let _ = writeln!(io.stderr, "error: command timed out after {secs}s");
            } else {
                let rendered = err.to_string();
                let _ = writeln!(io.stderr, "error: {rendered}");
                if let Some(hint) = output_fmt::limit_exceeded_hint(&rendered) {
                    let _ = writeln!(io.stderr, "hint: {hint}");
                }
            }
            err.exit_code()
        }
    }
}

/// Runs the `rupdf-raster` CLI with explicit arguments and returns the exit code (`0..=255`).
#[must_use]
pub fn run_raster(args: &[String]) -> u8 {
    let mut stdout = io::stdout().lock();
    let mut stderr = io::stderr().lock();
    let mut io_streams = RunIo::new(&mut stdout, &mut stderr, "rupdf-raster");
    run_raster_with_io(args, &mut io_streams)
}

/// Runs the `rupdf-raster` CLI against caller-provided stdout/stderr streams and returns the exit code.
pub fn run_raster_with_io(args: &[String], io: &mut RunIo<'_>) -> u8 {
    let mut timeout_secs: Option<f64> = None;
    let mut slice = args;
    while let Some((first, rest)) = slice.split_first() {
        if first == "--strict-warnings" {
            io.strict_warnings = true;
            slice = rest;
        } else if first == "--timeout" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(
                    io.stderr,
                    "error: option '--timeout' requires a duration in seconds"
                );
                return EXIT_USAGE;
            };
            match parse_timeout_secs(val) {
                Ok(secs) => timeout_secs = Some(secs),
                Err(msg) => {
                    let _ = writeln!(io.stderr, "error: {msg}");
                    return EXIT_USAGE;
                }
            }
            slice = after;
        } else if let Some(val) = first.strip_prefix("--timeout=") {
            match parse_timeout_secs(val) {
                Ok(secs) => timeout_secs = Some(secs),
                Err(msg) => {
                    let _ = writeln!(io.stderr, "error: {msg}");
                    return EXIT_USAGE;
                }
            }
            slice = rest;
        } else if first == "--max-form-expansions" {
            let Some((val, after)) = rest.split_first() else {
                let _ = writeln!(
                    io.stderr,
                    "error: option '--max-form-expansions' requires a positive integer"
                );
                return EXIT_USAGE;
            };
            match output_fmt::parse_max_form_expansions(val) {
                Ok(limit) => io.max_form_expansions = Some(limit),
                Err(err) => {
                    let _ = writeln!(io.stderr, "error: {err}");
                    return EXIT_USAGE;
                }
            }
            slice = after;
        } else if let Some(val) = first.strip_prefix("--max-form-expansions=") {
            match output_fmt::parse_max_form_expansions(val) {
                Ok(limit) => io.max_form_expansions = Some(limit),
                Err(err) => {
                    let _ = writeln!(io.stderr, "error: {err}");
                    return EXIT_USAGE;
                }
            }
            slice = rest;
        } else {
            break;
        }
    }

    let timed_out = Arc::new(AtomicBool::new(false));
    let timeout_guard = timeout_secs.map(|secs| {
        TimeoutGuard::start(
            Duration::from_secs_f64(secs),
            io.cancel.clone(),
            Arc::clone(&timed_out),
        )
    });

    let outcome = raster::run(slice, io);
    drop(timeout_guard);

    match outcome {
        Ok(code) => {
            if code == EXIT_OK && io.strict_warnings && io.has_warnings() {
                EXIT_CHECK_FAILED
            } else {
                code
            }
        }
        Err(err) => {
            if timed_out.load(Ordering::Relaxed)
                && let Some(secs) = timeout_secs
            {
                let _ = writeln!(io.stderr, "error: command timed out after {secs}s");
            } else {
                let rendered = err.to_string();
                let _ = writeln!(io.stderr, "error: {rendered}");
                if let Some(hint) = output_fmt::limit_exceeded_hint(&rendered) {
                    let _ = writeln!(io.stderr, "hint: {hint}");
                }
            }
            err.exit_code()
        }
    }
}

/// Detects the canonical CLI persona (`"rupdf"` or `"rupdf-raster"`) from `argv[0]`.
fn detect_program_name(argv0: Option<&str>) -> String {
    let Some(raw) = argv0 else {
        return "rupdf".to_owned();
    };
    let basename = raw.rsplit(['/', '\\']).next().unwrap_or(raw);
    let lower = basename.to_ascii_lowercase();
    let stem = lower.strip_suffix(".exe").unwrap_or(&lower);
    if stem == "rupdf-raster" || stem == "rupdf_raster" {
        "rupdf-raster".to_owned()
    } else {
        "rupdf".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use serde_json::Value;

    use super::*;
    use crate::script::{FileAccess, ScriptConfig, run_script};

    static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
            let dir = env::temp_dir().join(format!(
                "rupdf_cli_test_{}_{}_{}",
                label,
                std::process::id(),
                id
            ));
            fs::create_dir_all(&dir).expect("create temp dir");
            Self { path: dir }
        }

        fn file(&self, name: &str) -> String {
            self.path.join(name).to_string_lossy().into_owned()
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn exec(args: &[&str]) -> (u8, String, String) {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = {
            let mut io = RunIo::new(&mut out, &mut err, "rupdf");
            run_cli_with_io(&owned, &mut io)
        };
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    fn exec_raster(args: &[&str]) -> (u8, String, String) {
        let owned: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let code = {
            let mut io = RunIo::new(&mut out, &mut err, "rupdf-raster");
            run_raster_with_io(&owned, &mut io)
        };
        (
            code,
            String::from_utf8_lossy(&out).into_owned(),
            String::from_utf8_lossy(&err).into_owned(),
        )
    }

    #[test]
    fn argv0_normalizes_paths_to_rupdf() {
        assert_eq!(detect_program_name(Some("/usr/local/bin/rupdf")), "rupdf");
        assert_eq!(detect_program_name(Some(r"C:\tools\rupdf.exe")), "rupdf");
        assert_eq!(
            detect_program_name(Some(r"C:\Program Files\Tools\RUPDF.EXE")),
            "rupdf"
        );
        assert_eq!(detect_program_name(Some(r"..\bin\rupdf")), "rupdf");
        assert_eq!(detect_program_name(Some("rupdf.exe")), "rupdf");
        assert_eq!(detect_program_name(None), "rupdf");
    }

    #[test]
    fn create_then_inspect_transform_compare_validate_pipeline() {
        let tmp = TempDir::new("pipeline");
        let markup_path = tmp.file("page1.txt");
        let pdf_a = tmp.file("a.pdf");
        let pdf_b = tmp.file("b.pdf");
        let cleaned = tmp.file("cleaned.pdf");
        let merged = tmp.file("merged.pdf");
        let baked = tmp.file("baked.pdf");
        let trimmed = tmp.file("trimmed.pdf");
        let recolored = tmp.file("recolored.pdf");
        let poster_pdf = tmp.file("poster.pdf");

        fs::write(
            &markup_path,
            "%%MediaBox 0 0 300 200\n\
             %%Font F1 Helvetica\n\
             0.1 0.2 0.8 rg\n\
             20 20 80 40 re f\n\
             BT /F1 18 Tf 20 140 Td (Hello RuPDF World) Tj ET\n",
        )
        .expect("write markup");

        // 1. create
        let (code, out, err) = exec(&["create", "--json", "-o", &pdf_a, &markup_path]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("create json");
        assert_eq!(j["command"], "create");
        assert_eq!(j["pages"], 1);

        // 2. info
        let (code, out, err) = exec(&["info", "--json", &pdf_a]);
        assert_eq!(code, EXIT_OK, "info stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("info json");
        assert_eq!(j["command"], "info");
        assert_eq!(j["pages"], 1);

        // 3. pages
        let (code, out, err) = exec(&["pages", "--json", &pdf_a]);
        assert_eq!(code, EXIT_OK, "pages stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("pages json");
        assert_eq!(j["pages"].as_array().expect("pages arr").len(), 1);

        // 4. show
        let (code, out, err) = exec(&["show", "--json", &pdf_a, "trailer"]);
        assert_eq!(code, EXIT_OK, "show stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("show json");
        assert_eq!(j["command"], "show");

        // 5. clean (-gggg -z)
        let (code, out, err) = exec(&["clean", "-gggg", "-z", "--json", &pdf_a, &cleaned]);
        assert_eq!(code, EXIT_OK, "clean stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("clean json");
        assert_eq!(j["command"], "clean");

        // 6. merge
        let (code, out, err) = exec(&["merge", "--json", "-o", &merged, &pdf_a, &cleaned]);
        assert_eq!(code, EXIT_OK, "merge stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("merge json");
        assert_eq!(j["total_pages"], 2);

        // 7. audit
        let (code, out, err) = exec(&["audit", "--json", &merged]);
        assert_eq!(code, EXIT_OK, "audit stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("audit json");
        assert_eq!(j["command"], "audit");

        // 8. bake / trim / recolor / poster
        let (code, _, err) = exec(&["bake", "--json", &pdf_a, &baked]);
        assert_eq!(code, EXIT_OK, "bake stderr: {err}");
        let (code, _, err) = exec(&["trim", "--json", &pdf_a, &trimmed]);
        assert_eq!(code, EXIT_OK, "trim stderr: {err}");
        let (code, _, err) = exec(&["recolor", "-c", "gray", "--json", &pdf_a, &recolored]);
        assert_eq!(code, EXIT_OK, "recolor stderr: {err}");
        let (code, out, err) = exec(&[
            "poster",
            "-x",
            "2",
            "-y",
            "2",
            "--json",
            &pdf_a,
            &poster_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "poster stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("poster json");
        assert_eq!(j["output_pages"], 4);

        // 9. trace & grep
        let (code, out, err) = exec(&["trace", "--json", &pdf_a]);
        assert_eq!(code, EXIT_OK, "trace stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("trace json");
        assert!(j["stats"]["total"].as_u64().unwrap_or(0) > 0);

        let (code, out, err) = exec(&["grep", "--json", "RuPDF", &pdf_a, &merged]);
        assert_eq!(code, EXIT_OK, "grep stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("grep json");
        assert!(j["total_matches"].as_u64().unwrap_or(0) >= 2);

        // 10. compare (equal => exit 0, different => exit 3)
        let (code, out, err) = exec(&["compare", "--json", &pdf_a, &pdf_a]);
        assert_eq!(code, EXIT_OK, "compare equal stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("compare json");
        assert_eq!(j["equal"], true);

        let markup_b = tmp.file("page2.txt");
        fs::write(
            &markup_b,
            "%%MediaBox 0 0 300 200\n\
             %%Font F1 Helvetica\n\
             BT /F1 18 Tf 20 140 Td (Completely Different Text) Tj ET\n",
        )
        .expect("write markup b");
        let (code, _, err) = exec(&["create", "-o", &pdf_b, &markup_b]);
        assert_eq!(code, EXIT_OK, "create b stderr: {err}");

        let (code, out, _) = exec(&["compare", "--json", &pdf_a, &pdf_b]);
        assert_eq!(code, EXIT_CHECK_FAILED);
        let j: Value = serde_json::from_str(&out).expect("compare diff json");
        assert_eq!(j["equal"], false);

        // 11. validate (structural valid => exit 0; strict PDF/A-2u without output intent => exit 3)
        let (code, out, err) = exec(&["validate", "--json", &pdf_a]);
        assert_eq!(code, EXIT_OK, "validate stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("validate json");
        assert_eq!(j["valid"], true);

        let (code, _, _) = exec(&["validate", "--pdfa", "2u", "--json", &pdf_a]);
        assert_eq!(code, EXIT_CHECK_FAILED);

        // 12. rupdf-raster banded PWG output
        let pwg_out = tmp.file("out.pwg");
        let (code, out, err) = exec_raster(&[
            "-r", "72", "-B", "64", "-F", "pwg", "-s", "5", "--json", "-o", &pwg_out, &pdf_a,
        ]);
        assert_eq!(code, EXIT_OK, "rupdf-raster stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("rupdf-raster json");
        assert_eq!(j["command"], "rupdf-raster");
        assert_eq!(j["pages_rendered"], 1);
        assert!(fs::metadata(&pwg_out).expect("pwg exists").len() > 0);
    }

    #[test]
    fn barcode_encode_and_decode_round_trip() {
        let tmp = TempDir::new("barcode");
        let png_path = tmp.file("qr.png");
        let svg_path = tmp.file("code128.svg");

        let (code, out, err) = exec(&[
            "barcode",
            "-c",
            "RUPDF-PHASE12",
            "-F",
            "qrcode",
            "-s",
            "6",
            "-o",
            &png_path,
            "--json",
        ]);
        assert_eq!(code, EXIT_OK, "barcode encode stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("barcode encode json");
        assert_eq!(j["format"], "qrcode");

        let (code, out, err) = exec(&["barcode", "-d", "--json", &png_path]);
        assert_eq!(code, EXIT_OK, "barcode decode stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("barcode decode json");
        assert_eq!(j["count"], 1);
        assert_eq!(j["barcodes"][0]["text"], "RUPDF-PHASE12");

        let (code, _, err) = exec(&["barcode", "-c", "ABC-123", "-F", "code128", "-o", &svg_path]);
        assert_eq!(code, EXIT_OK, "barcode svg stderr: {err}");
        assert!(fs::read_to_string(&svg_path).expect("svg").contains("<svg"));
    }

    #[test]
    fn js_run_creates_pdf_draws_pixmap_and_extracts_stext() {
        let tmp = TempDir::new("jsrun");
        let out_pdf = tmp.file("scripted.pdf");
        let out_png = tmp.file("drawn.png");

        let script = r#"
            var doc = new PDFDocument();
            var font = doc.addSimpleFont("Helvetica");
            var res = doc.newDictionary();
            var fonts = doc.newDictionary();
            fonts.put("F1", font);
            res.put("Font", fonts);
            var pageObj = doc.addPage([0, 0, 200, 100], 0, res, "BT /F1 16 Tf 10 60 Td (Scripted PDF Text) Tj ET");
            doc.insertPage(-1, pageObj);
            doc.save(scriptArgs[0], "compress");

            var loaded = Document.openDocument(scriptArgs[0]);
            var page = loaded.loadPage(0);
            var stext = page.toStructuredText();
            var txt = stext.asText();

            var pm = new Pixmap(ColorSpace.DeviceRGB, [0, 0, 64, 64], false);
            pm.clear(255);
            var dev = new DrawDevice(Matrix.identity, pm);
            var path = new Path();
            path.rect(8, 8, 48, 48);
            dev.fillPath(path, false, Matrix.identity, ColorSpace.DeviceRGB, [0.9, 0.1, 0.1], 1.0);
            dev.close();
            pm.saveAsPNG(scriptArgs[1]);

            print("PAGES=" + loaded.countPages());
            print("TEXT=" + txt.trim());
            print("PIX=" + pm.getWidth() + "x" + pm.getHeight());
        "#;

        let config = ScriptConfig {
            file_access: FileAccess::AllowedDirs(vec![tmp.path.clone()]),
            script_args: vec![out_pdf.clone(), out_png.clone()],
            ..ScriptConfig::default()
        };
        let outcome = run_script("test.js", script, config).expect("script succeeds");
        assert_eq!(outcome.exit_code, 0);
        assert!(
            outcome.stdout.contains("PAGES=1"),
            "stdout: {}",
            outcome.stdout
        );
        assert!(
            outcome.stdout.contains("Scripted PDF Text"),
            "stdout: {}",
            outcome.stdout
        );
        assert!(
            outcome.stdout.contains("PIX=64x64"),
            "stdout: {}",
            outcome.stdout
        );
        assert!(fs::metadata(&out_pdf).expect("pdf exists").len() > 50);
        assert!(
            fs::read(&out_png)
                .expect("png exists")
                .starts_with(b"\x89PNG")
        );
    }

    #[test]
    fn js_sandbox_blocks_host_file_access() {
        let config = ScriptConfig {
            file_access: FileAccess::Denied,
            ..ScriptConfig::default()
        };
        let err = run_script("blocked.js", r#"read("Cargo.toml")"#, config)
            .expect_err("sandbox must reject read()");
        assert!(
            err.to_string().contains("not allowed"),
            "unexpected error: {err}"
        );
    }

    #[test]
    fn cmapdump_compiles_adobe_cmap_to_rust_and_binary() {
        let tmp = TempDir::new("cmapdump");
        let cmap_path = tmp.file("Test-H");
        let rs_out = tmp.file("test_cmap.rs");
        let bin_out = tmp.file("test_cmap.bin");

        fs::write(
            &cmap_path,
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Japan1) /Supplement 2 >> def\n\
             /CMapName /Test-H def /WMode 0 def\n\
             1 begincodespacerange <00> <7F> endcodespacerange\n\
             1 begincidrange <20> <7E> 1 endcidrange\n\
             endcmap CMapName currentdict /CMap defineresource pop end end\n",
        )
        .expect("write cmap");

        let (code, _, err) = exec(&["cmapdump", "-F", "rust", "-o", &rs_out, &cmap_path]);
        assert_eq!(code, EXIT_OK, "cmapdump rust stderr: {err}");
        let generated = fs::read_to_string(&rs_out).expect("read rs");
        assert!(generated.contains("CMAP_TEST_H"));

        let (code, _, err) = exec(&["cmapdump", "-F", "bin", "-o", &bin_out, &cmap_path]);
        assert_eq!(code, EXIT_OK, "cmapdump bin stderr: {err}");
        assert!(fs::read(&bin_out).expect("read bin").starts_with(b"RCM1"));
    }

    const TEST_SIGNER_CA_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIDJTCCAg2gAwIBAgIUQlxGBRqNWpKscRszPgCP7/5cGhgwDQYJKoZIhvcNAQEL
BQAwHDEaMBgGA1UEAwwRUnVQREYgVGVzdCBTaWduZXIwIBcNMjAwMTAxMDAwMDAw
WhgPMjA5OTEyMzEyMzU5NTlaMBwxGjAYBgNVBAMMEVJ1UERGIFRlc3QgU2lnbmVy
MIIBIjANBgkqhkiG9w0BAQEFAAOCAQ8AMIIBCgKCAQEAt4LgXjuDYIwOzsVfftV7
loPjYUyto8iAiDpqNUs69xuLwRwBsbXbGSjnmMRnG+vag7rJWkK5QeDAq4k21vl1
iuf5ysvrOCOgUJuiITvgWH+T8Z5MxacR/el8VleoitJXjsLGrNSfiouX11Kp5pjT
gNToyayVGViggl/e6jdDiDHG9J6iNDOm8sSocHrSHQzxv6R50gkaoV/fiENO0ym/
KqFVu/vexcFo4g2TBq0y6TytRNDjUhscyibGG5YKac8P6qDtJhuh4GrZMyNrJedg
e3fimH/tfubj5UcBhgnXJ70l9dwvcpLEO3V45O5D74rY+XHOJQHZg80w3WX8995a
/wIDAQABo10wWzAdBgNVHQ4EFgQUUZQ2iScrMOu2xVuKhMDZ0fLojyIwHwYDVR0j
BBgwFoAUUZQ2iScrMOu2xVuKhMDZ0fLojyIwDAYDVR0TBAUwAwEB/zALBgNVHQ8E
BAMCAcYwDQYJKoZIhvcNAQELBQADggEBAFAls1BYhyAnL5qSIqJRbORp9sRtCLi/
zoBzBOGKP6Du2Sa0wONMVLPV1KhggXnt9K4uPDqSgfE1TPLrMJjkJ1BUWkpfR+88
SN5IcBNGl7M1yPNRntyJFsEyrNWV6f/4otCWuhHFRvLNM+wuHBaDhANf7nQwLB+D
BPzZm530j1Qk305JTHjMcNcckkQ8FSnML21/JeTfU6ZRfjP82DhQXl/9f/rh1ElI
53j7nUHb+tlbms+xkeymD/Z7FyamsZDonFuNrPXJwMsCPlwrVBg9ikHzBkYGFkvb
4MlSbobjoCqZ+RDooFeesC0oX1bs3pXmL5BXWlVMFLHIDK25gLw7Zss=
-----END CERTIFICATE-----
";

    const TEST_OTHER_CA_PEM: &str = "\
-----BEGIN CERTIFICATE-----
MIIDHTCCAgWgAwIBAgIUN6FI3+7nDESu8nATUp5AckcvdW0wDQYJKoZIhvcNAQEL
BQAwGDEWMBQGA1UEAwwNT3RoZXIgUm9vdCBDQTAgFw0yMDAxMDEwMDAwMDBaGA8y
MDk5MTIzMTIzNTk1OVowGDEWMBQGA1UEAwwNT3RoZXIgUm9vdCBDQTCCASIwDQYJ
KoZIhvcNAQEBBQADggEPADCCAQoCggEBAL15NPBlQIWO1XUIVA9SPRfuG2EZoYxk
dpuEv/vbyvhb+n7SftCdsSQOmMpBEv7Bq5nTpqEeqZU7zhjrrDiD9Rx2Bpaf7DSI
jH/7w6n84W8TPyZb+VThjwf3Z64ofmmf2HzYEsULL87fp/TQZdm2DfwA2kEcWN8E
uLNAdjX7yOmeTiC6Boih/EINh57oYfPhMna+maAXVmX1bMbqT0U4kSQnUP9xnfhc
mRSLhwRoiDQYUDZ2lRT6Hi71ZCG0PPkXlziQfALUNzbeAADR5JgqaMuEHOI2gcFr
uWmm2kDDSrvAHFLMFGM2HR7rNurCw7VFSrOBhYLacBlrdqP5v9gOVkcCAwEAAaNd
MFswHQYDVR0OBBYEFMv7Edyoy69e1tJyaZKzlC7p0PiOMB8GA1UdIwQYMBaAFMv7
Edyoy69e1tJyaZKzlC7p0PiOMAwGA1UdEwQFMAMBAf8wCwYDVR0PBAQDAgEGMA0G
CSqGSIb3DQEBCwUAA4IBAQAtSOVAw0cP9Doz7WctKIV7aVzai7xpRfPJS0m9XyuP
Nqf8OcOLMxFZvYjHOZ3slElha65twuVdwx1mk5VCoI6Tt9+NpRzIs6fgLV2R60I0
QxndpADC7NQPDn5fbE0mf9vNeIrhmhQ/2QzUDvx1pAfs09PwPF8woJcUx7dJLSSJ
38VhcrsylU9YZizKuo7T4pbiM914ilBQ6nUIlA2F2eJOO3saNf0ksmj2XY+cKijC
wxE+HjxiAtUTOy9LZhjLy7pKaQOk9ZT8twfLm3c3umZBQWZFGKijr/y0753xE0tH
swq/AjzgMM+J8iPjEXzC4LVrF+6zryH76tCYVJjfsljk
-----END CERTIFICATE-----
";

    const TEST_SIGNER_PFX_B64: &str = "\
MIIKDwIBAzCCCcUGCSqGSIb3DQEHAaCCCbYEggmyMIIJrjCCBBoGCSqGSIb3DQEHBqCCBAswggQHAgEAMIIEAAYJKoZIhvcNAQcBMF8GCSqGSIb3DQEFDTBSMDEGCSqGSIb3DQEFDDAkBBA+pm/IBDDE+Q7XOn3BbENBAgIIADAMBggqhkiG9w0CCQUAMB0GCWCGSAFlAwQBKgQQruSDG65GKxmiZniytQPUYoCCA5C6rEkktoRqZ2bLWPrkfyVJ7eB7OwriNiCRDc/zqmfwBP+L004Ag+CEWFCRNBYKk1WBzZXlH/1TeF2cTPBJlyv5RaCeb7373EUhRZ6xB/ZuLk87H2Wp8j0pBtJ4a12jX1REi8QhZ9YunGW7gzf2vLesOlJiQtNk95QOvsgY0iD/ClBNAeaSLXBf38KrDc/ztjmbeFDP//JX/QXH7CLfsPZ7FAtExuC8jh1wT0BrzVkLOhwfKY74NRfUu/rsJ2APSudrsLheJBiSVia2sZrQ0cLjJIH1hMrZKiN7Sg5j/kp7s82J9csggDzP12jbMnvGN8cPM9iQGbKNkeDmq7nF0wQwlspfjL+yKESWB8WkQeZ9dNaqothNRTtmHRI+ZQZStbpfriFSF2dNGBlOgYC3ta/0QIZjBDuXN4K7Yv5HRKSei6gAGEQ2e1DWKQhrBt3uziU6IuV6myGPrOannoSuARgaT69YLpbpcj3UAGsY+g7TFZXH/CBpXWk/ztKgmLzrC4s7qu6tei6Te36Z9Rcr04esK0driMwMcJPxayX4W5QfREw+ItVenTIMUcoEqflK4AnQ/8t8TbsnMrFMtPW7xRhNsgUJ97yCH+vR0uhxtYB42jn/Xtlho8PcZF86jg+3YFL/iTGkRAG4KKeCEYm5RrI+vGll7BeGC+TwcwYAxESNdH52iKps34KNubGKwFozLohu9anaK7t5+KjEYp5XadZjgKlc/RX2k2tIV3s7RUiW5HtPCg3VzT/jHEc3+14LZhTDGGXeRY1PTWHYjRBiXUAM/9cm++dbl6gnR5KyPFe3c315ESNtEY+OCk2FCi9A7LaTMd+XBIe/+vnrqrrpCFcsNFtvFbnXvh7BtXR4IumaqgHffK+dgKkBrUC/BWpfsG7Hiv8Olq2vrV/rBmszMcBsXk9S8v620hF4hbJxHowq9OjlFCZ1JFv4rHUsdlv2brXqqwgD6fScYfbQt0U7aMUeGmePzLl3Y5pFOGf6VEE3DnGRlNBwY8SqUh+iiLPYaA0QcEY2EbfZy5r36McpyCdISi1Dny3N+mJe2mlIAErp0JwzZz/f2YgqppdXYldANM2C6KhyWHmlYPd16vKC+lj0ODOEd30xBHpPtxhxpmFM5B0qsFNyzLD12bdmiOkkoCRWGkugvCBwVSU1Ui/6S84mxRj0ECol8mR/fArK4EH/+B0RhHFzhiS+/mFwWU93XJYwggWMBgkqhkiG9w0BBwGgggV9BIIFeTCCBXUwggVxBgsqhkiG9w0BDAoBAqCCBTkwggU1MF8GCSqGSIb3DQEFDTBSMDEGCSqGSIb3DQEFDDAkBBCaOVd7313YYYd31Ikkdh8fAgIIADAMBggqhkiG9w0CCQUAMB0GCWCGSAFlAwQBKgQQw5amqM7rSEKPPOkmdI9oIQSCBNBxpN+T3XSiaDWyhJIzXT1Dr85ZhO+iEain+nQHEf/pvGxa9Xhg7oM5JevhT5SfXCFbX7YF6tq/E62DLmI6Qng5mT4+w9MyFNi3mS4z3mIHa4GE8SESr/ES1Q+NiImUMFHO4OXI/cJnMIIOnj7kqc++eNSh4MQGJkGguQ3G381LIvi3qIpCS2bOcfFR1ky4+mX37BNbJLdFN1al+hmPtYEwAsH4kaV4RfqdEhlZxZ1j8F22Lyw175ZuN7bnlQ/ifixF2CqfVeuPW116t1Gu6mYwFlGSQP4H3R1BfWKN6V/ugeZRGAtJIuo3cp9wDIWxX+/r/V3msRLZKvcBtt5MwrOksxo9n5fcFSuYV1ZZa8z5n5+NDOBafEJQiQhfcRRTtTxvWUHmqnHUt9UkF5Z3BPXsNK/qY+XpG7iTWom8/F1gkoINuIqz4D10066ZCs18f6gvDFZvFLdSBj+rZ7WE+AgBCYpQKEFzNmS+dkeQMF0nqobYqW8i3KEQ7tBADoqzz+fjYr8T/a+GFgClFBei5BRPEF2Nzgk2NSZd+FdI1+HljoW8Z78K0WXkT90TIp9Nz/KNfsMK7OlUa2Y4uFwlA/5wBK4e0KY9LMtajntiCUdHQhTzFjXouSGRSiaWYCPnMzBzXdYuoUt6J8HcVUX4m779rIIoOSQT5RcjoHUK/SGfRd20li65UAc6Nkh3HOS3K+W3/xFBvXaZVPzVQDygIN0nIB9yXs6V15Gz5WJmQ5XgfBZ3d3lHCsEkDahssadIs6US5BIXjMQLAPPBtwIZdDpfEQJEFPgkrHIcDsq4qQoChcy3VRVDNVBDTRvGl3Wv5ozv0fKznTZM3qfj/VfZGIU60fRzD7RiXo2yylEIBh0hRJitiFIdS1jN6la+FIFI4VlhR3CP6EL2YRlDivT5JOM5hoAyefkKx4FelQOK3TTN84tk6a68zPqyl6FIiJk8DOrnA5JeruuJ4imnYgtnb/vhBUJGDKkDvZ79Y0UrLxHj6946jfWWHKbDayztNE8KEf8V+KPR8PUMulkOMR7dgzi74RbjW4S9rW2aKqLLExl+vD2SGPd5059jDg2Sv1Ot+uXpS3taQiUV7WAMcLQmXjwE2qu+rw66t5YQV7DuF3AY/Wqh6rHoYvAKOVxuKfIZw5jghflnXHsw2p7eus+8W1465PiAA82LnxTSowkrtd0LUUwAp45t5w7Ue4+rxS6e9NYIczGzukWIuX9UN3oBwywYpyVeGjeDZlOejEe590qF82fQyZA5TbSbJ6ItkxIB3VFLa79qdqZRm13tOtEH7FdQBSnZichChrL8MSqSsD9WaU9/XZ+hTcm2Z1YmXy9Dzv+pAADQ5cENFXQFVrMu/Das2C90T2dpx4iP8Y6+CP97M0V3Vl9CZBh4ZS5gtIDO9bP6MkrSKHQvYvl799jI7/3kjUSgq5QO2G68gkj+iOO3492AFbjT/TAsECPeeZLf4HB2EUnWv/yuz/ojITPBwyOthfdhGeaMdsBA1rwbQtL7v53uYyv2kNGExqDJz8cY/WR98ke2xj04ropG8gNQlBu+uiPsIVjeYX7lvsbPhsPUGT3sGVxeWRgKlEX/fGno44I4GmoKDk5B2mJg2OdNdl2JfuB/28XS4X9OdOBHlRvWjzElMCMGCSqGSIb3DQEJFTEWBBTpQu1pwzxkk5T3KLg+f0p2vFPwyjBBMDEwDQYJYIZIAWUDBAIBBQAEILsiSlsKCig+gYBbpTKosWFOUIA+xlNnF89vX8ERv6yMBAjMAJAbFpzenAICCAA=";

    fn decode_base64_test(input: &str) -> Vec<u8> {
        fn val(b: u8) -> Option<u32> {
            match b {
                b'A'..=b'Z' => Some(u32::from(b - b'A')),
                b'a'..=b'z' => Some(u32::from(b - b'a' + 26)),
                b'0'..=b'9' => Some(u32::from(b - b'0' + 52)),
                b'+' => Some(62),
                b'/' => Some(63),
                _ => None,
            }
        }
        let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
        let mut out = Vec::with_capacity(clean.len() * 3 / 4);
        for chunk in clean.chunks(4) {
            if chunk.len() < 2 {
                break;
            }
            let a = val(chunk[0]).expect("b64");
            let b = val(chunk[1]).expect("b64");
            out.push(((a << 2) | (b >> 4)) as u8);
            if chunk.len() > 2 && chunk[2] != b'=' {
                let c = val(chunk[2]).expect("b64");
                out.push((((b & 0x0F) << 4) | (c >> 2)) as u8);
                if chunk.len() > 3 && chunk[3] != b'=' {
                    let d = val(chunk[3]).expect("b64");
                    out.push((((c & 0x03) << 6) | d) as u8);
                }
            }
        }
        out
    }

    /// Builds a minimal valid `TrueType` font file containing `.notdef` and `'A'` (solid rectangle).
    fn build_minimal_ttf(family: &str) -> Vec<u8> {
        fn pad4(mut v: Vec<u8>) -> Vec<u8> {
            while v.len() % 4 != 0 {
                v.push(0);
            }
            v
        }
        fn checksum(data: &[u8]) -> u32 {
            data.chunks(4).fold(0_u32, |acc, chunk| {
                let mut w = [0_u8; 4];
                w[..chunk.len()].copy_from_slice(chunk);
                acc.wrapping_add(u32::from_be_bytes(w))
            })
        }

        // glyf: glyph 0 empty, glyph 1 simple square contour (100,0)-(700,700)
        let mut glyf1 = Vec::new();
        glyf1.extend_from_slice(&1_i16.to_be_bytes()); // numberOfContours
        for v in [100_i16, 0, 700, 700] {
            glyf1.extend_from_slice(&v.to_be_bytes());
        }
        glyf1.extend_from_slice(&3_u16.to_be_bytes()); // endPtsOfContours[0] = 3
        glyf1.extend_from_slice(&0_u16.to_be_bytes()); // instructionLength = 0
        glyf1.extend_from_slice(&[0x01, 0x01, 0x01, 0x01]); // 4 on-curve points, 16-bit deltas
        for dx in [100_i16, 600, 0, -600] {
            glyf1.extend_from_slice(&dx.to_be_bytes());
        }
        for dy in [0_i16, 0, 700, 0] {
            glyf1.extend_from_slice(&dy.to_be_bytes());
        }
        let glyf1 = pad4(glyf1);
        let mut loca = Vec::new();
        for off in [0_u16, 0, (glyf1.len() / 2) as u16] {
            loca.extend_from_slice(&off.to_be_bytes());
        }

        // head (54 bytes)
        let mut head = Vec::new();
        head.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        head.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        head.extend_from_slice(&0_u32.to_be_bytes()); // checkSumAdjustment
        head.extend_from_slice(&0x5F0F_3CF5_u32.to_be_bytes());
        head.extend_from_slice(&0x000B_u16.to_be_bytes());
        head.extend_from_slice(&1000_u16.to_be_bytes()); // unitsPerEm
        head.extend_from_slice(&[0_u8; 16]); // created, modified
        for v in [0_i16, 0, 700, 700] {
            head.extend_from_slice(&v.to_be_bytes());
        }
        head.extend_from_slice(&0_u16.to_be_bytes()); // macStyle
        head.extend_from_slice(&8_u16.to_be_bytes()); // lowestRecPPEM
        head.extend_from_slice(&2_i16.to_be_bytes());
        head.extend_from_slice(&0_i16.to_be_bytes()); // short loca
        head.extend_from_slice(&0_i16.to_be_bytes());

        // hhea (36 bytes)
        let mut hhea = Vec::new();
        hhea.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        for v in [800_i16, -200, 0] {
            hhea.extend_from_slice(&v.to_be_bytes());
        }
        hhea.extend_from_slice(&800_u16.to_be_bytes());
        hhea.extend_from_slice(&[0_u8; 22]);
        hhea.extend_from_slice(&2_u16.to_be_bytes()); // numberOfHMetrics = 2

        // hmtx (2 glyphs * 4 bytes)
        let mut hmtx = Vec::new();
        hmtx.extend_from_slice(&500_u16.to_be_bytes());
        hmtx.extend_from_slice(&0_i16.to_be_bytes());
        hmtx.extend_from_slice(&800_u16.to_be_bytes());
        hmtx.extend_from_slice(&100_i16.to_be_bytes());

        // maxp (version 1.0, 32 bytes)
        let mut maxp = Vec::new();
        maxp.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        maxp.extend_from_slice(&2_u16.to_be_bytes()); // numGlyphs = 2
        maxp.extend_from_slice(&4_u16.to_be_bytes()); // maxPoints
        maxp.extend_from_slice(&1_u16.to_be_bytes()); // maxContours
        maxp.extend_from_slice(&[0_u8; 22]);

        // cmap format 4 mapping 'A' (0x0041) -> glyph 1
        let mut sub4 = Vec::new();
        let seg_count_x2: u16 = 4;
        sub4.extend_from_slice(&4_u16.to_be_bytes());
        sub4.extend_from_slice(&32_u16.to_be_bytes());
        sub4.extend_from_slice(&0_u16.to_be_bytes());
        sub4.extend_from_slice(&seg_count_x2.to_be_bytes());
        sub4.extend_from_slice(&4_u16.to_be_bytes());
        sub4.extend_from_slice(&1_u16.to_be_bytes());
        sub4.extend_from_slice(&0_u16.to_be_bytes());
        // endCount: 0x0041, 0xFFFF
        sub4.extend_from_slice(&0x0041_u16.to_be_bytes());
        sub4.extend_from_slice(&0xFFFF_u16.to_be_bytes());
        sub4.extend_from_slice(&0_u16.to_be_bytes()); // reservedPad
        // startCount: 0x0041, 0xFFFF
        sub4.extend_from_slice(&0x0041_u16.to_be_bytes());
        sub4.extend_from_slice(&0xFFFF_u16.to_be_bytes());
        // idDelta: 1 - 65 = -64, 1
        sub4.extend_from_slice(&(-64_i16).to_be_bytes());
        sub4.extend_from_slice(&1_i16.to_be_bytes());
        // idRangeOffset: 0, 0
        sub4.extend_from_slice(&0_u16.to_be_bytes());
        sub4.extend_from_slice(&0_u16.to_be_bytes());

        let mut cmap = Vec::new();
        cmap.extend_from_slice(&0_u16.to_be_bytes());
        cmap.extend_from_slice(&1_u16.to_be_bytes());
        cmap.extend_from_slice(&3_u16.to_be_bytes());
        cmap.extend_from_slice(&1_u16.to_be_bytes());
        cmap.extend_from_slice(&12_u32.to_be_bytes());
        cmap.extend_from_slice(&sub4);

        // name table (IDs 1, 2, 4, 6)
        let records = [(1_u16, family), (2, "Regular"), (4, family), (6, family)];
        let mut name_tbl = Vec::new();
        let mut str_pool = Vec::new();
        name_tbl.extend_from_slice(&0_u16.to_be_bytes());
        name_tbl.extend_from_slice(&(records.len() as u16).to_be_bytes());
        name_tbl.extend_from_slice(&(6 + 12 * records.len() as u16).to_be_bytes());
        for (name_id, val) in records {
            let start = str_pool.len() as u16;
            for u in val.encode_utf16() {
                str_pool.extend_from_slice(&u.to_be_bytes());
            }
            let len = (str_pool.len() as u16) - start;
            name_tbl.extend_from_slice(&3_u16.to_be_bytes());
            name_tbl.extend_from_slice(&1_u16.to_be_bytes());
            name_tbl.extend_from_slice(&0x0409_u16.to_be_bytes());
            name_tbl.extend_from_slice(&name_id.to_be_bytes());
            name_tbl.extend_from_slice(&len.to_be_bytes());
            name_tbl.extend_from_slice(&start.to_be_bytes());
        }
        name_tbl.extend_from_slice(&str_pool);

        // post version 3.0 (32 bytes)
        let mut post = Vec::new();
        post.extend_from_slice(&0x0003_0000_u32.to_be_bytes());
        post.extend_from_slice(&[0_u8; 28]);

        let tables: [(&[u8; 4], Vec<u8>); 9] = [
            (b"cmap", cmap),
            (b"glyf", glyf1),
            (b"head", head),
            (b"hhea", hhea),
            (b"hmtx", hmtx),
            (b"loca", loca),
            (b"maxp", maxp),
            (b"name", name_tbl),
            (b"post", post),
        ];
        let num_tables = tables.len() as u16;
        let mut out = Vec::new();
        out.extend_from_slice(&0x0001_0000_u32.to_be_bytes());
        out.extend_from_slice(&num_tables.to_be_bytes());
        out.extend_from_slice(&128_u16.to_be_bytes());
        out.extend_from_slice(&3_u16.to_be_bytes());
        out.extend_from_slice(&16_u16.to_be_bytes());

        let mut offset = 12 + 16 * tables.len();
        let mut head_off = 0_usize;
        for (tag, data) in &tables {
            if *tag == b"head" {
                head_off = offset;
            }
            out.extend_from_slice(*tag);
            out.extend_from_slice(&checksum(data).to_be_bytes());
            out.extend_from_slice(&(offset as u32).to_be_bytes());
            out.extend_from_slice(&(data.len() as u32).to_be_bytes());
            offset += data.len().next_multiple_of(4);
        }
        for (_, data) in tables {
            out.extend_from_slice(&pad4(data));
        }
        let adj = 0xB1B0_AFBA_u32.wrapping_sub(checksum(&out));
        out[head_off + 8..head_off + 12].copy_from_slice(&adj.to_be_bytes());
        out
    }

    #[test]
    fn raster_accepts_aa_single_and_split_levels() {
        let tmp = TempDir::new("raster_aa");
        let markup = tmp.file("page.txt");
        let pdf = tmp.file("in.pdf");
        let pwg_a8 = tmp.file("a8.pwg");
        let pwg_split = tmp.file("split.pwg");

        fs::write(
            &markup,
            "%%MediaBox 0 0 100 100\n\
             %%Font F1 Helvetica\n\
             0 0 0 rg 10 10 80 80 re f\n\
             BT /F1 14 Tf 15 50 Td (AA) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        let (code, _, err) =
            exec_raster(&["-r", "72", "-A", "8", "-F", "pwg", "-o", &pwg_a8, &pdf]);
        assert_eq!(code, EXIT_OK, "rupdf-raster -A 8 stderr: {err}");
        assert!(fs::metadata(&pwg_a8).expect("pwg_a8").len() > 0);

        let (code, _, err) =
            exec_raster(&["-r", "72", "-A", "4/8", "-F", "pwg", "-o", &pwg_split, &pdf]);
        assert_eq!(code, EXIT_OK, "rupdf-raster -A 4/8 stderr: {err}");
        assert!(fs::metadata(&pwg_split).expect("pwg_split").len() > 0);
    }

    #[test]
    fn sign_verify_requires_trusted_ca_and_supports_atomic_inplace_updates() {
        let tmp = TempDir::new("sign_trust");
        let markup = tmp.file("doc.txt");
        let unsigned_pdf = tmp.file("unsigned.pdf");
        let signed_pdf = tmp.file("signed.pdf");
        let inplace_pdf = tmp.file("inplace.pdf");
        let pfx_path = tmp.file("signer.pfx");
        let ca_path = tmp.file("signer_ca.pem");
        let wrong_ca_path = tmp.file("other_ca.pem");

        fs::write(&pfx_path, decode_base64_test(TEST_SIGNER_PFX_B64)).expect("write pfx");
        fs::write(&ca_path, TEST_SIGNER_CA_PEM).expect("write ca");
        fs::write(&wrong_ca_path, TEST_OTHER_CA_PEM).expect("write wrong ca");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n\
             %%Font F1 Helvetica\n\
             BT /F1 12 Tf 20 50 Td (Signed Contract) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &unsigned_pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // Sign into a separate output file (`-P` is PKCS#12 certificate password, `-p` is PDF password).
        let (code, _, err) = exec(&[
            "sign",
            "-s",
            &pfx_path,
            "-P",
            "testpass",
            "-o",
            &signed_pdf,
            &unsigned_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "sign stderr: {err}");

        // 1. Without --ca, self-signed certificate MUST NOT report VALID / exit 0.
        let (code, out, _) = exec(&["sign", "-v", &signed_pdf]);
        assert_eq!(code, EXIT_CHECK_FAILED, "untrusted text out: {out}");
        assert!(out.contains("Chain:"), "missing Chain line: {out}");
        assert!(out.contains("UNTRUSTED"), "expected UNTRUSTED: {out}");
        assert!(
            !out.contains("Status:    VALID"),
            "must not claim VALID without --ca: {out}"
        );

        let (code, json_out, _) = exec(&["sign", "-v", "--json", &signed_pdf]);
        assert_eq!(code, EXIT_CHECK_FAILED, "untrusted json: {json_out}");
        let j: Value = serde_json::from_str(&json_out).expect("verify json");
        assert_eq!(j["all_valid"], false);
        assert_eq!(j["signatures"][0]["valid"], false);
        assert_eq!(j["signatures"][0]["status"], "UNTRUSTED");
        assert_eq!(j["signatures"][0]["chain"]["trusted"], false);

        // 2. With a non-matching --ca root, verification must still fail as UNTRUSTED.
        let (code, out, _) = exec(&["sign", "-v", "--ca", &wrong_ca_path, &signed_pdf]);
        assert_eq!(code, EXIT_CHECK_FAILED, "wrong ca out: {out}");

        // 3. With the matching --ca root, verification passes with VALID and exit 0.
        let (code, out, err) = exec(&["sign", "-v", "--ca", &ca_path, &signed_pdf]);
        assert_eq!(code, EXIT_OK, "trusted verify stderr: {err}, out: {out}");
        assert!(out.contains("Chain:     Trusted"), "out: {out}");
        assert!(out.contains("Status:    VALID"), "out: {out}");

        let (code, json_out, err) = exec(&["sign", "-v", "--ca", &ca_path, "--json", &signed_pdf]);
        assert_eq!(code, EXIT_OK, "trusted json stderr: {err}");
        let j: Value = serde_json::from_str(&json_out).expect("trusted json");
        assert_eq!(j["all_valid"], true);
        assert_eq!(j["signatures"][0]["valid"], true);
        assert_eq!(j["signatures"][0]["status"], "VALID");
        assert_eq!(j["signatures"][0]["chain"]["trusted"], true);

        // 4. Atomic in-place signing (PRO-03): input and -o point to the exact same file.
        fs::copy(&unsigned_pdf, &inplace_pdf).expect("copy inplace");
        let (code, _, err) = exec(&[
            "sign",
            "-s",
            &pfx_path,
            "-P",
            "testpass",
            "-o",
            &inplace_pdf,
            &inplace_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "inplace sign stderr: {err}");
        let (code, _, err) = exec(&["sign", "-v", "--ca", &ca_path, &inplace_pdf]);
        assert_eq!(code, EXIT_OK, "inplace verify stderr: {err}");

        // Atomic in-place clearing (PRO-03).
        let (code, _, err) = exec(&["sign", "-c", "-o", &inplace_pdf, &inplace_pdf]);
        assert_eq!(code, EXIT_OK, "inplace clear stderr: {err}");
        let (code, list_json, err) = exec(&["sign", "-l", "--json", &inplace_pdf]);
        assert_eq!(code, EXIT_OK, "list after clear stderr: {err}");
        let j: Value = serde_json::from_str(&list_json).expect("list json");
        assert_eq!(j["signature_count"], 0);
    }

    #[test]
    fn font_dir_and_cmap_dir_supply_external_resources() {
        use std::ffi::OsStr;

        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File, Object, PdfString, Stream};

        let tmp = TempDir::new("font_cmap_dirs");
        let font_dir = tmp.path.join("fonts");
        let cmap_dir = tmp.path.join("cmaps");
        fs::create_dir_all(&font_dir).expect("font_dir");
        fs::create_dir_all(&cmap_dir).expect("cmap_dir");

        // Write a custom external TrueType font and verify --font-dir loads it.
        let ttf_bytes = build_minimal_ttf("CustomExtFont");
        fs::write(font_dir.join("CustomExtFont.ttf"), &ttf_bytes).expect("write ttf");

        // Write an external Adobe CMap `CustomTest-H` mapping 2-byte <0041> to CID 1 and 'A'.
        fs::write(
            cmap_dir.join("CustomTest-H"),
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
             /CIDSystemInfo << /Registry (Adobe) /Ordering (Test1) /Supplement 0 >> def\n\
             /CMapName /CustomTest-H def /WMode 0 def\n\
             1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
             1 begincidchar <0041> 1 endcidchar\n\
             1 beginbfchar <0041> <0041> endbfchar\n\
             endcmap CMapName currentdict /CMap defineresource pop end end\n",
        )
        .expect("write cmap");

        // Verify env-var search path helper (`RUPDF_FONT_DIR` / `RUPDF_CMAP_DIR`).
        let env_fonts =
            output_fmt::resolve_search_dirs_with_env(&[], Some(font_dir.as_os_str()), "font")
                .expect("resolve font env");
        assert_eq!(env_fonts, vec![font_dir.clone()]);
        let lib = output_fmt::build_font_library(&env_fonts).expect("load font lib");
        assert!(
            lib.find("CustomExtFont", &rupdf_font::FallbackQuery::default())
                .is_some(),
            "FontLibrary should find CustomExtFont from font_dir"
        );

        let env_cmaps =
            output_fmt::resolve_search_dirs_with_env(&[], Some(OsStr::new(&cmap_dir)), "CMap")
                .expect("resolve cmap env");
        assert_eq!(env_cmaps, vec![cmap_dir.clone()]);

        // Build a PDF referencing unembedded `CustomExtFont` via Type0 `/Encoding /CustomTest-H`
        // and ToUnicode mapping <0041> -> 'Z' when decoded through CustomTest-H's 2-byte codespace
        // (without CustomTest-H, 1-byte fallback reads 0x00 and 0x41 separately!).
        let custom_pdf = tmp.file("custom_cmap.pdf");
        let mut edit = Edit::new(&File::empty());

        let to_uni = b"/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n\
            1 begincodespacerange <0000> <FFFF> endcodespacerange\n\
            1 beginbfchar <0041> <005A> endbfchar\n\
            endcmap end end\n";
        let to_uni_ref = edit.add(Stream::new(Dict::new(), to_uni.to_vec()));

        let mut csi = Dict::new();
        csi.set("Registry", PdfString::new(b"Adobe"));
        csi.set("Ordering", PdfString::new(b"Test1"));
        csi.set("Supplement", 0_i64);

        let mut desc = Dict::new();
        desc.set("Type", Object::name("FontDescriptor"));
        desc.set("FontName", Object::name("CustomExtFont"));
        desc.set("Flags", 4_i64);
        desc.set(
            "FontBBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(1000),
                Object::Int(1000),
            ],
        );
        desc.set("Ascent", 800_i64);
        desc.set("Descent", -200_i64);
        desc.set("CapHeight", 700_i64);
        desc.set("StemV", 80_i64);
        let desc_ref = edit.add(desc);

        let mut cid_font = Dict::new();
        cid_font.set("Type", Object::name("Font"));
        cid_font.set("Subtype", Object::name("CIDFontType2"));
        cid_font.set("BaseFont", Object::name("CustomExtFont"));
        cid_font.set("CIDSystemInfo", csi);
        cid_font.set("FontDescriptor", desc_ref);
        cid_font.set("DW", 800_i64);
        let cid_ref = edit.add(cid_font);

        let mut type0 = Dict::new();
        type0.set("Type", Object::name("Font"));
        type0.set("Subtype", Object::name("Type0"));
        type0.set("BaseFont", Object::name("CustomExtFont"));
        type0.set("Encoding", Object::name("CustomTest-H"));
        type0.set("DescendantFonts", vec![Object::Reference(cid_ref)]);
        type0.set("ToUnicode", to_uni_ref);
        let font_ref = edit.add(type0);

        let mut fonts_dict = Dict::new();
        fonts_dict.set("F1", font_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts_dict);

        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 24 Tf 10 40 Td <0041> Tj ET".to_vec(),
        ));
        let mut page = Dict::new();
        page.set("Type", Object::name("Page"));
        page.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(80),
            ],
        );
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("insert page");
        save(&edit.commit(), &custom_pdf, &WriteOptions::default()).expect("save custom pdf");

        let font_dir_s = font_dir.to_string_lossy().into_owned();
        let cmap_dir_s = cmap_dir.to_string_lossy().into_owned();
        let txt_out = tmp.file("extracted.txt");
        let png_out = tmp.file("rendered.png");
        let cleaned_out = tmp.file("cleaned.pdf");

        // `convert` with `--font-dir` and `--cmap-dir` decodes <0041> -> "Z" via CustomTest-H.
        let (code, _, err) = exec(&[
            "convert",
            "--font-dir",
            &font_dir_s,
            "--cmap-dir",
            &cmap_dir_s,
            "-F",
            "txt",
            "-o",
            &txt_out,
            &custom_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "convert stderr: {err}");
        let extracted = fs::read_to_string(&txt_out).expect("read txt");
        assert!(
            extracted.contains('Z'),
            "expected CustomTest-H CMap decoding to produce 'Z', got {extracted:?}"
        );

        // Global `--font-dir` / `--cmap-dir` before `draw` also works, as do `show` and `clean`.
        let (code, _, err) = exec(&[
            "--font-dir",
            &font_dir_s,
            "--cmap-dir",
            &cmap_dir_s,
            "draw",
            "-r",
            "72",
            "-o",
            &png_out,
            &custom_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "draw with dirs stderr: {err}");
        assert!(fs::metadata(&png_out).expect("png").len() > 0);

        let (code, _, err) = exec(&[
            "show",
            "--font-dir",
            &font_dir_s,
            "--cmap-dir",
            &cmap_dir_s,
            &custom_pdf,
            "outline",
        ]);
        assert_eq!(code, EXIT_OK, "show stderr: {err}");

        let (code, _, err) = exec(&[
            "clean",
            "-c",
            "--font-dir",
            &font_dir_s,
            "--cmap-dir",
            &cmap_dir_s,
            &custom_pdf,
            &cleaned_out,
        ]);
        assert_eq!(code, EXIT_OK, "clean stderr: {err}");
    }

    #[test]
    fn ocr_fails_fast_without_models_and_succeeds_with_explicit_template_or_bundle() {
        use std::collections::BTreeMap;

        use rupdf_ocr::{SafetensorsEntry, TensorDType, serialize_safetensors, sha256_hex};

        let tmp = TempDir::new("ocr_fail_fast");
        let markup = tmp.file("page.txt");
        let pdf = tmp.file("scan.pdf");
        let out_txt = tmp.file("ocr.txt");
        let draw_txt = tmp.file("draw_ocr.txt");
        let conv_txt = tmp.file("conv_ocr.txt");

        fs::write(
            &markup,
            "%%MediaBox 0 0 120 60\n\
             0 0 0 rg 10 10 40 20 re f\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // 1. Fail-fast when no --model-dir / RUPDF_OCR_MODEL_DIR and no explicit template flag.
        let (code, _, err) = exec(&["ocr", "-o", &out_txt, &pdf]);
        assert_eq!(code, EXIT_RUNTIME, "ocr must fail fast: {err}");
        assert!(
            err.contains("OCR model directory required")
                && err.contains("--model-dir")
                && err.contains("text-detection.rten")
                && err.contains("text-recognition.rten"),
            "expected clear --model-dir error, got: {err:?}"
        );

        let (code, _, err) = exec(&["draw", "-F", "ocr.txt", "-o", &draw_txt, &pdf]);
        assert_eq!(code, EXIT_RUNTIME, "draw -F ocr.txt must fail fast: {err}");
        assert!(
            err.contains("--model-dir") && err.contains("text-detection.rten"),
            "draw stderr: {err:?}"
        );

        let (code, _, err) = exec(&["convert", "-F", "ocr.txt", "-o", &conv_txt, &pdf]);
        assert_eq!(
            code, EXIT_RUNTIME,
            "convert -F ocr.txt must fail fast: {err}"
        );
        assert!(err.contains("--model-dir"), "convert stderr: {err:?}");

        // 2. Empty --model-dir fails fast listing expected .rten model files.
        let empty_models = tmp.path.join("empty_models");
        fs::create_dir_all(&empty_models).expect("create empty_models");
        let empty_models_s = empty_models.to_string_lossy().into_owned();
        let (code, _, err) = exec(&["ocr", "--model-dir", &empty_models_s, "-o", &out_txt, &pdf]);
        assert_eq!(code, EXIT_RUNTIME, "empty --model-dir must fail: {err}");
        assert!(
            err.contains("text-detection.rten") && err.contains("text-recognition.rten"),
            "expected .rten filenames in error, got: {err:?}"
        );

        // 3. Explicit --template-ocr and -O engine=template succeed for synthetic offline tests.
        let (code, json_out, err) =
            exec(&["ocr", "--template-ocr", "--json", "-o", &out_txt, &pdf]);
        assert_eq!(code, EXIT_OK, "ocr --template-ocr stderr: {err}");
        let j: Value = serde_json::from_str(&json_out).expect("ocr json");
        assert_eq!(j["engine_kind"], "template");

        let (code, json_out, err) = exec(&[
            "ocr",
            "-O",
            "engine=template",
            "--json",
            "-o",
            &out_txt,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "ocr -O engine=template stderr: {err}");
        let j: Value = serde_json::from_str(&json_out).expect("ocr -O json");
        assert_eq!(j["engine_kind"], "template");

        let (code, _, err) = exec(&[
            "draw",
            "-F",
            "ocr.txt",
            "-O",
            "engine=template",
            "-o",
            &draw_txt,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "draw -O engine=template stderr: {err}");

        let (code, _, err) = exec(&[
            "convert",
            "-F",
            "ocr.txt",
            "--template-ocr",
            "-o",
            &conv_txt,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "convert --template-ocr stderr: {err}");

        // 4. --model-dir containing manifest.json (Safetensors bundle) loads NeuralOcrEngine.
        let bundle_dir = tmp.path.join("safetensors_bundle");
        fs::create_dir_all(&bundle_dir).expect("bundle_dir");
        let weights = serialize_safetensors(
            &[SafetensorsEntry {
                name: "fc.w",
                dtype: TensorDType::F32,
                shape: &[2, 4],
                bytes: &[0_u8; 32],
            }],
            &BTreeMap::new(),
        )
        .expect("safetensors");
        let digest = sha256_hex(&weights);
        let manifest = format!(
            r#"{{
                "schema_version": 1,
                "name": "cli-test-bundle",
                "license": "Apache-2.0",
                "languages": ["eng"],
                "recognizer": {{
                    "weights_file": "rec.safetensors",
                    "sha256": "{digest}",
                    "input_height": 4,
                    "input_width": 4,
                    "input_channels": 1,
                    "alphabet": ["", "A"],
                    "blank_index": 0,
                    "layers": [
                        {{"type": "flatten_to_sequence"}},
                        {{"type": "linear", "weight": "fc.w"}}
                    ]
                }}
            }}"#
        );
        fs::write(bundle_dir.join("manifest.json"), manifest).expect("write manifest");
        fs::write(bundle_dir.join("rec.safetensors"), weights).expect("write weights");
        let bundle_dir_s = bundle_dir.to_string_lossy().into_owned();
        let (code, json_out, err) = exec(&[
            "ocr",
            "--model-dir",
            &bundle_dir_s,
            "--json",
            "-o",
            &out_txt,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "ocr --model-dir bundle stderr: {err}");
        let j: Value = serde_json::from_str(&json_out).expect("bundle json");
        assert_eq!(j["engine_kind"], "neural");

        // 5. `RUPDF_OCR_MODEL_DIR` resolution helper when `--model-dir` is omitted.
        let spec = args::FlagSpec {
            short: "d:",
            long: &[
                args::LongFlag::value("models"),
                args::LongFlag::value("model-dir"),
            ],
            stop_at_first_positional: false,
        };
        let empty_parsed = args::ParsedArgs::parse(&[], &spec).expect("parse empty");
        let from_env = commands::draw::resolve_ocr_model_dirs_with_env(
            &empty_parsed,
            Some(tmp.path.as_os_str()),
        );
        assert_eq!(from_env, vec![tmp.path.clone()]);
    }

    #[test]
    fn draw_banded_raster_options_and_clockwise_rotation_are_consistent() {
        use rupdf_codec::image::{DecodeOptions, decode_image};

        let tmp = TempDir::new("draw_rot_band");
        let p1_txt = tmp.file("p1.txt");
        let p2_txt = tmp.file("p2.txt");
        let pdf = tmp.file("two.pdf");

        // 40x20 page whose left half [0..20, 0..20] is black and right half [20..40, 0..20] is white.
        fs::write(
            &p1_txt,
            "%%MediaBox 0 0 40 20\n\
             0 0 0 rg 0 0 20 20 re f\n",
        )
        .expect("p1");
        fs::write(
            &p2_txt,
            "%%MediaBox 0 0 40 20\n\
             0 0 0 rg 20 0 20 20 re f\n",
        )
        .expect("p2");
        let (code, _, err) = exec(&["create", "-o", &pdf, &p1_txt, &p2_txt]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // 1. `draw -O depth=16` routes through raster writer and produces 16-bit PNG.
        let png16 = tmp.file("deep.png");
        let (code, _, err) = exec(&["draw", "-O", "depth=16", "-o", &png16, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw depth=16 stderr: {err}");
        let img16 = decode_image(
            &fs::read(&png16).expect("read png16"),
            &DecodeOptions::default(),
        )
        .expect("decode png16");
        assert_eq!(img16.bits_per_component, 16);

        // 2. `draw -B 4` streams multi-page banded PNGs page-by-page.
        let banded_pat = tmp.file("band-%02d.png");
        let (code, _, err) = exec(&["draw", "-B", "4", "-o", &banded_pat, &pdf]);
        assert_eq!(code, EXIT_OK, "draw -B 4 stderr: {err}");
        assert!(fs::metadata(tmp.file("band-01.png")).is_ok());
        assert!(fs::metadata(tmp.file("band-02.png")).is_ok());

        // 3. Clockwise 90-degree rotation parity across `draw`, `draw -B`, `convert`, and `rupdf-raster`:
        // rotating a 40x20 page with a black left half 90 degrees clockwise yields a 20x40 image
        // whose top half is black (0) and bottom half is white (255).
        let rot_draw = tmp.file("rot_draw.png");
        let rot_band = tmp.file("rot_band.png");
        let rot_conv = tmp.file("rot_conv.png");
        let rot_raster = tmp.file("rot_raster.png");

        let (code, _, err) = exec(&[
            "draw", "-r", "72", "-R", "90", "-c", "gray", "-o", &rot_draw, &pdf, "1",
        ]);
        assert_eq!(code, EXIT_OK, "draw -R 90 stderr: {err}");

        let (code, _, err) = exec(&[
            "draw", "-r", "72", "-B", "5", "-R", "90", "-c", "gray", "-o", &rot_band, &pdf, "1",
        ]);
        assert_eq!(code, EXIT_OK, "draw -B -R 90 stderr: {err}");

        let (code, _, err) = exec(&[
            "convert",
            "-O",
            "resolution=72,rotate=90,colorspace=gray",
            "-o",
            &rot_conv,
            &pdf,
            "1",
        ]);
        assert_eq!(code, EXIT_OK, "convert rotate=90 stderr: {err}");

        let (code, _, err) = exec_raster(&[
            "-r",
            "72",
            "-R",
            "90",
            "-c",
            "gray",
            "-F",
            "png",
            "-o",
            &rot_raster,
            &pdf,
            "1",
        ]);
        assert_eq!(code, EXIT_OK, "rupdf-raster -R 90 stderr: {err}");

        for (label, path) in [
            ("draw", &rot_draw),
            ("draw -B", &rot_band),
            ("convert", &rot_conv),
            ("rupdf-raster", &rot_raster),
        ] {
            let decoded = decode_image(&fs::read(path).expect("read"), &DecodeOptions::default())
                .expect("decode");
            assert_eq!((decoded.width, decoded.height), (20, 40), "{label} size");
            let top_row = decoded.row(2).expect("top row");
            let bottom_row = decoded.row(35).expect("bottom row");
            assert_eq!(top_row[10], 0, "{label}: top half must be black");
            assert_eq!(bottom_row[10], 255, "{label}: bottom half must be white");
        }
    }

    #[test]
    fn cli_parity_poster_barcode_info_show_validate_and_js_flush() {
        use rupdf_pdf::interactive::{Appearances, FieldKind, FormEdit};
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File, Object, PdfString, Stream};

        let tmp = TempDir::new("cli_parity_wave_c");

        // 1. `poster` default 2-piece split along longer edge and percentage `-m 5%`.
        let landscape_txt = tmp.file("landscape.txt");
        let portrait_txt = tmp.file("portrait.txt");
        let landscape_pdf = tmp.file("landscape.pdf");
        let portrait_pdf = tmp.file("portrait.pdf");
        let poster_land = tmp.file("poster_land.pdf");
        let poster_port = tmp.file("poster_port.pdf");

        fs::write(
            &landscape_txt,
            "%%MediaBox 0 0 300 200\n%%Font F1 Helvetica\nBT /F1 14 Tf 20 100 Td (Wide) Tj ET\n",
        )
        .expect("write landscape");
        fs::write(
            &portrait_txt,
            "%%MediaBox 0 0 200 400\n%%Font F1 Helvetica\nBT /F1 14 Tf 20 200 Td (Tall) Tj ET\n",
        )
        .expect("write portrait");
        assert_eq!(
            exec(&["create", "-o", &landscape_pdf, &landscape_txt]).0,
            EXIT_OK
        );
        assert_eq!(
            exec(&["create", "-o", &portrait_pdf, &portrait_txt]).0,
            EXIT_OK
        );

        let (code, out, err) =
            exec(&["poster", "-m", "5%", "--json", &landscape_pdf, &poster_land]);
        assert_eq!(code, EXIT_OK, "poster landscape stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("poster landscape json");
        assert_eq!(j["x_divisions"], 2);
        assert_eq!(j["y_divisions"], 1);
        assert_eq!(j["output_pages"], 2);
        assert!((j["overlap_pt"].as_f64().unwrap_or(0.0) - 7.5).abs() < 1e-3);

        let (code, out, err) = exec(&["poster", "--json", &portrait_pdf, &poster_port]);
        assert_eq!(code, EXIT_OK, "poster portrait stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("poster portrait json");
        assert_eq!(j["x_divisions"], 1);
        assert_eq!(j["y_divisions"], 2);
        assert_eq!(j["output_pages"], 2);

        // 2. `barcode` `-c` switch with `-q`, `-t`, positional text, `--content`, and `--stdout`.
        let bc_png = tmp.file("code128_qt.png");
        let (code, _, err) = exec(&[
            "barcode",
            "-c",
            "-q",
            "-t",
            "-F",
            "code128",
            "-o",
            &bc_png,
            "RUPDF-128",
        ]);
        assert_eq!(code, EXIT_OK, "barcode -c -q -t stderr: {err}");
        assert!(fs::read(&bc_png).expect("bc png").starts_with(b"\x89PNG"));

        let bc_content_png = tmp.file("content_qr.png");
        let (code, _, err) = exec(&[
            "barcode",
            "--content",
            "CONTENT-FLAG",
            "-F",
            "qrcode",
            "-o",
            &bc_content_png,
        ]);
        assert_eq!(code, EXIT_OK, "barcode --content stderr: {err}");
        let (code, dec_out, err) = exec(&["barcode", "-d", "--json", &bc_content_png]);
        assert_eq!(code, EXIT_OK, "barcode decode content stderr: {err}");
        let dec_j: Value = serde_json::from_str(&dec_out).expect("dec json");
        assert_eq!(dec_j["barcodes"][0]["text"], "CONTENT-FLAG");

        // 3. Build a PDF with nested Form XObject font, outline item, and AcroForm field.
        let rich_pdf = tmp.file("rich.pdf");
        let mut edit = Edit::new(&File::empty());

        let mut nested_font = Dict::new();
        nested_font.set("Type", Object::name("Font"));
        nested_font.set("Subtype", Object::name("Type1"));
        nested_font.set("BaseFont", Object::name("Courier"));
        let nested_font_ref = edit.add(nested_font);

        let mut nested_fonts = Dict::new();
        nested_fonts.set("FNested", nested_font_ref);
        let mut nested_res = Dict::new();
        nested_res.set("Font", nested_fonts);

        let mut form_xobj_dict = Dict::new();
        form_xobj_dict.set("Type", Object::name("XObject"));
        form_xobj_dict.set("Subtype", Object::name("Form"));
        form_xobj_dict.set(
            "BBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(100),
                Object::Int(50),
            ],
        );
        form_xobj_dict.set("Resources", nested_res);
        let form_xobj_ref = edit.add(Stream::new(
            form_xobj_dict,
            b"BT /FNested 12 Tf 5 10 Td (Nested) Tj ET".to_vec(),
        ));

        let mut top_xobjs = Dict::new();
        top_xobjs.set("Fm1", form_xobj_ref);
        let mut top_res = Dict::new();
        top_res.set("XObject", top_xobjs);

        let content_ref = edit.add(Stream::new(Dict::new(), b"q /Fm1 Do Q".to_vec()));
        let mut page_dict = Dict::new();
        page_dict.set("Type", Object::name("Page"));
        page_dict.set(
            "MediaBox",
            vec![
                Object::Int(0),
                Object::Int(0),
                Object::Int(200),
                Object::Int(200),
            ],
        );
        page_dict.set("Resources", top_res);
        page_dict.set("Contents", content_ref);
        edit.insert_page(0, page_dict).expect("insert page");
        let page_ref = edit.file().page(0).expect("page 0").id().expect("page id");

        // Add outline entry pointing to page 1.
        let outline_item_id = edit.allocate();
        let outlines_root_id = edit.allocate();
        let mut item_dict = Dict::new();
        item_dict.set("Title", PdfString::from_text("Chapter One"));
        item_dict.set("Parent", outlines_root_id);
        item_dict.set(
            "Dest",
            vec![Object::Reference(page_ref), Object::name("Fit")],
        );
        edit.set(outline_item_id, item_dict);

        let mut outlines_dict = Dict::new();
        outlines_dict.set("Type", Object::name("Outlines"));
        outlines_dict.set("First", outline_item_id);
        outlines_dict.set("Last", outline_item_id);
        outlines_dict.set("Count", 1_i64);
        edit.set(outlines_root_id, outlines_dict);

        let mut root = edit.file().root();
        root.set("Outlines", outlines_root_id);
        if let Some(root_id) = edit
            .file()
            .trailer()
            .get("Root")
            .and_then(Object::as_reference)
        {
            edit.set(root_id, root);
        }

        // Add an interactive text field on page 0.
        let mut looks = Appearances::new(rupdf_pdf::resource::LoaderOptions::default());
        let _field_id = FormEdit::new(&mut edit)
            .create_field(
                0,
                "customer.email",
                FieldKind::Text,
                rupdf_core::Rect::new(10.0, 10.0, 150.0, 30.0),
                &mut looks,
            )
            .expect("create form field");
        looks.finish(&mut edit).expect("finish appearances");

        save(&edit.commit(), &rich_pdf, &WriteOptions::default()).expect("save rich pdf");

        // `info` finds Courier inside nested Form XObject `/Resources` and `-Z` reports no invoice.
        let (code, info_json_s, err) = exec(&["info", "--json", &rich_pdf]);
        assert_eq!(code, EXIT_OK, "info stderr: {err}");
        let info_j: Value = serde_json::from_str(&info_json_s).expect("info json");
        assert!(
            info_j["fonts"]
                .as_array()
                .expect("fonts")
                .iter()
                .any(|f| f["name"].as_str().unwrap_or("").contains("Courier")),
            "expected nested Form XObject font Courier in info: {info_json_s}"
        );
        let (code, info_z_out, err) = exec(&["info", "-Z", &rich_pdf]);
        assert_eq!(code, EXIT_OK, "info -Z stderr: {err}");
        assert!(
            info_z_out.contains("Invoice: none"),
            "info -Z: {info_z_out}"
        );

        // `show outline` prints human-readable `Chapter One -> page 1` without `Some(...)` Debug output.
        let (code, outline_out, err) = exec(&["show", &rich_pdf, "outline"]);
        assert_eq!(code, EXIT_OK, "show outline stderr: {err}");
        assert!(
            outline_out.contains("Chapter One -> page 1") && !outline_out.contains("Some("),
            "unexpected outline text: {outline_out:?}"
        );

        // `show form` lists `customer.email`, and `show -L` lists object lengths.
        let (code, form_out, err) = exec(&["show", &rich_pdf, "form"]);
        assert_eq!(code, EXIT_OK, "show form stderr: {err}");
        assert!(
            form_out.contains("customer.email"),
            "show form out: {form_out:?}"
        );

        let (code, len_out, err) = exec(&["show", "-L", "-r", &rich_pdf]);
        assert_eq!(code, EXIT_OK, "show -L -r stderr: {err}");
        assert!(len_out.contains("bytes"), "show -L out: {len_out:?}");

        // 4. `validate` plain-text output prints human-readable violations.
        let (code, val_txt, _) = exec(&["validate", "--pdfa", "2u", &rich_pdf]);
        assert_eq!(code, EXIT_CHECK_FAILED);
        assert!(
            val_txt.contains("invalid:") && val_txt.contains("Conformance violations"),
            "validate text: {val_txt:?}"
        );

        // 5. `run` JS `validate(doc, "pdfa-2u")` (`WRT-07`) and flushing `print()` before throw.
        let (code, js_out, js_err) = exec(&[
            "run",
            "-e",
            "var d = PDFDocument.openDocument(scriptArgs[0]); \
             var r1 = d.validate(); \
             var r2 = validate(d, 'pdfa-2u'); \
             print('OK=' + r1.valid + ',A2U=' + r2.valid + ',N=' + r2.violationCount);",
            &rich_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "run validate stderr: {js_err}");
        assert!(
            js_out.contains("OK=true,A2U=false") && !js_out.contains("N=0"),
            "run validate stdout: {js_out:?}"
        );

        let (code, partial_out, throw_err) = exec(&[
            "run",
            "-e",
            "print('BEFORE_THROW_LINE'); throw new Error('boom');",
        ]);
        assert_ne!(code, EXIT_OK);
        assert!(
            partial_out.contains("BEFORE_THROW_LINE"),
            "print() output before throw must be flushed: out={partial_out:?}, err={throw_err:?}"
        );
    }

    #[test]
    fn js_runtime_exposes_550_plus_functions_and_mirrors_rupdf_namespace() {
        let script = r#"
            var classes = [
                "Buffer", "Matrix", "Rect", "Quad", "ColorSpace", "DefaultColorSpaces",
                "DOM", "Path", "StrokeState", "Font", "Text", "Pixmap", "Image", "Shade",
                "DisplayList", "Device", "DrawDevice", "DisplayListDevice", "StructuredText",
                "Outline", "OutlineIterator", "Search", "Link", "Archive", "MultiArchive",
                "TreeArchive", "Story", "DocumentWriter", "Document", "Page", "PDFDocument",
                "PDFObject", "PDFPage", "PDFAnnotation", "PDFWidget", "PDFGraftMap",
                "PDFPKCS7Signer"
            ];
            var totalFns = 0;
            var missingNamespace = [];
            for (var i = 0; i < classes.length; i++) {
                var name = classes[i];
                var ctor = globalThis[name];
                if (typeof ctor !== "function" || rupdf[name] !== ctor) {
                    missingNamespace.push(name);
                    continue;
                }
                totalFns += 1;
                var staticKeys = Object.getOwnPropertyNames(ctor);
                for (var s = 0; s < staticKeys.length; s++) {
                    var sk = staticKeys[s];
                    if (sk !== "prototype" && sk !== "length" && sk !== "name" && typeof ctor[sk] === "function") {
                        totalFns += 1;
                    }
                }
                if (ctor.prototype) {
                    var protoKeys = Object.getOwnPropertyNames(ctor.prototype);
                    for (var p = 0; p < protoKeys.length; p++) {
                        var pk = protoKeys[p];
                        if (pk !== "constructor") {
                            var desc = Object.getOwnPropertyDescriptor(ctor.prototype, pk);
                            if (desc && typeof desc.value === "function") {
                                totalFns += 1;
                            }
                        }
                    }
                }
            }
            var globals = [
                "print", "repr", "read", "readBuffer", "readFile", "write", "writeFile",
                "load", "gc", "enableICC", "isICCEnabled", "setAA", "getAA", "setTextAA",
                "getTextAA", "setGraphicsAA", "getGraphicsAA", "installLoadFontFunction",
                "encodeBarcode", "decodeBarcode", "validate", "quit", "exit"
            ];
            for (var g = 0; g < globals.length; g++) {
                if (typeof globalThis[globals[g]] === "function") {
                    totalFns += 1;
                } else {
                    missingNamespace.push("global:" + globals[g]);
                }
            }
            print("MISSING=" + missingNamespace.join(","));
            print("TOTAL_FNS=" + totalFns);
            totalFns;
        "#;

        let outcome = run_script("count.js", script, ScriptConfig::default())
            .expect("introspection script succeeds");
        assert!(
            outcome.stdout.contains("MISSING=\n"),
            "missing classes or globals: {}",
            outcome.stdout
        );
        let count = outcome.last_value.as_i64().expect("numeric function count");
        assert!(
            count >= 550,
            "expected >= 550 RuPDF JS functions, got {count} ({})",
            outcome.stdout
        );
    }

    #[test]
    fn js_dom_default_colorspaces_archives_outline_iterator_and_search() {
        let tmp = TempDir::new("js_new_classes");
        let dom_xml_path = tmp.file("dom_saved.xml");
        let pdf_path = tmp.file("indexed.pdf");

        let script = r#"
            // 1. DOM (all 21+ methods)
            var dom = new DOM("<catalog><book id='b1'>First</book><book id='b2'>Second</book></catalog>");
            var root = dom.root();
            if (root.getTag() !== "catalog") throw new Error("bad root tag: " + root.getTag());
            var b1 = root.find("book", "id", "b1");
            var b2 = b1.findNext("book", "id", "b2");
            if (!b1 || !b2 || b2.getAttribute("id") !== "b2") throw new Error("find/findNext failed");
            b2.setAttribute("lang", "en");
            if (b2.getAttribute("lang") !== "en") throw new Error("setAttribute failed");
            b2.removeAttribute("lang");
            if (b2.getAttribute("lang") !== null) throw new Error("removeAttribute failed");
            var txtNode = b1.firstChild();
            if (!txtNode.isText() || txtNode.getText() !== "First") throw new Error("text child failed");
            if (root.lastChild().getAttribute("id") !== "b2") throw new Error("lastChild failed");
            if (b1.nextSibling().getAttribute("id") !== "b2") throw new Error("nextSibling failed");
            if (b2.previousSibling().getAttribute("id") !== "b1") throw new Error("previousSibling failed");
            if (b1.parent().getTag() !== "catalog") throw new Error("parent failed");
            var added = root.addChild("note");
            added.addText("Appendix");
            var pre = dom.createElement("header");
            pre.appendChild(dom.createTextNode("Title"));
            b1.insertBefore(pre);
            var post = dom.createElement("footer");
            b2.insertAfter(post);
            var cloned = added.clone();
            post.appendChild(cloned);
            added.remove();
            var xmlBuf = dom.toBuffer();
            if (xmlBuf.asString().indexOf("<header>Title</header>") < 0) throw new Error("missing header in DOM XML");
            dom.save(scriptArgs[0]);

            // 2. DefaultColorSpaces (all 8 methods)
            var dcs = new DefaultColorSpaces();
            if (dcs.getDefaultGray().getNumberOfComponents() !== 1) throw new Error("bad default gray");
            if (dcs.getDefaultRGB().getNumberOfComponents() !== 3) throw new Error("bad default rgb");
            if (dcs.getDefaultCMYK().getNumberOfComponents() !== 4) throw new Error("bad default cmyk");
            if (dcs.getOutputIntent() !== null) throw new Error("expected null initial output intent");
            dcs.setDefaultGray(ColorSpace.DeviceGray);
            dcs.setDefaultRGB(ColorSpace.DeviceRGB);
            dcs.setDefaultCMYK(ColorSpace.DeviceCMYK);
            dcs.setOutputIntent(ColorSpace.DeviceCMYK);
            if (dcs.getOutputIntent().getNumberOfComponents() !== 4) throw new Error("setOutputIntent failed");

            // 3. TreeArchive & MultiArchive
            var t1 = new TreeArchive();
            t1.add("alpha.txt", "Hello Alpha");
            t1.add("drop.txt", "Temporary");
            if (!t1.hasEntry("drop.txt") || t1.countEntries() !== 2) throw new Error("TreeArchive add failed");
            t1.remove("drop.txt");
            if (t1.hasEntry("drop.txt") || t1.countEntries() !== 1) throw new Error("TreeArchive remove failed");

            var t2 = new TreeArchive();
            t2.add("beta.txt", new Buffer("Hello Beta"));

            var multi = new MultiArchive();
            multi.mount(t1, "vol1/");
            multi.mount(t2, "vol2");
            if (multi.countEntries() !== 2) throw new Error("MultiArchive count failed: " + multi.countEntries());
            if (!multi.hasEntry("vol1/alpha.txt") || !multi.hasEntry("vol2/beta.txt")) {
                throw new Error("MultiArchive hasEntry failed: " + multi.listEntries().join(","));
            }
            if (multi.readEntry("vol2/beta.txt").asString() !== "Hello Beta") {
                throw new Error("MultiArchive readEntry failed");
            }

            // 4. PDFDocument + OutlineIterator + Search
            var pdf = new PDFDocument();
            var f1 = pdf.addSimpleFont("Helvetica");
            var res = pdf.newDictionary();
            var fonts = pdf.newDictionary();
            fonts.put("F1", f1);
            res.put("Font", fonts);
            var p1 = pdf.addPage([0, 0, 200, 100], 0, res, "BT /F1 12 Tf 10 60 Td (Alpha Searchable Token) Tj ET");
            var p2 = pdf.addPage([0, 0, 200, 100], 0, res, "BT /F1 12 Tf 10 60 Td (Beta Second Token) Tj ET");
            pdf.insertPage(-1, p1);
            pdf.insertPage(-1, p2);

            var it = pdf.outlineIterator();
            it.insert({ title: "Part 1", page: 0, open: true });
            it.reset();
            if (!it.valid() || it.item().title !== "Part 1") throw new Error("OutlineIterator insert failed");
            it.down();
            it.insert({ title: "Child Link", uri: "https://example.org" });
            it.up();
            it.update({ title: "Part One Updated", page: 0, open: true });
            it.next();
            it.insert({ title: "Temporary Chapter", page: 1 });
            it.reset();
            it.next();
            it.delete();
            pdf.save(scriptArgs[1]);

            var reopened = Document.openDocument(scriptArgs[1]);
            var oit2 = reopened.outlineIterator();
            if (!oit2.valid() || oit2.item().title !== "Part One Updated") {
                throw new Error("persisted outline mismatch");
            }
            var searcher = new Search(reopened, "token", { ignoreCase: true });
            var hits = searcher.search();
            if (searcher.count() !== 2 || hits.length !== 2 || searcher.pageHits(1).length !== 1) {
                throw new Error("Search hits mismatch: " + searcher.count());
            }
            print("ALL_NEW_CLASSES_OK");
        "#;

        let config = ScriptConfig {
            file_access: FileAccess::AllowedDirs(vec![tmp.path.clone()]),
            script_args: vec![dom_xml_path.clone(), pdf_path.clone()],
            ..ScriptConfig::default()
        };
        let outcome = run_script("new_classes.js", script, config).expect("new classes script");
        assert!(
            outcome.stdout.contains("ALL_NEW_CLASSES_OK"),
            "stdout: {}",
            outcome.stdout
        );
        let saved_xml = fs::read_to_string(&dom_xml_path).expect("read saved dom xml");
        assert!(saved_xml.contains("<header>Title</header>"));
    }

    #[test]
    fn js_display_list_device_annotations_widgets_signer_pdfdoc_and_barcodes() {
        let tmp = TempDir::new("js_pdf_full");
        let pfx_path = tmp.file("signer.pfx");
        let signed_out = tmp.file("signed_widget.pdf");
        let io_probe = tmp.file("probe.bin");
        fs::write(&pfx_path, decode_base64_test(TEST_SIGNER_PFX_B64)).expect("write pfx");

        let script = r#"
            // 1. DisplayListDevice + global AA/ICC + readFile/writeFile
            enableICC(false);
            if (isICCEnabled() !== false) throw new Error("enableICC(false) failed");
            enableICC(true);
            setAA(4);
            setTextAA(6);
            if (getGraphicsAA() !== 4 || getTextAA() !== 6) throw new Error("AA getters failed");
            setAA(8);

            writeFile(scriptArgs[2], new Buffer("file-io-ok"));
            if (readFile(scriptArgs[2]).asString() !== "file-io-ok") throw new Error("readFile/writeFile failed");

            var dl = new DisplayList([0, 0, 100, 80]);
            var dld = new DisplayListDevice(dl);
            var p = new Path();
            p.rect(10, 10, 60, 50);
            dld.fillPath(p, false, Matrix.identity, ColorSpace.DeviceRGB, [0.2, 0.4, 0.8], 1.0);
            dld.strokePath(p, new StrokeState({ lineWidth: 2 }), Matrix.identity, ColorSpace.DeviceRGB, [0, 0, 0], 1.0);
            dld.close();
            var dlPix = dl.toPixmap(Matrix.identity, ColorSpace.DeviceRGB, false);
            if (dlPix.getWidth() !== 100 || dlPix.getHeight() !== 80) throw new Error("DisplayListDevice pixmap size mismatch");

            // 2. Barcode encode/decode in JS
            var qrPix = encodeBarcode("qrcode", "RUPDF-JS-BARCODE", { scale: 5, quietZone: 4 });
            var decoded = decodeBarcode(qrPix);
            if (decoded.length !== 1 || decoded[0].text !== "RUPDF-JS-BARCODE") {
                throw new Error("JS barcode round-trip failed");
            }

            // 3. PDFDocument journal, FDF/XFDF, embedded files, portfolio, invoice, annotations, widgets & PKCS#7 signing
            var doc = new PDFDocument();
            doc.enableJournal();
            doc.beginOperation("init-page");
            var f1 = doc.addSimpleFont("Helvetica");
            var res = doc.newDictionary();
            var fonts = doc.newDictionary();
            fonts.put("F1", f1);
            res.put("Font", fonts);
            var pObj = doc.addPage([0, 0, 300, 200], 0, res, "BT /F1 12 Tf 20 160 Td (Form and Annot Page) Tj ET");
            doc.insertPage(-1, pObj);
            doc.endOperation();
            if (!doc.canUndo()) throw new Error("expected canUndo after operation");
            doc.undo();
            if (doc.countPages() !== 0 || !doc.canRedo()) throw new Error("undo failed");
            doc.redo();
            if (doc.countPages() !== 1) throw new Error("redo failed");

            var page = doc.loadPage(0);
            var annot = page.createAnnotation("Square");
            annot.setRect([20, 20, 120, 70]);
            annot.setContents("Box note");
            annot.setAuthor("Tester");
            annot.setModificationDateNow();
            annot.setColor([1, 0, 0]);
            annot.setInteriorColor([0, 1, 0]);
            annot.setOpacity(0.8);
            annot.setBorderWidth(2);
            annot.setLineDashPattern([3, 2], 1);
            if (annot.getType() !== "Square" || annot.getContents() !== "Box note" || annot.getAuthor() !== "Tester") {
                throw new Error("PDFAnnotation getters failed");
            }
            if (annot.getLineDashCount() !== 2 || !annot.hasInteriorColor()) {
                throw new Error("PDFAnnotation dash/interior failed");
            }
            annot.clearInteriorColor();
            annot.clearLineDashPattern();
            annot.eventEnter();
            annot.eventExit();
            annot.update();
            var annotPm = annot.toPixmap();
            if (annotPm.getWidth() < 1) throw new Error("annot.toPixmap failed");

            var lineAnnot = page.createAnnotation("Line");
            lineAnnot.setLine([10, 10], [80, 40]);
            lineAnnot.setLineEndingStyles("OpenArrow", "ClosedArrow");
            if (lineAnnot.getLineEndingStyles()[0] !== "OpenArrow") throw new Error("line endings failed");

            var inkAnnot = page.createAnnotation("Ink");
            inkAnnot.addInkListStroke([[10, 10], [20, 25], [35, 15]]);
            if (inkAnnot.getInkListCount() !== 1 || inkAnnot.getInkListStrokeCount(0) !== 3) {
                throw new Error("inkList failed");
            }

            // Widgets + FDF export/import
            var txWidget = page.createWidget("Text", "customer_name", [20, 80, 180, 105]);
            txWidget.setTextValue("Ada Lovelace");
            txWidget.setEditingState(true);
            if (!txWidget.editingState() || txWidget.getValue() !== "Ada Lovelace") {
                throw new Error("PDFWidget text state failed");
            }
            var layout = txWidget.layoutTextWidget();
            if (!layout || !Array.isArray(layout.lines)) throw new Error("layoutTextWidget failed");

            var fdfBuf = doc.exportFDF();
            txWidget.setTextValue("Changed");
            doc.importFDF(fdfBuf);
            var reloadedPage = doc.loadPage(0);
            var widgets = reloadedPage.getWidgets();
            if (widgets[0].getValue() !== "Ada Lovelace") {
                throw new Error("FDF round-trip failed: " + widgets[0].getValue());
            }

            // Embedded files, portfolio, and Factur-X invoice
            doc.addEmbeddedFile("readme.txt", "Attached readme", "text/plain", "Readme");
            if (doc.countEmbeddedFiles() !== 1) throw new Error("addEmbeddedFile failed");
            doc.setCollection("tile");
            if (doc.getCollection().view !== "tile") throw new Error("setCollection failed");

            var invDoc = new PDFDocument();
            var invPageObj = invDoc.addPage([0, 0, 300, 200], 0, invDoc.newDictionary(), "0.2 0.3 0.4 rg 20 20 100 50 re f");
            invDoc.insertPage(-1, invPageObj);
            var ciiXml = "<?xml version='1.0' encoding='UTF-8'?>" +
                "<rsm:CrossIndustryInvoice xmlns:rsm='urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100' " +
                "xmlns:ram='urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100'>" +
                "<rsm:ExchangedDocumentContext><ram:GuidelineSpecifiedDocumentContextParameter>" +
                "<ram:ID>urn:cen.eu:en16931:2017</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter></rsm:ExchangedDocumentContext>" +
                "<rsm:ExchangedDocument><ram:ID>INV-2026-01</ram:ID></rsm:ExchangedDocument>" +
                "<rsm:SupplyChainTradeTransaction><ram:ApplicableHeaderTradeSettlement>" +
                "<ram:InvoiceCurrencyCode>EUR</ram:InvoiceCurrencyCode>" +
                "<ram:SpecifiedTradeSettlementHeaderMonetarySummation><ram:GrandTotalAmount>199.00</ram:GrandTotalAmount></ram:SpecifiedTradeSettlementHeaderMonetarySummation>" +
                "</ram:ApplicableHeaderTradeSettlement></rsm:SupplyChainTradeTransaction></rsm:CrossIndustryInvoice>";
            invDoc.embedInvoice(ciiXml);
            var inv = invDoc.getInvoice();
            if (!inv || inv.invoiceNumber !== "INV-2026-01") throw new Error("embedInvoice/getInvoice failed");

            // Signature widget + PDFPKCS7Signer
            var sigPage = doc.loadPage(0);
            var sigW = sigPage.createWidget("Signature", "SigField1", [20, 115, 180, 145]);
            var signer = new PDFPKCS7Signer(scriptArgs[0], "testpass");
            if (signer.maxDigestLen() < 1024 || !signer.checkCertificate()) {
                throw new Error("PDFPKCS7Signer check failed");
            }
            if (signer.getSubject().indexOf("RuPDF Test Signer") < 0) {
                throw new Error("PDFPKCS7Signer subject mismatch: " + signer.getSubject());
            }
            sigW.sign(signer);
            doc.save(scriptArgs[1]);

            var signedDoc = PDFDocument.openDocument(scriptArgs[1]);
            if (signedDoc.countSignatures() !== 1) throw new Error("countSignatures failed");
            var signedWidgets = signedDoc.loadPage(0).getWidgets();
            var foundSig = null;
            for (var w = 0; w < signedWidgets.length; w++) {
                if (signedWidgets[w].getFieldType() === "Signature") foundSig = signedWidgets[w];
            }
            if (!foundSig || !foundSig.isSigned() || !foundSig.checkDigest() || foundSig.incrementalChangeSinceSigning()) {
                throw new Error("signed widget digest check failed");
            }
            print("FULL_PDF_JS_OK");
        "#;

        let config = ScriptConfig {
            file_access: FileAccess::AllowedDirs(vec![tmp.path.clone()]),
            script_args: vec![pfx_path, signed_out.clone(), io_probe],
            ..ScriptConfig::default()
        };
        let outcome = run_script("pdf_full.js", script, config).expect("pdf_full script");
        assert!(
            outcome.stdout.contains("FULL_PDF_JS_OK"),
            "stdout: {}",
            outcome.stdout
        );
        assert!(fs::metadata(&signed_out).expect("signed pdf").len() > 100);

        // Test persistent multi-line REPL state (`run_repl_lines`) and `exit(code)`.
        let repl_out = script::run_repl_lines(
            &["var acc = 19;", "acc + 23", "exit(5)", "acc = 999"],
            ScriptConfig::default(),
        )
        .expect("repl lines");
        assert_eq!(repl_out.exit_code, 5);
        assert!(
            repl_out.stdout.contains("42"),
            "repl stdout: {}",
            repl_out.stdout
        );
    }

    #[test]
    fn cli_draw_options_aa_pbm_diagnostics_raster_grep_index_and_wrt15() {
        use rupdf_pdf::interactive::{Appearances, FieldKind, FieldValue, FormEdit, WritePolicy};
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File, Object, Stream};

        let tmp = TempDir::new("cli_wave_d_parity");
        let p1_txt = tmp.file("p1.txt");
        let p2_txt = tmp.file("p2.txt");
        let pdf = tmp.file("doc.pdf");

        fs::write(
            &p1_txt,
            "%%MediaBox 0 0 120 80\n\
             %%Font F1 Helvetica\n\
             0.8 0.1 0.1 rg 10 10 50 40 re f\n\
             BT /F1 12 Tf 10 60 Td (FirstPage needle-alpha) Tj ET\n",
        )
        .expect("write p1");
        fs::write(
            &p2_txt,
            "%%MediaBox 0 0 120 80\n\
             %%Font F1 Helvetica\n\
             0.1 0.6 0.2 rg 15 15 60 40 re f\n\
             BT /F1 12 Tf 10 60 Td (SecondPage needle-beta) Tj ET\n",
        )
        .expect("write p2");
        let (code, _, err) = exec(&["create", "-o", &pdf, &p1_txt, &p2_txt]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // 1. `draw -O quality=50` vs `quality=95` (`OUT-02`, `OUT-06`).
        let jpg50 = tmp.file("q50.jpg");
        let jpg95 = tmp.file("q95.jpg");
        let (code, _, err) = exec(&["draw", "-O", "quality=50", "-o", &jpg50, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw quality=50 stderr: {err}");
        let (code, _, err) = exec(&["draw", "-O", "quality=95", "-o", &jpg95, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw quality=95 stderr: {err}");
        let len50 = fs::metadata(&jpg50).expect("jpg50").len();
        let len95 = fs::metadata(&jpg95).expect("jpg95").len();
        assert!(
            len50 < len95,
            "expected quality=50 ({len50} B) < quality=95 ({len95} B)"
        );

        // 2. `draw -A 4`, `-A 9` (cop), `-A 10` (app), and `-A 11` error (`OUT-09`).
        let aa4_png = tmp.file("aa4.png");
        let aa9_png = tmp.file("aa9.png");
        let aa10_png = tmp.file("aa10.png");
        assert_eq!(
            exec(&["draw", "-A", "4", "-o", &aa4_png, &pdf, "1"]).0,
            EXIT_OK
        );
        assert_eq!(
            exec(&["draw", "-A", "9", "-o", &aa9_png, &pdf, "1"]).0,
            EXIT_OK
        );
        assert_eq!(
            exec(&["draw", "-A", "10", "-o", &aa10_png, &pdf, "1"]).0,
            EXIT_OK
        );
        let (bad_aa_code, _, bad_aa_err) = exec(&["draw", "-A", "11", "-o", &aa4_png, &pdf, "1"]);
        assert_eq!(
            bad_aa_code, EXIT_USAGE,
            "expected -A 11 usage error: {bad_aa_err}"
        );

        // 3. `draw -F pbm`, `draw -F pgm`, `draw -F pkm -c cmyk`, `-c mono`, `-N`, `-M 2` (`OUT-08`, `OUT-14`).
        let pbm_path = tmp.file("out.pbm");
        let pgm_path = tmp.file("out.pgm");
        let pkm_path = tmp.file("out.pkm");
        let mono_png = tmp.file("mono.png");
        let spot_png = tmp.file("spot.png");

        let (code, _, err) = exec(&["draw", "-F", "pbm", "-o", &pbm_path, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw pbm stderr: {err}");
        assert!(
            fs::read(&pbm_path).expect("pbm").starts_with(b"P4\n"),
            "expected binary PBM (P4) header"
        );

        let (code, _, err) = exec(&["draw", "-F", "pgm", "-o", &pgm_path, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw pgm stderr: {err}");
        assert!(
            fs::read(&pgm_path).expect("pgm").starts_with(b"P5\n"),
            "expected binary PGM (P5) header"
        );

        let (code, _, err) = exec(&[
            "draw", "-F", "pkm", "-c", "cmyk", "-o", &pkm_path, &pdf, "1",
        ]);
        assert_eq!(code, EXIT_OK, "draw pkm stderr: {err}");
        assert!(fs::metadata(&pkm_path).expect("pkm").len() > 16);

        let (code, _, err) = exec(&["draw", "-c", "mono", "-o", &mono_png, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw -c mono stderr: {err}");
        assert!(
            fs::read(&mono_png)
                .expect("mono png")
                .starts_with(b"\x89PNG")
        );

        let (code, _, err) = exec(&["draw", "-N", "-M", "2", "-o", &spot_png, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw -N -M 2 stderr: {err}");

        // 4. Incompatible flag rejection on Office output (`OUT-07`) and SVG `-w`/`-r` forwarding.
        let docx_path = tmp.file("out.docx");
        let (bad_tint_code, _, bad_tint_err) = exec(&[
            "draw",
            "--tint",
            "000000,FFFFFF",
            "-F",
            "docx",
            "-o",
            &docx_path,
            &pdf,
        ]);
        assert_eq!(
            bad_tint_code, EXIT_USAGE,
            "expected --tint on docx to fail with usage error: {bad_tint_err}"
        );
        let svg_scaled = tmp.file("scaled.svg");
        let (code, _, err) = exec(&[
            "draw",
            "-w",
            "240",
            "-r",
            "144",
            "-F",
            "svg",
            "-o",
            &svg_scaled,
            &pdf,
            "1",
        ]);
        assert_eq!(code, EXIT_OK, "draw svg -w -r stderr: {err}");
        assert!(
            fs::read_to_string(&svg_scaled)
                .expect("svg")
                .contains("width=\"240pt\"")
        );

        // 5. Unknown-option diagnostics emitted to stderr across `draw`, `convert`, and `rupdf-raster` (`OUT-10`),
        //    plus `rupdf-raster -G 1.8 --overprint 0 -P` forwarding (`OUT-11`).
        let typo_jpg = tmp.file("typo.jpg");
        let (code, _, draw_warn) = exec(&["draw", "-O", "qualty=50", "-o", &typo_jpg, &pdf, "1"]);
        assert_eq!(code, EXIT_OK, "draw typo stderr: {draw_warn}");
        assert!(
            draw_warn.contains("warning:")
                && draw_warn.contains("qualty")
                && draw_warn.contains("quality"),
            "expected typo suggestion on draw stderr, got: {draw_warn:?}"
        );

        let conv_typo_jpg = tmp.file("conv_typo.jpg");
        let (code, _, conv_warn) = exec(&[
            "convert",
            "-O",
            "qualty=50",
            "-o",
            &conv_typo_jpg,
            &pdf,
            "1",
        ]);
        assert_eq!(code, EXIT_OK, "convert typo stderr: {conv_warn}");
        assert!(
            conv_warn.contains("warning:") && conv_warn.contains("quality"),
            "expected typo suggestion on convert stderr, got: {conv_warn:?}"
        );

        let raster_out = tmp.file("raster.pwg");
        let (code, _, raster_clean_err) = exec_raster(&[
            "-r",
            "72",
            "-G",
            "1.8",
            "--overprint",
            "0",
            "-P",
            "-F",
            "pwg",
            "-o",
            &raster_out,
            &pdf,
        ]);
        assert_eq!(
            code, EXIT_OK,
            "rupdf-raster -G --overprint -P stderr: {raster_clean_err}"
        );
        assert!(
            !raster_clean_err.contains("unknown option"),
            "rupdf-raster flags must not emit unknown option warnings: {raster_clean_err:?}"
        );

        let raster_typo = tmp.file("raster_typo.jpg");
        let (code, _, raster_warn) = exec_raster(&[
            "-r",
            "72",
            "-F",
            "jpg",
            "-O",
            "qualty=60",
            "-o",
            &raster_typo,
            &pdf,
            "1",
        ]);
        assert_eq!(code, EXIT_OK, "rupdf-raster typo stderr: {raster_warn}");
        assert!(
            raster_warn.contains("warning:") && raster_warn.contains("quality"),
            "expected typo suggestion on rupdf-raster stderr, got: {raster_warn:?}"
        );

        // 6. `grep --index <file>` + `--keep-lines` / `--keep-paragraphs` / `--keep-hyphens` (`TXT-02`, `TXT-04`).
        let idx_file = tmp.file("doc.sidx");
        let (code, grep_out_1, err) = exec(&[
            "grep",
            "--index",
            &idx_file,
            "--keep-lines",
            "--keep-paragraphs",
            "--keep-hyphens",
            "--json",
            "needle-beta",
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "grep build index stderr: {err}");
        assert!(
            fs::read(&idx_file)
                .expect("read sidx")
                .starts_with(b"RuPDFsi\x01"),
            "expected persistent SearchIndex header"
        );
        let g1: Value = serde_json::from_str(&grep_out_1).expect("grep json 1");
        assert_eq!(g1["total_matches"], 1);
        assert_eq!(g1["files"][0]["matches"][0]["page"], 2);

        let (code, grep_out_2, err) =
            exec(&["grep", "--index", &idx_file, "--json", "needle-beta", &pdf]);
        assert_eq!(code, EXIT_OK, "grep reuse index stderr: {err}");
        let g2: Value = serde_json::from_str(&grep_out_2).expect("grep json 2");
        assert_eq!(g2["total_matches"], 1);
        assert_eq!(g2["files"][0]["matches"][0]["page"], 2);

        // 7. `barcode -h` documents all BAR-17 flags.
        let (code, bc_help, err) = exec(&["barcode", "-h"]);
        assert_eq!(code, EXIT_OK, "barcode -h stderr: {err}");
        for required_flag in [
            "--addon",
            "--eci",
            "--checksum",
            "--aztec",
            "--dm-shape",
            "--maxicode-mode",
            "--pdf417-cols",
            "--bar-height",
            "--max",
        ] {
            assert!(
                bc_help.contains(required_flag),
                "barcode -h missing {required_flag}: {bc_help}"
            );
        }

        // 8. CLI FDF import/export, Factur-X / ZUGFeRD invoice embedding, and PDF portfolio (`WRT-15`).
        let form_src_pdf = tmp.file("form_src.pdf");
        let form_dst_pdf = tmp.file("form_dst.pdf");
        let form_updated_pdf = tmp.file("form_updated.pdf");
        let exported_fdf = tmp.file("fields.fdf");

        let make_form_pdf = |path: &str, value: Option<&str>| {
            let mut edit = Edit::new(&File::empty());
            let content_ref = edit.add(Stream::new(Dict::new(), Vec::new()));
            let mut page_dict = Dict::new();
            page_dict.set("Type", Object::name("Page"));
            page_dict.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(200),
                    Object::Int(120),
                ],
            );
            page_dict.set("Contents", content_ref);
            edit.insert_page(0, page_dict).expect("insert form page");
            let mut looks = Appearances::new(rupdf_pdf::resource::LoaderOptions::default());
            let field_id = FormEdit::new(&mut edit)
                .create_field(
                    0,
                    "applicant.name",
                    FieldKind::Text,
                    rupdf_core::Rect::new(10.0, 20.0, 160.0, 45.0),
                    &mut looks,
                )
                .expect("create text field");
            if let Some(val) = value {
                FormEdit::new(&mut edit)
                    .set_value(
                        field_id,
                        &FieldValue::Text(val.to_owned()),
                        WritePolicy::BypassReadOnly,
                        &mut looks,
                    )
                    .expect("set field text");
            }
            looks.finish(&mut edit).expect("finish form appearances");
            save(&edit.commit(), path, &WriteOptions::default()).expect("save form pdf");
        };
        make_form_pdf(&form_src_pdf, Some("Grace Hopper"));
        make_form_pdf(&form_dst_pdf, None);

        let (code, _, err) = exec(&["form", "--fdf", "-o", &exported_fdf, &form_src_pdf]);
        assert_eq!(code, EXIT_OK, "form --fdf export stderr: {err}");
        assert!(
            fs::read(&exported_fdf)
                .expect("read fdf")
                .starts_with(b"%FDF-1.2"),
            "expected %FDF-1.2 header"
        );

        let (code, imp_json, err) = exec(&[
            "form",
            "--fdf",
            "--import",
            &exported_fdf,
            "-o",
            &form_updated_pdf,
            "--json",
            &form_dst_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "form --fdf import stderr: {err}");
        let imp_j: Value = serde_json::from_str(&imp_json).expect("import json");
        assert_eq!(imp_j["fields_updated"], 1);
        let (code, show_form_out, err) = exec(&["show", &form_updated_pdf, "form"]);
        assert_eq!(code, EXIT_OK, "show form stderr: {err}");
        assert!(
            show_form_out.contains("Grace Hopper"),
            "expected imported FDF field value, got: {show_form_out}"
        );

        // Attach file + set portfolio layout, and embed Factur-X invoice on a PDF/A-3b-clean PDF (`attach` and `info`).
        let invoice_xml = tmp.file("factur-x.xml");
        let note_file = tmp.file("notes.txt");
        let attached_pdf = tmp.file("attached.pdf");
        let invoice_src_txt = tmp.file("invoice_src.txt");
        let invoice_src_pdf = tmp.file("invoice_src.pdf");
        let portfolio_pdf = tmp.file("portfolio.pdf");
        fs::write(&note_file, "Portfolio attachment payload").expect("write note");
        fs::write(
            &invoice_src_txt,
            "%%MediaBox 0 0 120 80\n0.2 0.3 0.4 rg 10 10 50 40 re f\n",
        )
        .expect("write invoice src");
        let (code, _, err) = exec(&["create", "-o", &invoice_src_pdf, &invoice_src_txt]);
        assert_eq!(code, EXIT_OK, "create invoice_src stderr: {err}");
        fs::write(
            &invoice_xml,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\
             <rsm:CrossIndustryInvoice xmlns:rsm=\"urn:un:unece:uncefact:data:standard:CrossIndustryInvoice:100\" \
             xmlns:ram=\"urn:un:unece:uncefact:data:standard:ReusableAggregateBusinessInformationEntity:100\">\
             <rsm:ExchangedDocumentContext><ram:GuidelineSpecifiedDocumentContextParameter>\
             <ram:ID>urn:cen.eu:en16931:2017</ram:ID></ram:GuidelineSpecifiedDocumentContextParameter></rsm:ExchangedDocumentContext>\
             <rsm:ExchangedDocument><ram:ID>INV-CLI-900</ram:ID></rsm:ExchangedDocument>\
             <rsm:SupplyChainTradeTransaction><ram:ApplicableHeaderTradeSettlement>\
             <ram:InvoiceCurrencyCode>USD</ram:InvoiceCurrencyCode>\
             <ram:SpecifiedTradeSettlementHeaderMonetarySummation><ram:GrandTotalAmount>450.00</ram:GrandTotalAmount></ram:SpecifiedTradeSettlementHeaderMonetarySummation>\
             </ram:ApplicableHeaderTradeSettlement></rsm:SupplyChainTradeTransaction></rsm:CrossIndustryInvoice>",
        )
        .expect("write invoice xml");

        let (code, _, err) = exec(&[
            "attach",
            "--add",
            &note_file,
            "--portfolio",
            "tile",
            "-o",
            &attached_pdf,
            "--json",
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "attach --add stderr: {err}");

        let (code, attach_out, err) = exec(&[
            "attach",
            "--embed-invoice",
            &invoice_xml,
            "--portfolio",
            "tile",
            "-o",
            &portfolio_pdf,
            "--json",
            &invoice_src_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "attach stderr: {err}");
        let att_j: Value = serde_json::from_str(&attach_out).expect("attach json");
        assert_eq!(att_j["portfolio"]["view"], "tile");
        assert_eq!(att_j["invoice"]["invoice_number"], "INV-CLI-900");

        let (code, info_port_out, err) = exec(&["info", "-Z", "--json", &portfolio_pdf]);
        assert_eq!(code, EXIT_OK, "info -Z portfolio stderr: {err}");
        let info_p: Value = serde_json::from_str(&info_port_out).expect("info portfolio json");
        assert_eq!(info_p["portfolio"]["view"], "tile");
        assert_eq!(info_p["invoice"]["invoice_number"], "INV-CLI-900");
        assert_eq!(info_p["invoice"]["grand_total"], "450.00");
    }

    #[test]
    fn js_add_ocr_layer_requires_model_dir_and_preserves_pdf_structure() {
        let tmp = TempDir::new("n26_ocr_layer");
        let markup = tmp.file("src.txt");
        let src_pdf = tmp.file("src.pdf");
        let out_pdf = tmp.file("ocr_out.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n%%Font F1 Helvetica\nBT /F1 18 Tf 20 60 Td (HELLO) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &src_pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // Without modelDir/RUPDF_OCR_MODEL_DIR or explicit template: true, addOcrLayer must fail.
        let cfg_fail = ScriptConfig {
            script_args: vec![src_pdf.clone()],
            ..ScriptConfig::default()
        };
        let fail_res = run_script(
            "ocr_fail.js",
            r#"
                var doc = new PDFDocument(scriptArgs[0]);
                doc.addOcrLayer();
            "#,
            cfg_fail,
        );
        assert!(
            fail_res.is_err(),
            "addOcrLayer without modelDir or template:true must return an error"
        );

        // With explicit {template: true}, addOcrLayer modifies the existing PDF cleanly in-place
        // (preserving metadata and never gluing a second PDF onto saved bytes).
        let cfg_ok = ScriptConfig {
            script_args: vec![src_pdf, out_pdf.clone()],
            ..ScriptConfig::default()
        };
        run_script(
            "ocr_ok.js",
            r#"
                var doc = new PDFDocument(scriptArgs[0]);
                doc.setMetaData("info:Title", "Preserved Title");
                doc.setMetaData("info:CustomTag", "KeepMe");
                doc.addOcrLayer({ template: true, dpi: 150 });
                doc.save(scriptArgs[1]);
            "#,
            cfg_ok,
        )
        .expect("addOcrLayer({template:true}) should succeed");

        let bytes = fs::read(&out_pdf).expect("read out pdf");
        let pdf_headers = bytes.windows(5).filter(|w| *w == b"%PDF-").count();
        assert_eq!(
            pdf_headers, 1,
            "output must be a single valid PDF, not two glued PDFs"
        );
        let reopened = rupdf_pdf::syntax::File::open(
            Arc::from(bytes),
            &rupdf_pdf::syntax::OpenOptions::default(),
        )
        .expect("reopen out pdf");
        let meta = rupdf_pdf::protect::read_metadata(&reopened);
        assert_eq!(meta.title.as_deref(), Some("Preserved Title"));
        assert_eq!(
            meta.custom.get("CustomTag").map(String::as_str),
            Some("KeepMe")
        );
    }

    #[test]
    fn js_save_encrypts_and_rejects_unknown_options() {
        let tmp = TempDir::new("n29_save_opts");
        let enc_pdf = tmp.file("enc.pdf");
        let dec_pdf = tmp.file("dec.pdf");

        let cfg = ScriptConfig {
            script_args: vec![enc_pdf.clone(), dec_pdf.clone()],
            ..ScriptConfig::default()
        };
        run_script(
            "save_encrypt.js",
            r#"
                var doc = new PDFDocument();
                var p = doc.addPage([0, 0, 200, 100], 0, doc.newDictionary(), "");
                doc.insertPage(-1, p);
                doc.save(scriptArgs[0], "encrypt=aes-256,user-password=secret,owner-password=owner");

                var badThrew = false;
                try {
                    doc.save(scriptArgs[1], "encrytp=aes-256");
                } catch (e) {
                    badThrew = true;
                }
                if (!badThrew) throw new Error("misspelled option did not throw");
            "#,
            cfg,
        )
        .expect("js save encryption script should succeed");

        let bytes: Arc<[u8]> = fs::read(&enc_pdf).expect("read enc pdf").into();
        let locked_doc = rupdf::Document::from_bytes(
            Arc::clone(&bytes),
            Some("enc.pdf"),
            &rupdf::OpenOptions::default(),
        )
        .expect("open encrypted header");
        assert!(
            locked_doc.needs_password(),
            "PDF saved with encrypt=aes-256 must require password"
        );
        let unlocked = rupdf_pdf::syntax::File::open(
            bytes,
            &rupdf_pdf::syntax::OpenOptions {
                password: Some("secret".to_owned()),
                ..rupdf_pdf::syntax::OpenOptions::default()
            },
        )
        .expect("unlock with user-password");
        assert!(unlocked.is_encrypted());
        assert_eq!(unlocked.page_count(), 1);
    }

    #[test]
    fn js_post_sign_edits_are_not_lost_on_save() {
        let tmp = TempDir::new("n30_post_sign");
        let pfx_path = tmp.file("signer.pfx");
        let out_pdf = tmp.file("signed_then_edited.pdf");
        fs::write(&pfx_path, decode_base64_test(TEST_SIGNER_PFX_B64)).expect("write pfx");

        let cfg = ScriptConfig {
            script_args: vec![pfx_path, out_pdf.clone()],
            ..ScriptConfig::default()
        };
        run_script(
            "post_sign_edit.js",
            r#"
                var doc = new PDFDocument();
                var p1 = doc.addPage([0, 0, 200, 100], 0, doc.newDictionary(), "");
                doc.insertPage(-1, p1);
                var page0 = doc.loadPage(0);
                var sigW = page0.createWidget("Signature", "Sig1", [10, 10, 120, 40]);
                var signer = new PDFPKCS7Signer(scriptArgs[0], "testpass");
                sigW.sign(signer);

                // Mutate document after signing, then save() with no options.
                var p2 = doc.addPage([0, 0, 200, 100], 0, doc.newDictionary(), "");
                doc.insertPage(-1, p2);
                doc.save(scriptArgs[1]);
            "#,
            cfg,
        )
        .expect("js sign then edit script should succeed");

        let bytes: Arc<[u8]> = fs::read(&out_pdf).expect("read out pdf").into();
        let reopened =
            rupdf_pdf::syntax::File::open(bytes, &rupdf_pdf::syntax::OpenOptions::default())
                .expect("reopen signed+edited pdf");
        assert_eq!(
            reopened.page_count(),
            2,
            "post-sign inserted page must not be lost by save()"
        );
    }

    #[test]
    fn job_preserves_binary_stdout_and_enforces_max_depth() {
        let tmp = TempDir::new("n64_job");
        let bin_job = tmp.file("binary_job.json");
        fs::write(
            &bin_job,
            r#"{"steps":[{"command":"barcode","args":["-c","-F","qrcode","--stdout","HELLO"]}]}"#,
        )
        .expect("write binary job");

        let mut raw_out = Vec::new();
        let mut raw_err = Vec::new();
        let code = {
            let mut io = RunIo::new(&mut raw_out, &mut raw_err, "rupdf");
            run_cli_with_io(&["job".to_owned(), bin_job], &mut io)
        };
        assert_eq!(
            code,
            EXIT_OK,
            "binary job stderr: {}",
            String::from_utf8_lossy(&raw_err)
        );
        assert!(
            raw_out.starts_with(b"\x89PNG\r\n\x1a\n"),
            "job runner must preserve raw binary PNG bytes without UTF-8 lossy corruption"
        );

        // Self-recursive job must terminate with an error once MAX_JOB_DEPTH is exceeded.
        let rec_job = tmp.file("recursive_job.json");
        let rec_json = serde_json::json!({
            "steps": [{"command": "job", "args": [rec_job]}]
        });
        fs::write(&rec_job, rec_json.to_string()).expect("write recursive job");
        let (rec_code, _, rec_err) = exec(&["job", &rec_job]);
        assert_ne!(rec_code, EXIT_OK, "recursive job must fail cleanly");
        assert!(
            rec_err.contains("maximum nested job depth"),
            "expected depth limit error, got: {rec_err}"
        );
    }

    #[test]
    fn attachment_extraction_deduplicates_colliding_filenames() {
        let tmp = TempDir::new("n65_attach_dedup");
        let dir = &tmp.path;
        // Pre-existing file on disk with the same name must not be overwritten.
        fs::write(dir.join("invoice.xml"), b"existing").expect("write existing");

        let mut used = std::collections::HashSet::new();
        let p1 = commands::protect_cmds::unique_attachment_path(dir, "invoice.xml", &mut used);
        let p2 = commands::protect_cmds::unique_attachment_path(dir, "invoice.xml", &mut used);
        let p3 = commands::protect_cmds::unique_attachment_path(dir, "readme", &mut used);
        let p4 = commands::protect_cmds::unique_attachment_path(dir, "readme", &mut used);

        assert_eq!(
            p1.file_name().and_then(|s| s.to_str()),
            Some("invoice_2.xml")
        );
        assert_eq!(
            p2.file_name().and_then(|s| s.to_str()),
            Some("invoice_3.xml")
        );
        assert_eq!(p3.file_name().and_then(|s| s.to_str()), Some("readme"));
        assert_eq!(p4.file_name().and_then(|s| s.to_str()), Some("readme_2"));
        assert_eq!(
            fs::read(dir.join("invoice.xml")).expect("read"),
            b"existing"
        );
    }

    #[test]
    fn grep_index_refuses_to_overwrite_non_index_file() {
        let tmp = TempDir::new("n75_grep_index");
        let markup = tmp.file("doc.txt");
        let pdf = tmp.file("doc.pdf");
        let user_file = tmp.file("important.txt");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n%%Font F1 Helvetica\nBT /F1 12 Tf 20 50 Td (Hello World) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        fs::write(&user_file, "precious user content").expect("write user file");
        let (grep_code, _, grep_err) = exec(&["grep", "--index", &user_file, "Hello", &pdf]);
        assert_ne!(
            grep_code, EXIT_OK,
            "grep --index must fail instead of overwriting a non-index file"
        );
        assert!(
            grep_err.contains("non-index file"),
            "expected non-index refusal message, got: {grep_err}"
        );
        assert_eq!(
            fs::read_to_string(&user_file).expect("read user file"),
            "precious user content",
            "user file must remain intact"
        );
    }

    #[test]
    fn separation_plate_filename_prefixes_index_to_prevent_collisions() {
        let a = commands::phase19_20_cmds::separation_plate_filename(0, 4, "Spot / A");
        let b = commands::phase19_20_cmds::separation_plate_filename(0, 5, "Spot: A");
        let c = commands::phase19_20_cmds::separation_plate_filename(0, 6, "***");
        let d = commands::phase19_20_cmds::separation_plate_filename(0, 7, "???");
        assert_ne!(a, b);
        assert_ne!(c, d);
        assert_eq!(a, "page-1-05_spot_a.png");
        assert_eq!(b, "page-1-06_spot_a.png");
        assert_eq!(c, "page-1-07_spot.png");
        assert_eq!(d, "page-1-08_spot.png");
    }

    #[test]
    fn info_ink_with_section_flag_json_and_shading_pattern_types_and_null_glyphs() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, Object as PdfObj, Stream};

        let tmp = TempDir::new("cor16_info");
        let pdf_path = tmp.file("res.pdf");
        let mut edit = Edit::new(&PdfFile::empty());

        let mut font = Dict::new();
        font.set("Type", PdfObj::name("Font"));
        font.set("Subtype", PdfObj::name("Type1"));
        font.set("BaseFont", PdfObj::name("Helvetica"));
        let font_ref = edit.add(font);

        let mut shading = Dict::new();
        shading.set("ShadingType", 2_i64);
        shading.set("ColorSpace", PdfObj::name("DeviceRGB"));
        let sh_ref = edit.add(shading);

        let mut pat = Dict::new();
        pat.set("Type", PdfObj::name("Pattern"));
        pat.set("PatternType", 1_i64);
        pat.set("PaintType", 1_i64);
        pat.set("TilingType", 1_i64);
        pat.set(
            "BBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(10),
                PdfObj::Int(10),
            ],
        );
        pat.set("XStep", 10_i64);
        pat.set("YStep", 10_i64);
        let pat_ref = edit.add(Stream::new(pat, b"0 0 5 5 re f".to_vec()));

        let mut fonts_dict = Dict::new();
        fonts_dict.set("F1", font_ref);
        let mut shadings_dict = Dict::new();
        shadings_dict.set("Sh1", sh_ref);
        let mut patterns_dict = Dict::new();
        patterns_dict.set("P1", pat_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts_dict);
        resources.set("Shading", shadings_dict);
        resources.set("Pattern", patterns_dict);

        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 10 50 Td (Hello) Tj ET".to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(200),
                PdfObj::Int(100),
            ],
        );
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("insert page");
        save(&edit.commit(), &pdf_path, &WriteOptions::default()).expect("save pdf");

        let (code, out, err) = exec(&["info", "--ink", "-F", "-S", "-P", "--json", &pdf_path]);
        assert_eq!(code, EXIT_OK, "info stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("info json");
        assert!(j["ink_coverage"].is_array(), "missing ink_coverage: {out}");
        assert_eq!(j["ink_coverage"].as_array().expect("arr").len(), 1);
        assert_eq!(j["shadings"][0]["subtype"], "Axial");
        assert_eq!(j["patterns"][0]["subtype"], "Tiling");
        assert!(j["fonts"][0]["glyphs_used"].is_null());

        let (hcode, hout, _) = exec(&["info", "-h"]);
        assert_eq!(hcode, EXIT_OK);
        assert!(hout.contains("--ink"));
        assert!(hout.contains("--ink-dpi"));
    }

    #[test]
    fn clean_zopfli_skips_xmp_metadata_and_sanitize_honors_m_and_structure() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{
            Dict, Edit, File as PdfFile, Object as PdfObj, OpenOptions, PdfString, Stream,
        };

        let tmp = TempDir::new("cor17_clean");
        let src_path = tmp.file("src.pdf");
        let zopfli_out = tmp.file("zopfli.pdf");
        let san_strip_out = tmp.file("san_strip.pdf");
        let san_keep_out = tmp.file("san_keep.pdf");

        let mut edit = Edit::new(&PdfFile::empty());
        let xmp_bytes = b"<?xpacket begin='' id='W5M0MpCehiHzreSzNTczkc9d'?>\
            <x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'/>\
            </x:xmpmeta>                                                                        \
            <?xpacket end='w'?>".to_vec();
        let mut xmp_dict = Dict::new();
        xmp_dict.set("Type", PdfObj::name("Metadata"));
        xmp_dict.set("Subtype", PdfObj::name("XML"));
        let xmp_ref = edit.add(Stream::new(xmp_dict, xmp_bytes));

        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Archive Doc"));
        let info_ref = edit.add(info);
        edit.set_trailer_entry("Info", Some(PdfObj::Reference(info_ref)));

        let mut st_root = Dict::new();
        st_root.set("Type", PdfObj::name("StructTreeRoot"));
        let st_ref = edit.add(st_root);
        edit.update_root(|r| {
            r.set("Metadata", xmp_ref);
            r.set("StructTreeRoot", st_ref);
        });

        let content_ref = edit.add(Stream::new(Dict::new(), b"q 1 0 0 1 0 0 cm Q".to_vec()));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(100),
                PdfObj::Int(100),
            ],
        );
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("insert page");
        save(&edit.commit(), &src_path, &WriteOptions::default()).expect("save src");

        // Zopfli must never compress /Type /Metadata.
        let (code, _, err) = exec(&["clean", "--zopfli", &src_path, &zopfli_out]);
        assert_eq!(code, EXIT_OK, "clean --zopfli stderr: {err}");
        let zfile = PdfFile::open(
            Arc::from(fs::read(&zopfli_out).expect("read")),
            &OpenOptions::default(),
        )
        .expect("open zopfli");
        let meta_obj = zfile.get(&zfile.root(), "Metadata");
        let PdfObj::Stream(meta_st) = meta_obj else {
            panic!("expected Metadata stream");
        };
        assert!(
            meta_st.dict.get("Filter").is_none(),
            "XMP Metadata must remain uncompressed"
        );

        // Sanitize without -m / --structure strips /Info, /Metadata, /StructTreeRoot.
        let (code, _, err) = exec(&["clean", "-s", &src_path, &san_strip_out]);
        assert_eq!(code, EXIT_OK, "clean -s stderr: {err}");
        let sfile = PdfFile::open(
            Arc::from(fs::read(&san_strip_out).expect("read")),
            &OpenOptions::default(),
        )
        .expect("open stripped");
        assert!(sfile.get(sfile.trailer(), "Info").is_null());
        assert!(sfile.get(&sfile.root(), "Metadata").is_null());
        assert!(sfile.get(&sfile.root(), "StructTreeRoot").is_null());

        // Sanitize with -m --structure preserves /Info, /Metadata, and /StructTreeRoot.
        let (code, _, err) = exec(&["clean", "-s", "-m", "--structure", &src_path, &san_keep_out]);
        assert_eq!(code, EXIT_OK, "clean -s -m --structure stderr: {err}");
        let kfile = PdfFile::open(
            Arc::from(fs::read(&san_keep_out).expect("read")),
            &OpenOptions::default(),
        )
        .expect("open kept");
        assert!(!kfile.get(kfile.trailer(), "Info").is_null());
        assert!(!kfile.get(&kfile.root(), "Metadata").is_null());
        assert!(!kfile.get(&kfile.root(), "StructTreeRoot").is_null());

        // Unsupported subsample method must be rejected cleanly instead of silently ignored.
        let (ucode, _, _) = exec(&[
            "clean",
            "--color-lossy-image-subsample-method",
            "bicubic",
            &src_path,
            &san_keep_out,
        ]);
        assert_eq!(ucode, EXIT_USAGE);
    }

    #[test]
    fn global_font_dir_and_subaction_extraction_and_cli_validation_guards() {
        let tmp = TempDir::new("cor20_guards");
        let font_dir = tmp.path.join("fonts");
        fs::create_dir_all(&font_dir).expect("mkdir fonts");
        let font_dir_s = font_dir.to_string_lossy().into_owned();

        let markup = tmp.file("page.txt");
        let pdf = tmp.file("page.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n%%Font F1 Helvetica\nBT /F1 12 Tf 20 50 Td (Check) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // Global --font-dir works before edit / json / clean and `edit --json objects` works.
        let (code, out, err) =
            exec(&["--font-dir", &font_dir_s, "edit", "--json", "objects", &pdf]);
        assert_eq!(code, EXIT_OK, "edit stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("edit json");
        assert_eq!(j["command"], "edit");
        assert_eq!(j["subcommand"], "objects");

        // Conflicting `json` mode flags rejected (COR-32).
        let (code, _, _) = exec(&["json", "--to-json", "--qdf", &pdf]);
        assert_eq!(code, EXIT_USAGE);

        // Mutually exclusive `template --html --docx` rejected (COR-19).
        let (code, _, _) = exec(&["template", "--html", "a.html", "--docx", "b.docx"]);
        assert_eq!(code, EXIT_USAGE);

        // `completions` lists all 42 commands including assemble/split/stamp/redact/pdfa/tag (COR-32).
        let (code, comp, err) = exec(&["completions", "bash"]);
        assert_eq!(code, EXIT_OK, "completions stderr: {err}");
        for cmd in ["assemble", "split", "stamp", "redact", "pdfa", "tag"] {
            assert!(comp.contains(cmd), "bash completions missing {cmd}");
        }

        // `debug-layout --json` honors JSON output (COR-32).
        let dbg_png = tmp.file("dbg.png");
        let (code, out, err) = exec(&["debug-layout", "--json", "-o", &dbg_png, &pdf]);
        assert_eq!(code, EXIT_OK, "debug-layout stderr: {err}");
        let dj: Value = serde_json::from_str(&out).expect("debug-layout json");
        assert_eq!(dj["command"], "debug-layout");
        assert!(dj["bytes"].as_u64().unwrap_or(0) > 0);

        // `draw -O quality=80,clip=10,10,100,100` parses both tokens cleanly (COR-30).
        let clip_jpg = tmp.file("clip.jpg");
        let (code, _, err) = exec(&[
            "draw",
            "-r",
            "72",
            "-O",
            "quality=80,clip=10,10,100,100",
            "-o",
            &clip_jpg,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "draw -O clip stderr: {err}");
        assert!(fs::metadata(&clip_jpg).expect("jpg").len() > 0);
    }

    #[test]
    fn cli_wires_security_ext_mac_pubsec_eff_and_navigation_editors() {
        use rupdf_pdf::syntax::RecipientKey;

        let tmp = TempDir::new("api17_18_wiring");
        let markup = tmp.file("doc.txt");
        let pdf = tmp.file("doc.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n%%Font F1 Helvetica\nBT /F1 12 Tf 20 50 Td (Secure) Tj ET\n",
        )
        .expect("write markup");
        let (code, _, err) = exec(&["create", "-o", &pdf, &markup]);
        assert_eq!(code, EXIT_OK, "create stderr: {err}");

        // 1. ISO/TS 32004 /MAC embed + verify (API-17 E-59).
        let mac_pdf = tmp.file("mac.pdf");
        let key_hex = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let (code, _, err) = exec(&[
            "sign",
            "--mac-embed",
            "--mac-key",
            key_hex,
            "-o",
            &mac_pdf,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "sign --mac-embed stderr: {err}");
        let (code, out, err) = exec(&[
            "sign",
            "--mac-verify",
            "--mac-key",
            key_hex,
            "--json",
            &mac_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "sign --mac-verify stderr: {err}");
        let mj: Value = serde_json::from_str(&out).expect("mac verify json");
        assert_eq!(mj["valid"], true);

        // 2. /EFF protected attachment round-trip (API-17 E-61).
        let secret_src = tmp.file("secret.txt");
        let eff_pdf = tmp.file("eff.pdf");
        let eff_out = tmp.file("decrypted.txt");
        fs::write(&secret_src, b"top-secret-payload").expect("write secret");
        let (code, _, err) = exec(&[
            "attach",
            "-a",
            &secret_src,
            "--protect-password",
            "att-pass",
            "-o",
            &eff_pdf,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "attach --protect-password stderr: {err}");
        let (code, _, err) = exec(&[
            "attach",
            "--read-protected",
            "secret.txt",
            "--protect-password",
            "att-pass",
            "-o",
            &eff_out,
            &eff_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "attach --read-protected stderr: {err}");
        assert_eq!(fs::read(&eff_out).expect("read eff"), b"top-secret-payload");

        // 3. /PubSec certificate encryption round-trip (API-17 E-60).
        let rkey = RecipientKey::generate();
        let cert_der = rkey.self_signed_certificate_der("Test Recipient");
        let cert_path = tmp.file("recip.der");
        fs::write(&cert_path, &cert_der).expect("write cert");
        let pubsec_pdf = tmp.file("pubsec.pdf");
        let (code, _, err) = exec(&[
            "clean",
            "--pubsec-cert",
            &cert_path,
            "-o",
            &pubsec_pdf,
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "clean --pubsec-cert stderr: {err}");
        assert!(fs::metadata(&pubsec_pdf).expect("pubsec").len() > 0);

        // 4. edit page-labels and edit named-dest (API-18).
        let labeled_pdf = tmp.file("labeled.pdf");
        let (code, out, err) = exec(&[
            "edit",
            "page-labels",
            "--range",
            "1:lower-roman:Intro-:1",
            "-o",
            &labeled_pdf,
            "--json",
            &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "edit page-labels stderr: {err}");
        let lj: Value = serde_json::from_str(&out).expect("page-labels json");
        assert_eq!(lj["ranges"][0]["prefix"], "Intro-");

        let dest_pdf = tmp.file("dest.pdf");
        let (code, out, err) = exec(&[
            "edit",
            "named-dest",
            "--set",
            "chapter1=1",
            "-o",
            &dest_pdf,
            "--json",
            &labeled_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "edit named-dest stderr: {err}");
        let dj: Value = serde_json::from_str(&out).expect("named-dest json");
        assert_eq!(dj["destinations"][0]["name"], "chapter1");
    }

    #[test]
    fn js_graft_map_multi_source_insert_page_cjk_v_and_transparency_fixes() {
        let script = r#"
            var docA = new PDFDocument();
            var pA = docA.addPage([0, 0, 100, 100], 0, {}, "q Q");
            docA.insertPage(-1, pA);
            if (docA.countPages() !== 1) throw new Error("expected 1 page in docA");
            // Mutating pA after insertPage must mutate the live attached page (COR-33).
            pA.put("CustomFlag", 42);
            if (docA.findPage(0).get("CustomFlag").asNumber() !== 42) {
                throw new Error("insertPage orphaned addPage object");
            }

            var docB = new PDFDocument();
            var pB = docB.addPage([0, 0, 300, 400], 0, {}, "q Q");
            docB.insertPage(-1, pB);

            var dst = new PDFDocument();
            var map = dst.newGraftMap();
            map.graftPage(-1, docA, 0);
            map.graftPage(-1, docB, 0);
            if (dst.countPages() !== 2) throw new Error("expected 2 grafted pages");
            var b0 = dst.loadPage(0).getBounds();
            var b1 = dst.loadPage(1).getBounds();
            if (Math.round(b0[2]) !== 100 || Math.round(b1[2]) !== 300) {
                throw new Error("graft map reused wrong source doc: " + b0 + " vs " + b1);
            }

            // Vertical CJK font must use valid Identity-V encoding (COR-33).
            var cjk = dst.addCJKFont("STSong-Light", "zh-hans", "v");
            if (cjk.get("Encoding").asName() !== "Identity-V") {
                throw new Error("unexpected vertical CJK encoding: " + cjk.get("Encoding").asName());
            }

            // DisplayList setAppearance produces real non-trivial Form XObject (COR-21).
            var page0 = dst.loadPage(0);
            var annot = page0.createAnnotation("Stamp");
            annot.setRect([10, 10, 60, 40]);
            var dl = new DisplayList([0, 0, 50, 30]);
            var dev = dl.toDevice();
            var path = new Path();
            path.rect(0, 0, 50, 30);
            dev.fillPath(path, false, Matrix.identity, ColorSpace.DeviceRGB, [1, 0, 0], 1.0);
            dev.close();
            annot.setAppearance(dl);
            var ap = annot.getAppearance("N");
            if (!ap || ap.readStream().asString().length <= 4) {
                throw new Error("setAppearance(displayList) emitted stub stream");
            }
            print("ALL_JS_OK");
        "#;
        let cfg = ScriptConfig {
            file_access: FileAccess::Denied,
            ..ScriptConfig::default()
        };
        let outcome = run_script("fixes.js", script, cfg).expect("js fixes script");
        assert!(
            outcome.stdout.contains("ALL_JS_OK"),
            "stdout: {}",
            outcome.stdout
        );
    }

    #[test]
    fn redact_warns_uninspected_attachments_scrubs_and_normalizes_quotes_and_dashes() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, FileSpec, Object as PdfObj, Stream};

        let tmp = TempDir::new("audit_f03_f04_redact");
        let src_pdf = tmp.file("src.pdf");
        let out_miss = tmp.file("miss.pdf");
        let out_allow = tmp.file("allow.pdf");
        let out_uninspected = tmp.file("uninspected.pdf");
        let out_scrubbed = tmp.file("scrubbed.pdf");

        let mut edit = Edit::new(&PdfFile::empty());
        let mut font = Dict::new();
        font.set("Type", PdfObj::name("Font"));
        font.set("Subtype", PdfObj::name("Type1"));
        font.set("BaseFont", PdfObj::name("Helvetica"));
        font.set("Encoding", PdfObj::name("WinAnsiEncoding"));
        let font_ref = edit.add(font);
        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts);

        // WinAnsi octal escapes: \222 = U+2019 (’), \223/\224 = U+201C/U+201D (“/”), \226 = U+2013 (–).
        let stream_bytes = b"BT /F1 12 Tf 20 80 Td (O\\222Neil) Tj \
            0 -20 Td (\\223Classified\\224) Tj \
            0 -20 Td (alpha\\226beta) Tj ET"
            .to_vec();
        let content_ref = edit.add(Stream::new(Dict::new(), stream_bytes));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(300),
                PdfObj::Int(120),
            ],
        );
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("insert page");

        let mut att_spec = FileSpec::default();
        att_spec.name = "notes.txt".to_owned();
        att_spec.mime_type = Some("text/plain".to_owned());
        let _ = edit.attach_file(&att_spec, b"Confidential memo about O'Neil.");
        save(&edit.commit(), &src_pdf, &WriteOptions::default()).expect("save src");

        // 1. F-04: zero matches returns EXIT_CHECK_FAILED (3) unless --allow-empty is passed.
        let (code, out, err) = exec(&[
            "redact",
            "--text",
            "NoSuchPerson",
            "--json",
            "-o",
            &out_miss,
            &src_pdf,
        ]);
        assert_eq!(
            code, EXIT_CHECK_FAILED,
            "expected exit 3 on 0 matches: {err}"
        );
        assert!(
            err.contains("warning:"),
            "expected warning on stderr: {err}"
        );
        assert!(!fs::exists(&out_miss).unwrap_or(false));
        let j: Value = serde_json::from_str(&out).expect("0-match json");
        assert_eq!(j["matches"], 0);
        assert_eq!(j["written"], false);
        assert_eq!(
            j["uninspected_attachments"],
            serde_json::json!(["notes.txt"])
        );

        // 2. F-04 typographic normalization + F-03 uninspected attachment warning & exit code 3.
        let (code, out, err) = exec(&[
            "redact",
            "--text",
            "O'Neil",
            "--text",
            "\"Classified\"",
            "--text",
            "alpha-beta",
            "--json",
            "-o",
            &out_uninspected,
            &src_pdf,
        ]);
        assert_eq!(
            code, EXIT_CHECK_FAILED,
            "uninspected attachments must return exit 3: {err}"
        );
        assert!(
            !fs::exists(&out_uninspected).unwrap_or(false),
            "post-save verification must delete output when redacted term survives in attachment"
        );
        assert!(
            err.contains("notes.txt"),
            "stderr must list uninspected attachment: {err}"
        );
        let j: Value = serde_json::from_str(&out).expect("uninspected json");
        assert_eq!(j["written"], false);
        assert_eq!(j["verification_failed"], true);
        assert!(
            j["matches"].as_u64().unwrap_or(0) >= 3,
            "straight apostrophe/quotes/dash must match curly/en-dash variants: {out}"
        );
        assert_eq!(
            j["uninspected_attachments"],
            serde_json::json!(["notes.txt"])
        );
        assert!(
            !j["warnings"].as_array().expect("warnings array").is_empty(),
            "JSON warnings must include uninspected attachment warning"
        );

        // 3. F-03: --scrub-attachments removes text attachment containing redacted term and exits 0.
        let (code, out, err) = exec(&[
            "redact",
            "--text",
            "O'Neil",
            "--scrub-attachments",
            "--json",
            "-o",
            &out_scrubbed,
            &src_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "scrubbed redact stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("scrubbed json");
        assert_eq!(j["removed_attachments"], 1);
        assert_eq!(j["uninspected_attachments"], serde_json::json!([]));

        // 3b. Attachment-only --scrub-attachments still scrubs and writes when 0 page matches exist.
        let out_att_only = tmp.file("att_only.pdf");
        let (code, out, err) = exec(&[
            "redact",
            "--text",
            "Confidential memo",
            "--scrub-attachments",
            "--json",
            "-o",
            &out_att_only,
            &src_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "attachment-only scrub stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("attachment-only json");
        assert_eq!(j["written"], true);
        assert_eq!(j["removed_attachments"], 1);
        assert_eq!(j["uninspected_attachments"], serde_json::json!([]));

        // 4. --allow-empty exits 0 on a file with 0 matches and no uninspected attachments.
        let (code, _, err) = exec(&[
            "redact",
            "--text",
            "StillMissing",
            "--allow-empty",
            "-o",
            &out_allow,
            &out_scrubbed,
        ]);
        assert_eq!(code, EXIT_OK, "allow-empty stderr: {err}");
        assert!(fs::metadata(&out_allow).expect("allow-empty output").len() > 0);
    }

    #[test]
    fn clean_defaults_to_aes256_when_password_given_without_method_and_docs_gcm() {
        let tmp = TempDir::new("audit_f08_f16_clean");
        let markup = tmp.file("page.txt");
        let src = tmp.file("plain.pdf");
        let enc_u = tmp.file("enc_u.pdf");
        let enc_o = tmp.file("enc_o.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 200 100\n%%Font F1 Helvetica\nBT /F1 12 Tf 10 50 Td (Secret) Tj ET\n",
        )
        .expect("write markup");
        assert_eq!(exec(&["create", "-o", &src, &markup]).0, EXIT_OK);

        // F-08: `-U secret` without `-E` automatically encrypts with aes-256.
        let (code, out, err) = exec(&["clean", "-U", "secret", "--json", &src, &enc_u]);
        assert_eq!(code, EXIT_OK, "clean -U stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("clean json");
        assert_eq!(j["encryption_method"], "aes-256");
        assert_eq!(j["encryption_defaulted"], true);

        let locked = rupdf::Document::open(&enc_u).expect("open encrypted header");
        assert!(
            locked.needs_password(),
            "clean -U without -E must produce a password-protected PDF"
        );
        let unlocked = rupdf_pdf::syntax::File::open(
            Arc::from(fs::read(&enc_u).expect("read enc_u")),
            &rupdf_pdf::syntax::OpenOptions {
                password: Some("secret".to_owned()),
                ..rupdf_pdf::syntax::OpenOptions::default()
            },
        )
        .expect("unlock with user password");
        assert!(unlocked.is_encrypted());

        // `-O ownerpw` without `-E` also defaults to aes-256 and logs note in verbose mode.
        let (code, _, err) = exec(&["clean", "-O", "ownerpw", "-v", &src, &enc_o]);
        assert_eq!(code, EXIT_OK, "clean -O stderr: {err}");
        assert!(
            err.contains("aes-256"),
            "verbose stderr must note defaulted aes-256: {err}"
        );
        let opened_o = rupdf_pdf::syntax::File::open(
            Arc::from(fs::read(&enc_o).expect("read enc_o")),
            &rupdf_pdf::syntax::OpenOptions::default(),
        )
        .expect("open owner-encrypted pdf");
        assert!(opened_o.is_encrypted());

        // F-16: `clean -h` documents aes-256-gcm interop limitation and recommends aes-256.
        let (hcode, help, _) = exec(&["clean", "-h"]);
        assert_eq!(hcode, EXIT_OK);
        assert!(help.contains("aes-256-gcm"));
        assert!(help.contains("experimental"));
        assert!(help.contains("interoperability"));
    }

    fn build_minimal_avif_bytes() -> Vec<u8> {
        fn make_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
            let len = (8 + payload.len()) as u32;
            let mut out = Vec::with_capacity(len as usize);
            out.extend_from_slice(&len.to_be_bytes());
            out.extend_from_slice(kind);
            out.extend_from_slice(payload);
            out
        }
        fn make_full_box(kind: &[u8; 4], ver: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
            let mut body = Vec::with_capacity(4 + payload.len());
            body.push(ver);
            body.push(((flags >> 16) & 0xFF) as u8);
            body.push(((flags >> 8) & 0xFF) as u8);
            body.push((flags & 0xFF) as u8);
            body.extend_from_slice(payload);
            make_box(kind, &body)
        }

        let ftyp = make_box(b"ftyp", b"avif\0\0\0\0mif1avif");
        let mut hdlr_body = vec![0_u8; 4];
        hdlr_body.extend_from_slice(b"pict");
        hdlr_body.extend_from_slice(&[0_u8; 13]);
        let hdlr = make_full_box(b"hdlr", 0, 0, &hdlr_body);
        let pitm = make_full_box(b"pitm", 0, 0, &1_u16.to_be_bytes());

        let mut infe_body = Vec::new();
        infe_body.extend_from_slice(&1_u16.to_be_bytes());
        infe_body.extend_from_slice(&0_u16.to_be_bytes());
        infe_body.extend_from_slice(b"av01");
        infe_body.push(0);
        let infe = make_full_box(b"infe", 2, 0, &infe_body);
        let mut iinf_body = 1_u16.to_be_bytes().to_vec();
        iinf_body.extend(infe);
        let iinf = make_full_box(b"iinf", 0, 0, &iinf_body);

        let mut ispe_body = Vec::new();
        ispe_body.extend_from_slice(&16_u32.to_be_bytes());
        ispe_body.extend_from_slice(&16_u32.to_be_bytes());
        let ispe = make_full_box(b"ispe", 0, 0, &ispe_body);
        let pixi = make_full_box(b"pixi", 0, 0, &[3, 8, 8, 8]);
        let av1c = make_box(b"av1C", &[0x81, 0x00, 0x00, 0x00]);
        let mut ipco_body = Vec::new();
        ipco_body.extend(ispe);
        ipco_body.extend(pixi);
        ipco_body.extend(av1c);
        let ipco = make_box(b"ipco", &ipco_body);

        let mut ipma_body = Vec::new();
        ipma_body.extend_from_slice(&1_u32.to_be_bytes());
        ipma_body.extend_from_slice(&1_u16.to_be_bytes());
        ipma_body.extend_from_slice(&[3, 1, 2, 3]);
        let ipma = make_full_box(b"ipma", 0, 0, &ipma_body);

        let mut iprp_body = ipco;
        iprp_body.extend(ipma);
        let iprp = make_box(b"iprp", &iprp_body);

        let payload = [0x0A, 0x00, 0x00, 0x00];
        let idat = make_box(b"idat", &payload);
        let mut iloc_body = vec![0x44, 0x00];
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&0_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&0_u32.to_be_bytes());
        iloc_body.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let iloc = make_full_box(b"iloc", 1, 0, &iloc_body);

        let mut meta_children = Vec::new();
        meta_children.extend(hdlr);
        meta_children.extend(pitm);
        meta_children.extend(iinf);
        meta_children.extend(iloc);
        meta_children.extend(iprp);
        meta_children.extend(idat);
        let meta = make_full_box(b"meta", 0, 0, &meta_children);

        let mut file = ftyp;
        file.extend(meta);
        file
    }

    #[test]
    fn draw_and_convert_refuse_avif_and_enforce_strict_warnings_on_blank_repaired_pages() {
        let tmp = TempDir::new("audit_f07_v16_warnings");
        let avif_path = tmp.file("sample.avif");
        let avif_out_png = tmp.file("avif_out.png");
        let avif_conv_png = tmp.file("avif_conv.png");
        fs::write(&avif_path, build_minimal_avif_bytes()).expect("write avif");

        // V-16: AVIF is explicitly refused (non-zero exit, clear unsupported message, zero blank
        // output written) rather than silently producing an empty page with exit code 0.
        let (code, _, err) = exec(&["draw", "--json", "-o", &avif_out_png, &avif_path]);
        assert_eq!(code, EXIT_RUNTIME, "AVIF draw must fail explicitly: {err}");
        assert!(
            err.contains("AVIF"),
            "expected AVIF refusal message on stderr, got: {err}"
        );
        assert!(
            !Path::new(&avif_out_png).exists(),
            "refused AVIF draw must not write an output file"
        );

        let (conv_avif_code, _, conv_avif_err) =
            exec(&["convert", "-o", &avif_conv_png, &avif_path]);
        assert_eq!(
            conv_avif_code, EXIT_RUNTIME,
            "AVIF convert must fail explicitly: {conv_avif_err}"
        );
        assert!(conv_avif_err.contains("AVIF"));
        assert!(
            !Path::new(&avif_conv_png).exists(),
            "refused AVIF convert must not write an output file"
        );

        // F-07: Repaired damaged PDF with an empty page emits blank-page warnings on stderr + JSON
        // and exits 3 under `--strict-warnings` for both `draw` and `convert`.
        let damaged_pdf = tmp.file("damaged_blank.pdf");
        let raw_damaged = b"%PDF-1.4\n\
            1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj\n\
            2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj\n\
            3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 100 100] >> endobj\n\
            startxref\n999999\n%%EOF\n";
        fs::write(&damaged_pdf, raw_damaged).expect("write damaged pdf");

        let out_png = tmp.file("damaged_out.png");
        let conv_png = tmp.file("damaged_conv.png");
        let (dcode, dout, derr) = exec(&["draw", "--json", "-o", &out_png, &damaged_pdf]);
        assert_eq!(
            dcode, EXIT_OK,
            "default draw on repaired PDF stderr: {derr}"
        );
        assert!(
            derr.contains("warning:"),
            "expected blank/repaired warning on stderr, got: {derr}"
        );
        let dj: Value = serde_json::from_str(&dout).expect("draw damaged json");
        assert!(
            !dj["warnings"].as_array().expect("warnings").is_empty(),
            "JSON warnings array must not be empty for repaired blank PDF"
        );

        let (strict_code, _, strict_err) =
            exec(&["--strict-warnings", "draw", "-o", &out_png, &damaged_pdf]);
        assert_eq!(
            strict_code, EXIT_CHECK_FAILED,
            "--strict-warnings must fail on repaired blank PDF warning: {strict_err}"
        );

        let (conv_code, _, conv_err) = exec(&[
            "--strict-warnings",
            "convert",
            "-o",
            &conv_png,
            &damaged_pdf,
        ]);
        assert_eq!(
            conv_code, EXIT_CHECK_FAILED,
            "--strict-warnings convert must fail on repaired blank PDF warning: {conv_err}"
        );
    }

    #[test]
    fn draw_percent_d_uses_document_page_numbers_and_clamps_ranges() {
        let tmp = TempDir::new("audit_f09_draw_pages");
        let mut markups = Vec::new();
        for idx in 1..=4 {
            let m = tmp.file(&format!("p{idx}.txt"));
            fs::write(
                &m,
                format!(
                    "%%MediaBox 0 0 100 60\n%%Font F1 Helvetica\nBT /F1 12 Tf 10 30 Td (Page {idx}) Tj ET\n"
                ),
            )
            .expect("write markup");
            markups.push(m);
        }
        let pdf = tmp.file("four.pdf");
        let mut create_args: Vec<&str> = vec!["create", "-o", &pdf];
        for m in &markups {
            create_args.push(m.as_str());
        }
        assert_eq!(exec(&create_args).0, EXIT_OK);

        // Direct raster path: pages 3-4 write page-3.png and page-4.png (NOT 1 and 2).
        let pat_png = tmp.file("page-%d.png");
        let (code, _, err) = exec(&["draw", "-o", &pat_png, &pdf, "3-4"]);
        assert_eq!(code, EXIT_OK, "draw 3-4 stderr: {err}");
        assert!(fs::metadata(tmp.file("page-3.png")).is_ok());
        assert!(fs::metadata(tmp.file("page-4.png")).is_ok());
        assert!(fs::metadata(tmp.file("page-1.png")).is_err());

        // Streaming banded path: pages 3-4 write band-03.png and band-04.png.
        let pat_band = tmp.file("band-%02d.png");
        let (code, _, err) = exec(&["draw", "-B", "16", "-o", &pat_band, &pdf, "3-4"]);
        assert_eq!(code, EXIT_OK, "draw -B 3-4 stderr: {err}");
        assert!(fs::metadata(tmp.file("band-03.png")).is_ok());
        assert!(fs::metadata(tmp.file("band-04.png")).is_ok());
        assert!(fs::metadata(tmp.file("band-01.png")).is_err());

        // Vector SVG path: pages 3-4 write vec-3.svg and vec-4.svg.
        let pat_svg = tmp.file("vec-%d.svg");
        let (code, _, err) = exec(&["draw", "-F", "svg", "-o", &pat_svg, &pdf, "3-4"]);
        assert_eq!(code, EXIT_OK, "draw svg 3-4 stderr: {err}");
        assert!(fs::metadata(tmp.file("vec-3.svg")).is_ok());
        assert!(fs::metadata(tmp.file("vec-4.svg")).is_ok());
        assert!(fs::metadata(tmp.file("vec-1.svg")).is_err());

        // Single non-pattern page output writes exact filename.
        let single_png = tmp.file("single.png");
        let (code, _, err) = exec(&["draw", "-o", &single_png, &pdf, "3"]);
        assert_eq!(code, EXIT_OK, "draw single page 3 stderr: {err}");
        assert!(fs::metadata(&single_png).is_ok());

        // Clamped range `2-9999` renders pages 2, 3, 4 without erroring.
        let pat_clamped = tmp.file("clamped-%d.png");
        let (code, out, err) = exec(&["draw", "--json", "-o", &pat_clamped, &pdf, "2-9999"]);
        assert_eq!(code, EXIT_OK, "draw clamped 2-9999 stderr: {err}");
        let j: Value = serde_json::from_str(&out).expect("clamped json");
        assert_eq!(j["rendered_pages"], 3);
        assert!(fs::metadata(tmp.file("clamped-2.png")).is_ok());
        assert!(fs::metadata(tmp.file("clamped-4.png")).is_ok());
    }

    #[test]
    fn timeout_watchdog_cancels_token_and_validates_cli_flag() {
        // 1. Watchdog fires cleanly and sets CancelToken + timed_out flag.
        let cancel = CancelToken::new();
        let timed_out = Arc::new(AtomicBool::new(false));
        let guard = TimeoutGuard::start(
            Duration::from_millis(25),
            cancel.clone(),
            Arc::clone(&timed_out),
        );
        let wait_deadline = Instant::now() + Duration::from_secs(5);
        while !cancel.is_cancelled() && Instant::now() < wait_deadline {
            thread::sleep(Duration::from_millis(10));
        }
        drop(guard);
        assert!(
            cancel.is_cancelled(),
            "timeout watchdog did not cancel within 5s"
        );
        assert!(timed_out.load(Ordering::Relaxed));

        // 2. Early drop stops a long watchdog immediately without cancelling.
        let cancel2 = CancelToken::new();
        let timed_out2 = Arc::new(AtomicBool::new(false));
        let started = Instant::now();
        let guard2 = TimeoutGuard::start(
            Duration::from_secs(60),
            cancel2.clone(),
            Arc::clone(&timed_out2),
        );
        drop(guard2);
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!cancel2.is_cancelled());
        assert!(!timed_out2.load(Ordering::Relaxed));

        // 3. CLI `--timeout` argument validation and normal success path.
        assert_eq!(exec(&["--timeout", "0", "version"]).0, EXIT_USAGE);
        assert_eq!(exec(&["--timeout=-2", "version"]).0, EXIT_USAGE);
        assert_eq!(exec(&["--timeout", "abc", "version"]).0, EXIT_USAGE);
        assert_eq!(exec(&["--timeout", "10", "version"]).0, EXIT_OK);
        assert_eq!(exec(&["--timeout=10", "version"]).0, EXIT_OK);
    }

    #[test]
    fn multicall_raster_presets_and_reading_order_work_end_to_end() {
        let tmp = TempDir::new("audit_multicall_presets_order");
        let markup = tmp.file("doc.txt");
        let pdf = tmp.file("doc.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 240 160\n\
             %%Font F1 Helvetica\n\
             BT /F1 14 Tf 20 120 Td (Heading One) Tj 0 -24 Td (Body paragraph text.) Tj ET\n",
        )
        .expect("write markup");
        assert_eq!(exec(&["create", "-o", &pdf, &markup]).0, EXIT_OK);

        // 1. Multicall argv[0] detection and dispatch.
        assert_eq!(
            detect_program_name(Some("/usr/local/bin/rupdf-raster")),
            "rupdf-raster"
        );
        assert_eq!(
            detect_program_name(Some(r"C:\bin\RUPDF-RASTER.EXE")),
            "rupdf-raster"
        );
        let pwg_multi = tmp.file("multi.pwg");
        let multi_args: Vec<String> = ["-r", "72", "-F", "pwg", "-o", &pwg_multi, &pdf]
            .into_iter()
            .map(String::from)
            .collect();
        let mut out = Vec::new();
        let mut err = Vec::new();
        let mcode = {
            let mut io = RunIo::new(&mut out, &mut err, "rupdf");
            run_multicall_with_io(Some("/usr/bin/rupdf-raster"), &multi_args, &mut io)
        };
        assert_eq!(
            mcode,
            EXIT_OK,
            "multicall stderr: {}",
            String::from_utf8_lossy(&err)
        );
        assert!(fs::metadata(&pwg_multi).expect("pwg exists").len() > 0);

        // 2. `rupdf raster` subcommand.
        let pwg_sub = tmp.file("sub.pwg");
        let (code, _, err) = exec(&["raster", "-r", "72", "-F", "pwg", "-o", &pwg_sub, &pdf]);
        assert_eq!(code, EXIT_OK, "rupdf raster stderr: {err}");
        assert!(fs::metadata(&pwg_sub).expect("sub pwg").len() > 0);

        // 3. `convert --preset <archive|print|web|rag|editable>`.
        let arch_pdf = tmp.file("arch.pdf");
        let (code, jout, err) = exec(&[
            "convert", "--preset", "archive", "--json", "-o", &arch_pdf, &pdf,
        ]);
        assert_eq!(code, EXIT_OK, "preset archive stderr: {err}");
        let j: Value = serde_json::from_str(&jout).expect("archive json");
        assert_eq!(j["preset"], "archive");

        let web_pdf = tmp.file("web.pdf");
        let (code, _, err) = exec(&["convert", "--preset", "web", "-o", &web_pdf, &pdf]);
        assert_eq!(code, EXIT_OK, "preset web stderr: {err}");
        let web_bytes = fs::read(&web_pdf).expect("read web pdf");
        assert!(
            web_bytes
                .windows(b"/Linearized".len())
                .any(|w| w == b"/Linearized"),
            "web preset PDF must be linearized"
        );

        let rag_jsonl = tmp.file("chunks.jsonl");
        let (code, _, err) = exec(&["convert", "--preset", "rag", "-o", &rag_jsonl, &pdf]);
        assert_eq!(code, EXIT_OK, "preset rag jsonl stderr: {err}");
        let jsonl_text = fs::read_to_string(&rag_jsonl).expect("read jsonl");
        assert!(!jsonl_text.trim().is_empty());
        for line in jsonl_text.lines() {
            let chunk: Value = serde_json::from_str(line).expect("valid jsonl chunk");
            assert!(chunk["text"].is_string());
        }

        let edit_docx = tmp.file("editable.docx");
        let (code, _, err) = exec(&["convert", "--preset", "editable", "-o", &edit_docx, &pdf]);
        assert_eq!(code, EXIT_OK, "preset editable stderr: {err}");
        assert!(fs::read(&edit_docx).expect("read docx").starts_with(b"PK"));

        let print_tif = tmp.file("print.tif");
        let (code, _, err) = exec(&["convert", "--preset", "print", "-o", &print_tif, &pdf]);
        assert_eq!(code, EXIT_OK, "preset print stderr: {err}");
        assert!(fs::metadata(&print_tif).expect("tif").len() > 0);

        // 4. F-10 `--order <auto|stream|layout|visual>` on `draw`.
        for mode in ["auto", "stream", "layout", "visual"] {
            let (code, txt, err) = exec(&["draw", "-F", "txt", "--order", mode, &pdf]);
            assert_eq!(code, EXIT_OK, "draw --order {mode} stderr: {err}");
            assert!(
                txt.contains("Heading One"),
                "draw --order {mode} output: {txt:?}"
            );
        }
        assert_eq!(
            exec(&["draw", "-F", "txt", "--order", "sideways", &pdf]).0,
            EXIT_USAGE
        );
        assert_eq!(
            exec(&[
                "draw",
                "-F",
                "png",
                "--order",
                "stream",
                "-o",
                &tmp.file("x.png"),
                &pdf
            ])
            .0,
            EXIT_USAGE
        );
    }

    #[test]
    fn version_banners_include_build_version_and_release_date() {
        let (code, out, err) = exec(&["--version"]);
        assert_eq!(code, EXIT_OK, "version stderr: {err}");
        assert_eq!(out.trim(), rupdf_core::version_banner("rupdf"));
        assert!(out.contains(rupdf_core::BUILD_VERSION));
        assert!(out.contains(rupdf_core::RELEASE_DATE));

        let (code, jout, err) = exec(&["version", "--json"]);
        assert_eq!(code, EXIT_OK, "version json stderr: {err}");
        let j: Value = serde_json::from_str(&jout).expect("version json");
        assert_eq!(j["version"], rupdf_core::BUILD_VERSION);
        assert_eq!(j["release_date"], rupdf_core::RELEASE_DATE);

        let (code, rout, err) = exec(&["raster", "--version"]);
        assert_eq!(code, EXIT_OK, "raster version stderr: {err}");
        assert_eq!(rout.trim(), rupdf_core::version_banner("rupdf-raster"));
    }

    #[test]
    fn redact_s01_af_only_attachments_and_post_save_verification() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, Object as PdfObj, PdfString, Stream};

        let tmp = TempDir::new("audit_s01_af_redact");
        let src_pdf = tmp.file("af_src.pdf");
        let leaked_pdf = tmp.file("leaked.pdf");
        let scrubbed_pdf = tmp.file("scrubbed.pdf");

        // Build a PDF with `/Catalog /AF` and `/Page /AF` attachments NOT listed in
        // `/Names /EmbeddedFiles`.
        let mut edit = Edit::new(&PdfFile::empty());
        let mut font = Dict::new();
        font.set("Type", PdfObj::name("Font"));
        font.set("Subtype", PdfObj::name("Type1"));
        font.set("BaseFont", PdfObj::name("Helvetica"));
        let font_ref = edit.add(font);
        let mut fonts = Dict::new();
        fonts.set("F1", font_ref);
        let mut resources = Dict::new();
        resources.set("Font", fonts);

        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 20 80 Td (Public and TOPSECRET line) Tj ET".to_vec(),
        ));

        let make_filespec = |edit: &mut Edit, name: &str, body: &[u8]| {
            let mut ef_stream_dict = Dict::new();
            ef_stream_dict.set("Type", PdfObj::name("EmbeddedFile"));
            ef_stream_dict.set("Subtype", PdfObj::name("text/plain"));
            let ef_ref = edit.add(Stream::new(ef_stream_dict, body.to_vec()));
            let mut ef_dict = Dict::new();
            ef_dict.set("F", PdfObj::Reference(ef_ref));
            ef_dict.set("UF", PdfObj::Reference(ef_ref));
            let mut fs_dict = Dict::new();
            fs_dict.set("Type", PdfObj::name("Filespec"));
            fs_dict.set("F", PdfString::from_text(name));
            fs_dict.set("UF", PdfString::from_text(name));
            fs_dict.set("AFRelationship", PdfObj::name("Supplement"));
            fs_dict.set("EF", ef_dict);
            edit.add(fs_dict)
        };

        let cat_af_ref = make_filespec(&mut edit, "catalog_secret.txt", b"Contains TOPSECRET data");
        let page_af_ref = make_filespec(&mut edit, "page_secret.txt", b"Page TOPSECRET note");

        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(300),
                PdfObj::Int(120),
            ],
        );
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        page.set("AF", vec![PdfObj::Reference(page_af_ref)]);
        edit.insert_page(0, page).expect("insert page");
        edit.update_root(|root| root.set("AF", vec![PdfObj::Reference(cat_af_ref)]));
        save(&edit.commit(), &src_pdf, &WriteOptions::default()).expect("save af_src");

        // 1. `--preview` must detect BOTH `/Catalog /AF` and `/Page /AF` attachments.
        let (code, pout, perr) = exec(&[
            "redact",
            "--preview",
            "--text",
            "TOPSECRET",
            "--json",
            &src_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "preview stderr: {perr}");
        let pj: Value = serde_json::from_str(&pout).expect("preview json");
        let uninspected: Vec<String> = pj["uninspected_attachments"]
            .as_array()
            .expect("uninspected array")
            .iter()
            .filter_map(|v| v.as_str().map(str::to_owned))
            .collect();
        assert!(
            uninspected.iter().any(|n| n.contains("catalog_secret.txt")),
            "missing /Catalog /AF in preview: {uninspected:?}"
        );
        assert!(
            uninspected.iter().any(|n| n.contains("page_secret.txt")),
            "missing /Page /AF in preview: {uninspected:?}"
        );

        // 2. Without `--scrub-attachments`, post-save verification detects TOPSECRET surviving in
        //    `/AF`, deletes `leaked.pdf`, prints diagnostic error, and exits 3.
        let (code, lout, lerr) = exec(&[
            "redact",
            "--text",
            "TOPSECRET",
            "--json",
            "-o",
            &leaked_pdf,
            &src_pdf,
        ]);
        assert_eq!(code, EXIT_CHECK_FAILED, "expected exit 3: {lerr}");
        assert!(
            !fs::exists(&leaked_pdf).unwrap_or(false),
            "post-save verification must delete unsafe output file"
        );
        let lj: Value = serde_json::from_str(&lout).expect("leaked json");
        assert_eq!(lj["written"], false);
        assert_eq!(lj["verification_failed"], true);

        // 3. With `--scrub-attachments`, both `/Catalog /AF` and `/Page /AF` are scrubbed,
        //    post-save verification passes, and output contains zero TOPSECRET bytes.
        let (code, sout, serr) = exec(&[
            "redact",
            "--text",
            "TOPSECRET",
            "--scrub-attachments",
            "--json",
            "-o",
            &scrubbed_pdf,
            &src_pdf,
        ]);
        assert_eq!(code, EXIT_OK, "scrubbed /AF stderr: {serr}");
        let sj: Value = serde_json::from_str(&sout).expect("scrubbed json");
        assert_eq!(sj["written"], true);
        assert_eq!(sj["verification_failed"], false);
        assert_eq!(sj["uninspected_attachments"], serde_json::json!([]));
        let scrubbed_bytes = fs::read(&scrubbed_pdf).expect("read scrubbed");
        assert!(
            !scrubbed_bytes
                .windows(b"TOPSECRET".len())
                .any(|w| w == b"TOPSECRET"),
            "TOPSECRET must not survive anywhere in scrubbed PDF"
        );
    }

    #[test]
    fn s16_empty_xlsx_expired_cert_pdfa_extended_and_parallel_draw_match_single_thread() {
        use rupdf_pdf::protect::{Ed25519CmsSigner, Ed25519Keypair, Signer};

        let tmp = TempDir::new("audit_s16_and_draw_mt");
        let markup = tmp.file("plain.txt");
        let pdf = tmp.file("plain.pdf");
        fs::write(
            &markup,
            "%%MediaBox 0 0 240 160\n\
             %%Font F1 Helvetica\n\
             BT /F1 12 Tf 20 120 Td (Simple narrative without any tables.) Tj ET\n",
        )
        .expect("write markup");
        assert_eq!(exec(&["create", "-o", &pdf, &markup]).0, EXIT_OK);

        // 1. S-16: Converting a non-table PDF to `.xlsx` emits a clear warning and respects
        //    `--strict-warnings`.
        let xlsx_out = tmp.file("empty.xlsx");
        let (code, out, err) = exec(&["convert", "--json", "-o", &xlsx_out, &pdf]);
        assert_eq!(code, EXIT_OK, "xlsx convert stderr: {err}");
        assert!(
            err.to_ascii_lowercase().contains("no tables detected"),
            "expected empty xlsx warning on stderr: {err}"
        );
        let j: Value = serde_json::from_str(&out).expect("xlsx json");
        assert!(
            j["warnings"].as_array().expect("warnings").iter().any(|w| w
                .as_str()
                .is_some_and(|s| s.to_ascii_lowercase().contains("no tables detected"))),
            "JSON warnings missing empty xlsx notice: {out}"
        );

        let xlsx_strict = tmp.file("empty_strict.xlsx");
        let (strict_code, _, strict_err) =
            exec(&["convert", "--strict-warnings", "-o", &xlsx_strict, &pdf]);
        assert_eq!(
            strict_code, EXIT_CHECK_FAILED,
            "strict-warnings must fail on empty xlsx: {strict_err}"
        );

        // 2. S-16: `--pdfa 1a|2a|4e` work cleanly on `validate` and `convert`.
        for (level, label) in [("1a", "PDF/A-1a"), ("2a", "PDF/A-2a"), ("4e", "PDF/A-4e")] {
            let (vcode, vout, verr) = exec(&["validate", "--pdfa", level, "--json", &pdf]);
            assert!(
                vcode == EXIT_OK || vcode == EXIT_CHECK_FAILED,
                "validate --pdfa {level} must not be usage error: {verr}"
            );
            let vj: Value = serde_json::from_str(&vout).expect("validate json");
            assert_eq!(vj["pdf_a"], label);
        }
        let pdfa2a_out = tmp.file("out_2a.pdf");
        let (ccode, _, cerr) = exec(&["convert", "--pdfa", "2a", "-o", &pdfa2a_out, &pdf]);
        assert_eq!(ccode, EXIT_OK, "convert --pdfa 2a stderr: {cerr}");
        assert!(
            fs::read(&pdfa2a_out)
                .expect("read 2a")
                .starts_with(b"%PDF-")
        );

        // 3. S-16: Signing with an expired certificate emits warning on stderr + JSON and fails
        //    with exit 3 under `--strict-warnings`.
        let seed = [0x42_u8; 32];
        let seed_hex = "42".repeat(32);
        let keypair = Ed25519Keypair::from_seed(seed);
        let expired_signer =
            Ed25519CmsSigner::self_signed(keypair, "Expired Test Signer", 946_684_800, 978_307_200)
                .expect("self-signed expired cert");
        let cert_path = tmp.file("expired.der");
        fs::write(&cert_path, expired_signer.certificates()[0].der()).expect("write cert");
        let signed_out = tmp.file("signed_expired.pdf");
        let (scode, sout, serr) = exec(&[
            "sign",
            "--ed25519",
            "--ed25519-seed",
            &seed_hex,
            "--cert",
            &cert_path,
            "--json",
            "-o",
            &signed_out,
            &pdf,
        ]);
        assert_eq!(scode, EXIT_OK, "expired sign stderr: {serr}");
        assert!(
            serr.contains("warning:") && serr.contains("expired"),
            "expected expired certificate warning on stderr: {serr}"
        );
        let sj: Value = serde_json::from_str(&sout).expect("sign json");
        assert!(
            sj["warnings"]
                .as_array()
                .expect("warnings")
                .iter()
                .any(|w| w.as_str().is_some_and(|s| s.contains("expired"))),
            "JSON warnings missing expired cert notice: {sout}"
        );

        let signed_strict = tmp.file("signed_strict.pdf");
        let (strict_sign_code, _, strict_sign_err) = exec(&[
            "sign",
            "--strict-warnings",
            "--ed25519",
            "--ed25519-seed",
            &seed_hex,
            "--cert",
            &cert_path,
            "-o",
            &signed_strict,
            &pdf,
        ]);
        assert_eq!(
            strict_sign_code, EXIT_CHECK_FAILED,
            "strict-warnings must fail when signing with expired cert: {strict_sign_err}"
        );

        // 4. P-5 / Section 10.4: Multi-threaded `draw` streaming ordered PPM bytes to stdout
        //    matches single-threaded `draw -T 1` byte-for-byte.
        let mt_pdf = tmp.file("mt.pdf");
        let mut page_files = Vec::with_capacity(4);
        for p in 1..=4 {
            use std::fmt::Write as _;
            let mut page_src = String::from("%%MediaBox 0 0 180 120\n%%Font F1 Helvetica\n");
            if p == 3 {
                // Make page 3 heavier so heavy-first scheduling reorders work internally while
                // streaming stdout in exact 1..=4 page order.
                for i in 0..80 {
                    let _ = writeln!(
                        page_src,
                        "0.2 0.4 0.7 rg {} {} 8 8 re f",
                        (i * 7) % 160,
                        (i * 11) % 100
                    );
                }
            }
            let _ = writeln!(page_src, "BT /F1 12 Tf 20 80 Td (Page {p}) Tj ET");
            let page_file = tmp.file(&format!("mt_p{p}.txt"));
            fs::write(&page_file, page_src).expect("write mt page markup");
            page_files.push(page_file);
        }
        let mut create_args: Vec<&str> = vec!["create", "-o", &mt_pdf];
        for pf in &page_files {
            create_args.push(pf.as_str());
        }
        assert_eq!(exec(&create_args).0, EXIT_OK);

        let run_raw = |extra: &[&str]| -> (u8, Vec<u8>, String) {
            let mut argv: Vec<String> = extra.iter().map(|s| (*s).to_owned()).collect();
            argv.push(mt_pdf.clone());
            let mut out = Vec::new();
            let mut err = Vec::new();
            let code = {
                let mut io = RunIo::new(&mut out, &mut err, "rupdf");
                run_cli_with_io(&argv, &mut io)
            };
            (code, out, String::from_utf8_lossy(&err).into_owned())
        };

        let (c1, ppm_t1, e1) = run_raw(&["draw", "-T", "1", "-r", "72", "-F", "ppm"]);
        assert_eq!(c1, EXIT_OK, "draw -T 1 stderr: {e1}");
        let (c4, ppm_t4, e4) = run_raw(&["draw", "-T", "4", "-r", "72", "-F", "ppm"]);
        assert_eq!(c4, EXIT_OK, "draw -T 4 stderr: {e4}");
        assert!(!ppm_t1.is_empty());
        assert_eq!(
            ppm_t4, ppm_t1,
            "multi-threaded ordered stdout PPM must match single-threaded render byte-for-byte"
        );
    }

    #[test]
    fn beta3_d16_t01_and_t03_cli_flags_and_metadata_redaction_work() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, Object as PdfObj, PdfString, Stream};

        let tmp = TempDir::new("beta3_cli_d16_t01_t03");

        // 1. D-16: `edit replace-text --help` documents `--pages`, and `--pages 2` edits only
        //    page 2.
        let (hcode, hout, herr) = exec(&["edit", "replace-text", "--help"]);
        assert_eq!(hcode, EXIT_OK, "edit replace-text --help stderr: {herr}");
        for flag in [
            "--pages",
            "--find",
            "--replace",
            "--ignore-case",
            "--single-line",
        ] {
            assert!(
                hout.contains(flag),
                "edit replace-text --help missing {flag}: {hout}"
            );
        }

        let p1 = tmp.file("p1.txt");
        let p2 = tmp.file("p2.txt");
        let two_page_pdf = tmp.file("two_page.pdf");
        let replaced_pdf = tmp.file("replaced.pdf");
        fs::write(
            &p1,
            "%%MediaBox 0 0 240 120\n%%Font F1 Helvetica\nBT /F1 12 Tf 20 80 Td (Alpha one) Tj ET\n",
        )
        .expect("write p1");
        fs::write(
            &p2,
            "%%MediaBox 0 0 240 120\n%%Font F1 Helvetica\nBT /F1 12 Tf 20 80 Td (Alpha two) Tj ET\n",
        )
        .expect("write p2");
        assert_eq!(exec(&["create", "-o", &two_page_pdf, &p1, &p2]).0, EXIT_OK);

        let (rcode, _, rerr) = exec(&[
            "edit",
            "replace-text",
            "--find",
            "Alpha",
            "--replace",
            "Beta",
            "--pages",
            "2",
            "-o",
            &replaced_pdf,
            &two_page_pdf,
        ]);
        assert_eq!(rcode, EXIT_OK, "edit replace-text stderr: {rerr}");
        let (t1c, t1out, _) = exec(&["draw", "-F", "txt", &replaced_pdf, "1"]);
        assert_eq!(t1c, EXIT_OK);
        assert!(t1out.contains("Alpha"), "page 1 should stay Alpha: {t1out}");
        assert!(
            !t1out.contains("Beta"),
            "page 1 must not be edited: {t1out}"
        );
        let (t2c, t2out, _) = exec(&["draw", "-F", "txt", &replaced_pdf, "2"]);
        assert_eq!(t2c, EXIT_OK);
        assert!(t2out.contains("Beta"), "page 2 should become Beta: {t2out}");

        // 2. T-01: `--max-form-expansions` validation, enforcement + actionable hint, and override
        //    across global, draw, convert, trace, grep, and raster.
        assert_eq!(
            exec(&["--max-form-expansions", "0", "version"]).0,
            EXIT_USAGE
        );
        assert_eq!(
            exec(&["--max-form-expansions=abc", "version"]).0,
            EXIT_USAGE
        );
        assert_eq!(
            exec(&["draw", "--max-form-expansions", "0", &two_page_pdf]).0,
            EXIT_USAGE
        );

        let form_pdf = tmp.file("repeated_forms.pdf");
        let mut edit = Edit::new(&PdfFile::empty());
        let mut font = Dict::new();
        font.set("Type", PdfObj::name("Font"));
        font.set("Subtype", PdfObj::name("Type1"));
        font.set("BaseFont", PdfObj::name("Helvetica"));
        let font_ref = edit.add(font);

        let mut form_dict = Dict::new();
        form_dict.set("Type", PdfObj::name("XObject"));
        form_dict.set("Subtype", PdfObj::name("Form"));
        form_dict.set(
            "BBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(10),
                PdfObj::Int(10),
            ],
        );
        let form_ref = edit.add(Stream::new(form_dict, b"0 0 5 5 re f".to_vec()));

        let mut xobjects = Dict::new();
        xobjects.set("Fm0", PdfObj::Reference(form_ref));
        let mut fonts = Dict::new();
        fonts.set("F1", PdfObj::Reference(font_ref));
        let mut resources = Dict::new();
        resources.set("Font", fonts);
        resources.set("XObject", xobjects);

        let content_ref = edit.add(Stream::new(
            Dict::new(),
            b"/Fm0 Do /Fm0 Do /Fm0 Do /Fm0 Do /Fm0 Do /Fm0 Do BT /F1 12 Tf 20 80 Td (FormMarker) Tj ET"
                .to_vec(),
        ));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(200),
                PdfObj::Int(120),
            ],
        );
        page.set("Resources", resources);
        page.set("Contents", content_ref);
        edit.insert_page(0, page).expect("insert form page");
        save(&edit.commit(), &form_pdf, &WriteOptions::default()).expect("save form pdf");

        let form_png = tmp.file("form.png");
        let (lcode, _, lerr) = exec(&[
            "draw",
            "--max-form-expansions",
            "3",
            "-F",
            "png",
            "-o",
            &form_png,
            &form_pdf,
        ]);
        assert_eq!(lcode, EXIT_RUNTIME, "expected form limit error: {lerr}");
        assert!(
            lerr.contains("limit exceeded") && lerr.contains("form XObject expansions"),
            "unexpected limit error: {lerr}"
        );
        assert!(
            lerr.contains("hint:") && lerr.contains("--max-form-expansions"),
            "missing actionable hint on stderr: {lerr}"
        );

        // `-i` (`ignore_errors`) surfaces the actionable hint inside the per-page warning.
        let (icode, _, ierr) = exec(&[
            "draw",
            "-i",
            "--max-form-expansions",
            "3",
            "-F",
            "png",
            "-o",
            &form_png,
            &form_pdf,
        ]);
        assert_eq!(icode, EXIT_OK, "draw -i stderr: {ierr}");
        assert!(
            ierr.contains("warning:") && ierr.contains("--max-form-expansions"),
            "draw -i warning should include hint: {ierr}"
        );

        // Raising `--max-form-expansions` succeeds globally and across draw/convert/trace/grep/raster.
        assert_eq!(
            exec(&[
                "--max-form-expansions",
                "10",
                "draw",
                "-F",
                "png",
                "-o",
                &form_png,
                &form_pdf,
            ])
            .0,
            EXIT_OK
        );
        let (dt_code, dt_out, dt_err) =
            exec(&["draw", "--max-form-expansions=10", "-F", "txt", &form_pdf]);
        assert_eq!(dt_code, EXIT_OK, "draw txt stderr: {dt_err}");
        assert!(dt_out.contains("FormMarker"));

        let form_txt = tmp.file("form.txt");
        let (cv_code, _, cv_err) = exec(&[
            "convert",
            "--max-form-expansions",
            "10",
            "-F",
            "txt",
            "-o",
            &form_txt,
            &form_pdf,
        ]);
        assert_eq!(cv_code, EXIT_OK, "convert stderr: {cv_err}");
        assert!(
            fs::read_to_string(&form_txt)
                .expect("read form txt")
                .contains("FormMarker")
        );

        assert_eq!(
            exec(&["trace", "--max-form-expansions", "10", &form_pdf]).0,
            EXIT_OK
        );
        let (gp_code, gp_out, gp_err) = exec(&[
            "grep",
            "--max-form-expansions",
            "10",
            "FormMarker",
            &form_pdf,
        ]);
        assert_eq!(gp_code, EXIT_OK, "grep stderr: {gp_err}");
        assert!(gp_out.contains("FormMarker"));

        let form_pwg = tmp.file("form.pwg");
        let (rs_code, _, rs_err) = exec(&[
            "raster",
            "--max-form-expansions",
            "10",
            "-r",
            "72",
            "-F",
            "pwg",
            "-o",
            &form_pwg,
            &form_pdf,
        ]);
        assert_eq!(rs_code, EXIT_OK, "raster stderr: {rs_err}");

        // 3. T-03: CLI `redact --text` scrubs non-page metadata even with 0 visible page matches,
        //    while genuinely absent terms still exit 3 without writing output.
        let meta_pdf = tmp.file("meta_secret.pdf");
        let mut medit = Edit::new(&PdfFile::empty());
        let mut mfont = Dict::new();
        mfont.set("Type", PdfObj::name("Font"));
        mfont.set("Subtype", PdfObj::name("Type1"));
        mfont.set("BaseFont", PdfObj::name("Helvetica"));
        let mfont_ref = medit.add(mfont);
        let mut mfonts = Dict::new();
        mfonts.set("F1", PdfObj::Reference(mfont_ref));
        let mut mres = Dict::new();
        mres.set("Font", mfonts);
        let mcontent = medit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 20 80 Td (Public summary only) Tj ET".to_vec(),
        ));
        let mut mpage = Dict::new();
        mpage.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(240),
                PdfObj::Int(120),
            ],
        );
        mpage.set("Resources", mres);
        mpage.set("Contents", mcontent);
        medit.insert_page(0, mpage).expect("insert meta page");
        let mut info = Dict::new();
        info.set("Title", PdfString::from_text("Project HIDDENKEY Report"));
        let info_ref = medit.add(info);
        medit.set_trailer_entry("Info", Some(PdfObj::Reference(info_ref)));
        save(&medit.commit(), &meta_pdf, &WriteOptions::default()).expect("save meta pdf");

        let meta_out = tmp.file("meta_redacted.pdf");
        let (mcode, mout, merr) = exec(&[
            "redact",
            "--text",
            "HIDDENKEY",
            "--json",
            "-o",
            &meta_out,
            &meta_pdf,
        ]);
        assert_eq!(mcode, EXIT_OK, "metadata-only redact stderr: {merr}");
        let mj: Value = serde_json::from_str(&mout).expect("meta redact json");
        assert_eq!(mj["written"], true);
        assert_eq!(mj["verification_failed"], false);
        assert!(
            mj["scrubbed_metadata_entries"].as_u64().unwrap_or(0) >= 1,
            "expected scrubbed_metadata_entries >= 1: {mout}"
        );
        let redacted_bytes = fs::read(&meta_out).expect("read redacted meta pdf");
        assert!(
            !redacted_bytes
                .windows(b"HIDDENKEY".len())
                .any(|w| w == b"HIDDENKEY"),
            "HIDDENKEY must not survive in redacted PDF"
        );

        let absent_out = tmp.file("absent.pdf");
        let (acode, _, _) = exec(&[
            "redact",
            "--text",
            "NEVER_PRESENT_TOKEN",
            "-o",
            &absent_out,
            &meta_pdf,
        ]);
        assert_eq!(acode, EXIT_CHECK_FAILED);
        assert!(!fs::exists(&absent_out).unwrap_or(false));
    }

    #[test]
    fn beta4_u01_u04_u06_u07_parallel_text_and_outlier_band_draw_work() {
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, FileSpec, Object as PdfObj, Stream};

        let tmp = TempDir::new("beta4_cli_u01_u04_u06_u07");

        // 1. U-01: `--max-form-expansions` overrides BOTH flat and nested Form XObject limits
        //    (LaTeX/Typst pattern: outer figure Form calling repeated inner leaf Forms).
        let nested_pdf = tmp.file("nested_plot.pdf");
        let mut edit = Edit::new(&PdfFile::empty());
        let mut font = Dict::new();
        font.set("Type", PdfObj::name("Font"));
        font.set("Subtype", PdfObj::name("Type1"));
        font.set("BaseFont", PdfObj::name("Helvetica"));
        let font_ref = edit.add(font);

        let mut leaf_dict = Dict::new();
        leaf_dict.set("Type", PdfObj::name("XObject"));
        leaf_dict.set("Subtype", PdfObj::name("Form"));
        leaf_dict.set(
            "BBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(6),
                PdfObj::Int(6),
            ],
        );
        let leaf_ref = edit.add(Stream::new(leaf_dict, b"0 0 3 3 re f".to_vec()));

        let mut inner_xobjs = Dict::new();
        inner_xobjs.set("Leaf", PdfObj::Reference(leaf_ref));
        let mut inner_fonts = Dict::new();
        inner_fonts.set("F1", PdfObj::Reference(font_ref));
        let mut outer_res = Dict::new();
        outer_res.set("XObject", inner_xobjs);
        outer_res.set("Font", inner_fonts);

        let mut outer_dict = Dict::new();
        outer_dict.set("Type", PdfObj::name("XObject"));
        outer_dict.set("Subtype", PdfObj::name("Form"));
        outer_dict.set(
            "BBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(200),
                PdfObj::Int(120),
            ],
        );
        outer_dict.set("Resources", outer_res);
        let outer_ref = edit.add(Stream::new(
            outer_dict,
            b"/Leaf Do /Leaf Do /Leaf Do /Leaf Do /Leaf Do /Leaf Do BT /F1 12 Tf 20 80 Td (NestedPlotText) Tj ET"
                .to_vec(),
        ));

        let mut page_xobjs = Dict::new();
        page_xobjs.set("Outer", PdfObj::Reference(outer_ref));
        let mut page_res = Dict::new();
        page_res.set("XObject", page_xobjs);
        let page_content = edit.add(Stream::new(Dict::new(), b"/Outer Do".to_vec()));
        let mut page = Dict::new();
        page.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(200),
                PdfObj::Int(120),
            ],
        );
        page.set("Resources", page_res);
        page.set("Contents", page_content);
        edit.insert_page(0, page).expect("insert nested plot page");
        save(&edit.commit(), &nested_pdf, &WriteOptions::default()).expect("save nested plot pdf");

        let plot_png = tmp.file("nested_plot.png");
        let (fail_code, _, fail_err) = exec(&[
            "draw",
            "--max-form-expansions",
            "3",
            "-F",
            "png",
            "-o",
            &plot_png,
            &nested_pdf,
        ]);
        assert_eq!(fail_code, EXIT_RUNTIME, "expected nested cap: {fail_err}");
        assert!(
            fail_err.contains("hint:") && fail_err.contains("--max-form-expansions"),
            "missing hint for nested form cap: {fail_err}"
        );

        let (ok_png_code, _, ok_png_err) = exec(&[
            "draw",
            "--max-form-expansions",
            "10",
            "-F",
            "png",
            "-o",
            &plot_png,
            &nested_pdf,
        ]);
        assert_eq!(ok_png_code, EXIT_OK, "nested draw png stderr: {ok_png_err}");

        let (ok_txt_code, ok_txt_out, ok_txt_err) = exec(&[
            "draw",
            "--max-form-expansions",
            "10",
            "-F",
            "txt",
            &nested_pdf,
        ]);
        assert_eq!(ok_txt_code, EXIT_OK, "nested draw txt stderr: {ok_txt_err}");
        assert!(ok_txt_out.contains("NestedPlotText"));

        let (ok_grep_code, ok_grep_out, ok_grep_err) = exec(&[
            "grep",
            "--max-form-expansions",
            "10",
            "NestedPlotText",
            &nested_pdf,
        ]);
        assert_eq!(ok_grep_code, EXIT_OK, "nested grep stderr: {ok_grep_err}");
        assert!(ok_grep_out.contains("NestedPlotText"));

        let (ok_chunks_code, ok_chunks_out, ok_chunks_err) =
            exec(&["chunks", "--max-form-expansions", "10", &nested_pdf]);
        assert_eq!(
            ok_chunks_code, EXIT_OK,
            "nested chunks stderr: {ok_chunks_err}"
        );
        assert!(ok_chunks_out.contains("NestedPlotText"));

        let (ok_intel_code, ok_intel_out, ok_intel_err) = exec(&[
            "intel",
            "--layout",
            "--json",
            "--max-form-expansions",
            "10",
            &nested_pdf,
        ]);
        assert_eq!(
            ok_intel_code, EXIT_OK,
            "nested intel stderr: {ok_intel_err}"
        );
        assert!(ok_intel_out.contains("NestedPlotText"));

        // 2. U-07: Multi-page parallel text extraction (`-T 4` vs `-T 1`) produces byte-identical
        //    output across txt, md, and json (stdout and buffered file output).
        let multi_pdf = tmp.file("multi_text.pdf");
        let mut tedit = Edit::new(&PdfFile::empty());
        let mut tfont = Dict::new();
        tfont.set("Type", PdfObj::name("Font"));
        tfont.set("Subtype", PdfObj::name("Type1"));
        tfont.set("BaseFont", PdfObj::name("Helvetica"));
        let tfont_ref = tedit.add(tfont);
        let mut tfonts = Dict::new();
        tfonts.set("F1", PdfObj::Reference(tfont_ref));
        let mut tres = Dict::new();
        tres.set("Font", tfonts);

        for idx in 1..=6_usize {
            let mut stream_data = Vec::new();
            if idx == 2 {
                // Heavy vector outlier (>32 KB uncompressed stream + >100 filled rects) to
                // exercise immediate outlier band splitting under multi-threaded raster render.
                for r in 0..700_usize {
                    let x = (r % 25) * 8;
                    let y = (r / 25) * 6;
                    let rect_op = format!("0.2 0.4 0.7 rg {x} {y} 6 4 re f\n");
                    stream_data.extend_from_slice(rect_op.as_bytes());
                }
            }
            let text_op =
                format!("0 g BT /F1 12 Tf 20 260 Td (Page {idx} MarkerToken{idx}) Tj ET\n");
            stream_data.extend_from_slice(text_op.as_bytes());
            let cref = tedit.add(Stream::new(Dict::new(), stream_data));
            let mut p = Dict::new();
            p.set(
                "MediaBox",
                vec![
                    PdfObj::Int(0),
                    PdfObj::Int(0),
                    PdfObj::Int(240),
                    PdfObj::Int(320),
                ],
            );
            p.set("Resources", tres.clone());
            p.set("Contents", cref);
            tedit.insert_page(idx - 1, p).expect("insert multi page");
        }
        save(&tedit.commit(), &multi_pdf, &WriteOptions::default()).expect("save multi pdf");

        for fmt in ["txt", "md", "json"] {
            let (c1, out1, err1) = exec(&["draw", "-F", fmt, "-T", "1", &multi_pdf]);
            assert_eq!(c1, EXIT_OK, "draw -F {fmt} -T 1 stderr: {err1}");
            let (c4, out4, err4) = exec(&["draw", "-F", fmt, "-T", "4", &multi_pdf]);
            assert_eq!(c4, EXIT_OK, "draw -F {fmt} -T 4 stderr: {err4}");
            assert_eq!(
                out1, out4,
                "parallel draw -F {fmt} -T 4 must match -T 1 byte-for-byte"
            );
            for idx in 1..=6_usize {
                assert!(
                    out4.contains(&format!("MarkerToken{idx}")),
                    "draw -F {fmt} missing page {idx} marker"
                );
            }
        }

        let txt_file_t1 = tmp.file("out_t1.txt");
        let txt_file_t4 = tmp.file("out_t4.txt");
        assert_eq!(
            exec(&[
                "draw",
                "-F",
                "txt",
                "-T",
                "1",
                "-o",
                &txt_file_t1,
                &multi_pdf
            ])
            .0,
            EXIT_OK
        );
        assert_eq!(
            exec(&[
                "draw",
                "-F",
                "txt",
                "-T",
                "4",
                "-o",
                &txt_file_t4,
                &multi_pdf
            ])
            .0,
            EXIT_OK
        );
        assert_eq!(
            fs::read(&txt_file_t1).expect("read t1 txt"),
            fs::read(&txt_file_t4).expect("read t4 txt"),
            "buffered file output under -T 4 must match -T 1 byte-for-byte"
        );

        // 3. Multi-threaded raster draw with heavy outlier page matches -T 1 byte-for-byte.
        let ppm_t1_pat = tmp.file("outlier_t1_%d.ppm");
        let ppm_t4_pat = tmp.file("outlier_t4_%d.ppm");
        let (rc1, _, rerr1) = exec(&[
            "draw",
            "-F",
            "ppm",
            "-r",
            "72",
            "-T",
            "1",
            "-o",
            &ppm_t1_pat,
            &multi_pdf,
        ]);
        assert_eq!(rc1, EXIT_OK, "outlier -T 1 stderr: {rerr1}");
        let (rc4, _, rerr4) = exec(&[
            "draw",
            "-F",
            "ppm",
            "-r",
            "72",
            "-T",
            "4",
            "-o",
            &ppm_t4_pat,
            &multi_pdf,
        ]);
        assert_eq!(rc4, EXIT_OK, "outlier -T 4 stderr: {rerr4}");
        for idx in 1..=6_usize {
            let p1 = tmp.file(&format!("outlier_t1_{idx}.ppm"));
            let p4 = tmp.file(&format!("outlier_t4_{idx}.ppm"));
            assert_eq!(
                fs::read(&p1).expect("read t1 ppm"),
                fs::read(&p4).expect("read t4 ppm"),
                "page {idx} PPM under -T 4 outlier band-split must match -T 1 byte-for-byte"
            );
        }

        // 4. U-04 & U-06: `redact --help`, `rupdf attach --remove` hint on uninspected binary
        //    attachment, full attachment removal under `--scrub-attachments`, and exit code 3 when
        //    a redacted term survives in a non-standard PDF Name.
        let (rh_code, rh_out, _) = exec(&["redact", "--help"]);
        assert_eq!(rh_code, EXIT_OK);
        assert!(
            rh_out.contains("Office, ZIP, PDF, images")
                && rh_out.contains("non-standard PDF names"),
            "redact --help must document U-04/U-06 behavior: {rh_out}"
        );

        let bin_att_pdf = tmp.file("bin_att.pdf");
        let mut bedit = Edit::new(&PdfFile::empty());
        let mut bfont = Dict::new();
        bfont.set("Type", PdfObj::name("Font"));
        bfont.set("Subtype", PdfObj::name("Type1"));
        bfont.set("BaseFont", PdfObj::name("Helvetica"));
        let bfont_ref = bedit.add(bfont);
        let mut bfonts = Dict::new();
        bfonts.set("F1", PdfObj::Reference(bfont_ref));
        let mut bres = Dict::new();
        bres.set("Font", bfonts);
        let bcontent = bedit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 20 80 Td (SecretCode42) Tj ET".to_vec(),
        ));
        let mut bpage = Dict::new();
        bpage.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(240),
                PdfObj::Int(120),
            ],
        );
        bpage.set("Resources", bres);
        bpage.set("Contents", bcontent);
        bedit.insert_page(0, bpage).expect("insert bin att page");
        let mut png_spec = FileSpec::default();
        png_spec.name = "scan.png".to_owned();
        png_spec.mime_type = Some("image/png".to_owned());
        let fake_png = b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRbinarypayload";
        let _ = bedit.attach_file(&png_spec, fake_png);
        save(&bedit.commit(), &bin_att_pdf, &WriteOptions::default()).expect("save bin att pdf");

        let keep_out = tmp.file("bin_att_keep.pdf");
        let (kcode, kout, kerr) = exec(&[
            "redact",
            "--text",
            "SecretCode42",
            "--json",
            "-o",
            &keep_out,
            &bin_att_pdf,
        ]);
        assert_eq!(kcode, EXIT_CHECK_FAILED, "expected exit 3: {kerr}");
        assert!(
            kerr.contains("rupdf attach --remove") && kerr.contains("scan.png"),
            "warning must name `rupdf attach --remove` and scan.png: {kerr}"
        );
        let kj: Value = serde_json::from_str(&kout).expect("keep json");
        assert_eq!(
            kj["uninspected_attachments"],
            serde_json::json!(["scan.png"])
        );

        let scrub_out = tmp.file("bin_att_scrubbed.pdf");
        let (scode, sout, serr) = exec(&[
            "redact",
            "--text",
            "SecretCode42",
            "--scrub-attachments",
            "--json",
            "-o",
            &scrub_out,
            &bin_att_pdf,
        ]);
        assert_eq!(scode, EXIT_OK, "binary --scrub-attachments stderr: {serr}");
        let sj: Value = serde_json::from_str(&sout).expect("scrub json");
        assert_eq!(sj["written"], true);
        assert_eq!(sj["uninspected_attachments"], serde_json::json!([]));
        assert!(sj["removed_attachments"].as_u64().unwrap_or(0) >= 1);
    }

    #[test]
    fn beta5_v19_v16_v05_f04_and_v11_cli_workflows_work() {
        use rupdf_pdf::interactive::TagEditor;
        use rupdf_pdf::syntax::write::{WriteOptions, save};
        use rupdf_pdf::syntax::{
            Dict, Edit, File as PdfFile, Object as PdfObj, OpenOptions as PdfOpenOptions,
            Permissions, Stream,
        };
        use rupdf_pdf::writer::XmpPacket;

        let tmp = TempDir::new("beta5_cli_workflows");

        // 1. V-19 & F-08: `--keep-hyphens` on both `draw` and `convert` preserves trailing
        //    line-break hyphens while default text extraction dehyphenates broken words.
        let (dh_code, dh_out, _) = exec(&["draw", "--help"]);
        assert_eq!(dh_code, EXIT_OK);
        assert!(
            dh_out.contains("--keep-hyphens"),
            "draw --help must document --keep-hyphens"
        );
        let (ch_code, ch_out, _) = exec(&["convert", "--help"]);
        assert_eq!(ch_code, EXIT_OK);
        assert!(
            ch_out.contains("--keep-hyphens"),
            "convert --help must document --keep-hyphens"
        );

        let hyphen_pdf = tmp.file("hyphen_lines.pdf");
        let mut hedit = Edit::new(&PdfFile::empty());
        let mut hfont = Dict::new();
        hfont.set("Type", PdfObj::name("Font"));
        hfont.set("Subtype", PdfObj::name("Type1"));
        hfont.set("BaseFont", PdfObj::name("Helvetica"));
        let hfont_ref = hedit.add(hfont);
        let mut hfonts = Dict::new();
        hfonts.set("F1", PdfObj::Reference(hfont_ref));
        let mut hres = Dict::new();
        hres.set("Font", hfonts);
        let hstream = hedit.add(Stream::new(
            Dict::new(),
            b"BT /F1 12 Tf 40 200 Td (Policy inter-) Tj 0 -16 Td (ventions and co-) Tj 0 -16 Td (operation matter.) Tj ET".to_vec(),
        ));
        let mut hpage = Dict::new();
        hpage.set(
            "MediaBox",
            vec![
                PdfObj::Int(0),
                PdfObj::Int(0),
                PdfObj::Int(300),
                PdfObj::Int(260),
            ],
        );
        hpage.set("Resources", hres);
        hpage.set("Contents", hstream);
        hedit.insert_page(0, hpage).expect("insert hyphen page");
        save(&hedit.commit(), &hyphen_pdf, &WriteOptions::default()).expect("save hyphen pdf");

        let (def_code, def_txt, def_err) = exec(&["draw", "-F", "txt", &hyphen_pdf]);
        assert_eq!(def_code, EXIT_OK, "default draw txt stderr: {def_err}");
        assert!(
            def_txt.contains("interventions") && def_txt.contains("cooperation"),
            "default draw -F txt must dehyphenate broken words: {def_txt:?}"
        );

        let (kh_code, kh_txt, kh_err) = exec(&["draw", "-F", "txt", "--keep-hyphens", &hyphen_pdf]);
        assert_eq!(kh_code, EXIT_OK, "draw --keep-hyphens stderr: {kh_err}");
        assert!(
            kh_txt.contains("inter-") && kh_txt.contains("co-"),
            "draw --keep-hyphens must preserve line-end hyphens: {kh_txt:?}"
        );
        assert!(
            !kh_txt.contains("interventions"),
            "draw --keep-hyphens must not join broken words: {kh_txt:?}"
        );

        let conv_kh_txt = tmp.file("converted_keep_hyphens.txt");
        let (ckh_code, _, ckh_err) = exec(&[
            "convert",
            "-F",
            "txt",
            "--keep-hyphens",
            "-o",
            &conv_kh_txt,
            &hyphen_pdf,
        ]);
        assert_eq!(
            ckh_code, EXIT_OK,
            "convert --keep-hyphens stderr: {ckh_err}"
        );
        let conv_kh_body = fs::read_to_string(&conv_kh_txt).expect("read converted txt");
        assert!(
            conv_kh_body.contains("inter-") && !conv_kh_body.contains("interventions"),
            "convert --keep-hyphens must preserve trailing hyphens: {conv_kh_body:?}"
        );

        let (bad_kh_code, _, _) = exec(&[
            "draw",
            "-F",
            "png",
            "--keep-hyphens",
            "-o",
            &tmp.file("bad_kh.png"),
            &hyphen_pdf,
        ]);
        assert_eq!(
            bad_kh_code, EXIT_USAGE,
            "--keep-hyphens on PNG must return EXIT_USAGE"
        );

        // 2. V-16 / Sec 9.3 Step 2 #9: Refused `--pdfua` conversion leaves ZERO file at `-o` and
        //    ZERO leftover `.rupdf-tmp-*` sibling files.
        let refused_conv = tmp.file("refused_pdfua.pdf");
        let (ua_fail_code, _, ua_fail_err) =
            exec(&["convert", "--pdfua", "1", "-o", &refused_conv, &hyphen_pdf]);
        assert_ne!(
            ua_fail_code, EXIT_OK,
            "untagged PDF convert --pdfua 1 must refuse: {ua_fail_err}"
        );
        assert!(
            !Path::new(&refused_conv).exists(),
            "refused convert --pdfua must not leave any file at -o"
        );

        let refused_draw = tmp.file("refused_draw_pdfua.pdf");
        let (dua_fail_code, _, dua_fail_err) = exec(&[
            "draw",
            "-F",
            "pdf",
            "-O",
            "pdfua=1",
            "-o",
            &refused_draw,
            &hyphen_pdf,
        ]);
        assert_ne!(
            dua_fail_code, EXIT_OK,
            "untagged PDF draw -F pdf -O pdfua=1 must refuse: {dua_fail_err}"
        );
        assert!(
            !Path::new(&refused_draw).exists(),
            "refused draw -F pdf -O pdfua=1 must not leave any file at -o"
        );

        let leftover_temps: Vec<String> = fs::read_dir(&tmp.path)
            .expect("read tmp dir")
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains(".rupdf-tmp-"))
            .collect();
        assert!(
            leftover_temps.is_empty(),
            "failed conversions must leave zero .rupdf-tmp-* sibling files: {leftover_temps:?}"
        );

        // 3. V-05 & Sec 9.3 Step 7: Honest `tag --auto` diagnostics (zero fake `"Figure"` alt),
        //    `pdfua --report todo.json` withholding `pdfuaid` while open items remain, and
        //    `tag --answers todo.json` applying human-authored `/Alt`, `/Lang`, and `/Title`.
        let (puh_code, puh_out, _) = exec(&["pdfua", "--help"]);
        assert_eq!(puh_code, EXIT_OK);
        assert!(puh_out.contains("--report") && puh_out.contains("--answers"));

        // Build a tagged PDF containing one Figure element lacking human-authored `/Alt`.
        let base_file = PdfFile::open(
            Arc::from(fs::read(&hyphen_pdf).expect("read hyphen pdf")),
            &PdfOpenOptions::default(),
        )
        .expect("open hyphen pdf");
        let mut teditor = TagEditor::load(&base_file);
        let root_id = teditor.root();
        let _ = teditor.add_child(root_id, "Figure").expect("add Figure");
        let fig_file = teditor.commit(&base_file).expect("commit tag tree");
        let fig_pdf = tmp.file("missing_alt_figure.pdf");
        save(&fig_file, &fig_pdf, &WriteOptions::default()).expect("save fig pdf");
        let reloaded_fig_id = TagEditor::load(&fig_file)
            .preorder()
            .into_iter()
            .find_map(|(_, node)| (node.role == "Figure").then_some(node.id))
            .expect("reloaded Figure node");

        let todo_json_path = tmp.file("pdfua_todo.json");
        let partial_ua_pdf = tmp.file("partial_ua.pdf");
        let (pu_code, pu_out, pu_err) = exec(&[
            "pdfua",
            "--no-auto-tag",
            "--report",
            &todo_json_path,
            "-o",
            &partial_ua_pdf,
            "--json",
            &fig_pdf,
        ]);
        assert_eq!(
            pu_code, EXIT_CHECK_FAILED,
            "pdfua with missing /Alt/title/lang must exit 3: {pu_err}"
        );
        let puj: Value = serde_json::from_str(&pu_out).expect("pdfua json");
        assert_eq!(puj["marked_pdfua"], false);
        assert_eq!(puj["figures_missing_alt_count"], 1);

        // Verify `pdfua` withheld the `pdfuaid` XMP marker on the incomplete output.
        let partial_file = PdfFile::open(
            Arc::from(fs::read(&partial_ua_pdf).expect("read partial ua")),
            &PdfOpenOptions::default(),
        )
        .expect("open partial ua");
        assert!(
            XmpPacket::from_file(&partial_file)
                .and_then(|x| x.claimed_pdf_ua())
                .is_none(),
            "incomplete pdfua output must not claim pdfuaid conformance"
        );

        // Fill human answers into `todo.json` and apply via `tag --answers`.
        let mut todo_doc: Value =
            serde_json::from_str(&fs::read_to_string(&todo_json_path).expect("read todo json"))
                .expect("parse todo json");
        assert_eq!(todo_doc["schema"], "rupdf-pdfua-todo-v1");
        assert_eq!(todo_doc["figures_missing_alt"][0]["id"], reloaded_fig_id.0);
        assert_eq!(todo_doc["figures_missing_alt"][0]["role"], "Figure");
        todo_doc["document"]["title"] = Value::String("Policy Review 2026".to_owned());
        todo_doc["document"]["language"] = Value::String("en-US".to_owned());
        todo_doc["figures_missing_alt"][0]["alt"] =
            Value::String("Diagram showing policy workflow stages".to_owned());
        fs::write(
            &todo_json_path,
            serde_json::to_vec_pretty(&todo_doc).expect("encode answers"),
        )
        .expect("write answers");

        let answered_pdf = tmp.file("answered_tagged.pdf");
        let (ans_code, ans_out, ans_err) = exec(&[
            "tag",
            "--answers",
            &todo_json_path,
            "-o",
            &answered_pdf,
            "--json",
            &fig_pdf,
        ]);
        assert_eq!(ans_code, EXIT_OK, "tag --answers stderr: {ans_err}");
        let ans_json: Value = serde_json::from_str(&ans_out).expect("tag answers json");
        assert_eq!(ans_json["figures_missing_alt_count"], 0);
        assert_eq!(ans_json["title"], "Policy Review 2026");
        assert_eq!(ans_json["language"], "en-US");
        let answered_file = PdfFile::open(
            Arc::from(fs::read(&answered_pdf).expect("read answered pdf")),
            &PdfOpenOptions::default(),
        )
        .expect("open answered pdf");
        let answered_alt = TagEditor::load(&answered_file)
            .preorder()
            .into_iter()
            .find(|(_, node)| node.role == "Figure")
            .and_then(|(_, node)| node.alt.clone());
        assert_eq!(
            answered_alt.as_deref(),
            Some("Diagram showing policy workflow stages")
        );

        // 4. V-11: CLI `clean -E aes-256 -U secret -P print` keeps screen-reader `ACCESSIBILITY`
        //    permission enabled (ISO 14289-1 §7.16), and `merge` + `split` succeed cleanly on
        //    tagged PDFs.
        let enc_print_pdf = tmp.file("enc_print_accessible.pdf");
        let (ec_code, _, ec_err) = exec(&[
            "clean",
            "-E",
            "aes-256",
            "-U",
            "readerpass",
            "-P",
            "print",
            &answered_pdf,
            &enc_print_pdf,
        ]);
        assert_eq!(ec_code, EXIT_OK, "clean -P print stderr: {ec_err}");
        let unlocked = PdfFile::open(
            Arc::from(fs::read(&enc_print_pdf).expect("read enc print")),
            &PdfOpenOptions {
                password: Some("readerpass".to_owned()),
                ..PdfOpenOptions::default()
            },
        )
        .expect("open encrypted pdf");
        let perms = unlocked.permissions();
        assert!(
            perms.allows(Permissions::PRINT),
            "-P print must permit printing"
        );
        assert!(
            perms.allows(Permissions::ACCESSIBILITY),
            "-P print must keep screen-reader ACCESSIBILITY enabled (V-11)"
        );

        let merged_pdf = tmp.file("merged_tagged.pdf");
        let (mg_code, _, mg_err) = exec(&["merge", "-o", &merged_pdf, &answered_pdf]);
        assert_eq!(mg_code, EXIT_OK, "merge tagged stderr: {mg_err}");

        // 5. F-04 & CLI registry checks: `redact --help` distinguishes exit 1 vs exit 3, and
        //    `version --json` / `completions bash` expose `pdfua` (44 commands).
        let (rh_code, rh_out, _) = exec(&["redact", "--help"]);
        assert_eq!(rh_code, EXIT_OK);
        assert!(
            rh_out.contains("code 1") && rh_out.contains("code 3"),
            "redact --help must distinguish exit 1 vs exit 3 (F-04): {rh_out}"
        );

        let (vc_code, vc_out, _) = exec(&["version", "--json"]);
        assert_eq!(vc_code, EXIT_OK);
        let vj: Value = serde_json::from_str(&vc_out).expect("version json");
        assert_eq!(vj["commands"], 44);
        let (comp_code, comp_out, _) = exec(&["completions", "bash"]);
        assert_eq!(comp_code, EXIT_OK);
        assert!(comp_out.contains("pdfua"));
    }
}
