//! Stamps compile-time build version and UTC release date into `rupdf-core`.

use std::env;
use std::time::{SystemTime, UNIX_EPOCH};

/// Default pre-release version when `RUPDF_BUILD_VERSION` is unset and `Cargo.toml` is `0.1.0`.
const DEFAULT_PRERELEASE_VERSION: &str = "0.1.0-beta.5";

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=RUPDF_BUILD_VERSION");
    println!("cargo:rerun-if-env-changed=RUPDF_RELEASE_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");

    let version = resolve_build_version();
    let release_date = resolve_release_date();

    println!("cargo:rustc-env=RUPDF_BUILD_VERSION={version}");
    println!("cargo:rustc-env=RUPDF_RELEASE_DATE={release_date}");
}

fn resolve_build_version() -> String {
    if let Ok(raw) = env::var("RUPDF_BUILD_VERSION") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let pkg = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    if pkg.is_empty() || pkg == "0.1.0" {
        DEFAULT_PRERELEASE_VERSION.to_owned()
    } else {
        pkg
    }
}

fn resolve_release_date() -> String {
    if let Ok(raw) = env::var("RUPDF_RELEASE_DATE") {
        let trimmed = raw.trim();
        if !trimmed.is_empty() {
            return trimmed.to_owned();
        }
    }
    let unix_secs = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<u64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_secs())
        });
    format_utc_date(unix_secs)
}

/// Converts Unix epoch seconds into an ISO 8601 UTC date (`YYYY-MM-DD`) using Howard Hinnant's
/// `civil_from_days` algorithm.
fn format_utc_date(unix_secs: u64) -> String {
    let days = (unix_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}
