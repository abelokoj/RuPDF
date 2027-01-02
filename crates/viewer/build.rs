//! Embeds `Win32` `VS_VERSION_INFO` resources into `rupdf-viewer` on `Windows` `MSVC`.

#![forbid(unsafe_code)]

use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const BIN_NAME: &str = "rupdf-viewer";
const FILE_DESCRIPTION: &str = "RuPDF GPU Desktop Viewer";
const ORIGINAL_FILENAME: &str = "rupdf-viewer.exe";
const DEFAULT_PRERELEASE_VERSION: &str = "0.1.0-beta.6";

fn main() {
    println!("cargo:rerun-if-env-changed=RUPDF_BUILD_VERSION");
    println!("cargo:rerun-if-env-changed=RUPDF_RELEASE_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=build.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR for build.rs"));
    let env_version = env::var("RUPDF_BUILD_VERSION").ok();
    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_default();
    let version = env_version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|v| v.trim_start_matches(['v', 'V']).to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            if pkg_version.is_empty() || pkg_version == "0.1.0" {
                DEFAULT_PRERELEASE_VERSION.to_owned()
            } else {
                pkg_version
            }
        });
    let release_date = env::var("RUPDF_RELEASE_DATE")
        .ok()
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(current_utc_date);

    let res = build_version_res(&version, &release_date);
    let res_path = out_dir.join(format!("{BIN_NAME}.res"));
    fs::write(&res_path, res).expect("failed to write Windows version resource file");
    println!("cargo:rustc-link-arg-bin={BIN_NAME}={}", res_path.display());
}

fn current_utc_date() -> String {
    let unix_secs = env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        });
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}")
}

fn parse_version_quad(raw: &str) -> (u16, u16, u16, u16, bool) {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let without_meta = trimmed.split('+').next().unwrap_or(trimmed);
    let (core, pre) = match without_meta.split_once('-') {
        Some((c, p)) => (c, Some(p)),
        None => (without_meta, None),
    };
    let mut parts = core.split('.').map(|s| s.parse::<u16>().unwrap_or(0));
    let major = parts.next().unwrap_or(0);
    let minor = parts.next().unwrap_or(0);
    let patch = parts.next().unwrap_or(0);
    let core_build = parts.next();
    let pre_build = pre.and_then(|p| {
        p.rsplit(['.', '-', '_'])
            .find_map(|tok| tok.parse::<u16>().ok())
    });
    (
        major,
        minor,
        patch,
        core_build.or(pre_build).unwrap_or(0),
        pre.is_some(),
    )
}

fn pad_dword(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn push_utf16_nul(buf: &mut Vec<u8>, s: &str) {
    for unit in s.encode_utf16() {
        buf.extend_from_slice(&unit.to_le_bytes());
    }
    buf.extend_from_slice(&0_u16.to_le_bytes());
}

fn patch_u16_len(buf: &mut [u8], start: usize) {
    let len = u16::try_from(buf.len() - start).expect("VS_VERSION_INFO block exceeded 64 KiB");
    buf[start..start + 2].copy_from_slice(&len.to_le_bytes());
}

fn push_string_entry(buf: &mut Vec<u8>, key: &str, value: &str) {
    pad_dword(buf);
    let start = buf.len();
    let val_words = u16::try_from(value.encode_utf16().count() + 1)
        .expect("version string exceeded 65535 UTF-16 code units");
    buf.extend_from_slice(&0_u16.to_le_bytes());
    buf.extend_from_slice(&val_words.to_le_bytes());
    buf.extend_from_slice(&1_u16.to_le_bytes());
    push_utf16_nul(buf, key);
    pad_dword(buf);
    push_utf16_nul(buf, value);
    patch_u16_len(buf, start);
}

fn build_version_res(version: &str, release_date: &str) -> Vec<u8> {
    let (major, minor, patch, build, prerelease) = parse_version_quad(version);
    let file_version = format!("{major}.{minor}.{patch}.{build}");
    let product_version = format!("{version} ({release_date})");
    let comments = format!("Built {release_date} \u{2014} AGPL-3.0-or-later");

    let mut payload = Vec::with_capacity(1024);
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&52_u16.to_le_bytes());
    payload.extend_from_slice(&0_u16.to_le_bytes());
    push_utf16_nul(&mut payload, "VS_VERSION_INFO");
    pad_dword(&mut payload);

    let ver_ms = (u32::from(major) << 16) | u32::from(minor);
    let ver_ls = (u32::from(patch) << 16) | u32::from(build);
    let file_flags: u32 = if prerelease { 0x0000_0002 } else { 0 };
    for word in [
        0xFEEF_04BD_u32,
        0x0001_0000_u32,
        ver_ms,
        ver_ls,
        ver_ms,
        ver_ls,
        0x0000_003F_u32,
        file_flags,
        0x0004_0004_u32,
        0x0000_0001_u32,
        0_u32,
        0_u32,
        0_u32,
    ] {
        payload.extend_from_slice(&word.to_le_bytes());
    }

    pad_dword(&mut payload);
    let sfi_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&1_u16.to_le_bytes());
    push_utf16_nul(&mut payload, "StringFileInfo");
    pad_dword(&mut payload);

    let st_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&1_u16.to_le_bytes());
    push_utf16_nul(&mut payload, "040904B0");
    pad_dword(&mut payload);

    for (key, value) in [
        ("Comments", comments.as_str()),
        ("CompanyName", "RuPDF Contributors"),
        ("FileDescription", FILE_DESCRIPTION),
        ("FileVersion", file_version.as_str()),
        ("InternalName", BIN_NAME),
        (
            "LegalCopyright",
            "Copyright RuPDF Contributors (AGPL-3.0-or-later)",
        ),
        ("OriginalFilename", ORIGINAL_FILENAME),
        ("ProductName", "RuPDF"),
        ("ProductVersion", product_version.as_str()),
    ] {
        push_string_entry(&mut payload, key, value);
    }
    patch_u16_len(&mut payload, st_start);
    patch_u16_len(&mut payload, sfi_start);

    pad_dword(&mut payload);
    let vfi_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&1_u16.to_le_bytes());
    push_utf16_nul(&mut payload, "VarFileInfo");
    pad_dword(&mut payload);

    let var_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes());
    payload.extend_from_slice(&4_u16.to_le_bytes());
    payload.extend_from_slice(&0_u16.to_le_bytes());
    push_utf16_nul(&mut payload, "Translation");
    pad_dword(&mut payload);
    payload.extend_from_slice(&0x0409_u16.to_le_bytes());
    payload.extend_from_slice(&0x04B0_u16.to_le_bytes());
    patch_u16_len(&mut payload, var_start);
    patch_u16_len(&mut payload, vfi_start);

    patch_u16_len(&mut payload, 0);

    let mut res = Vec::with_capacity(64 + payload.len() + 4);
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&32_u32.to_le_bytes());
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    res.extend_from_slice(&0_u16.to_le_bytes());
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    res.extend_from_slice(&0_u16.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&0_u16.to_le_bytes());
    res.extend_from_slice(&0_u16.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());

    let data_size = u32::try_from(payload.len()).expect("version resource exceeded u32");
    res.extend_from_slice(&data_size.to_le_bytes());
    res.extend_from_slice(&32_u32.to_le_bytes());
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    res.extend_from_slice(&16_u16.to_le_bytes());
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes());
    res.extend_from_slice(&1_u16.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&0x0030_u16.to_le_bytes());
    res.extend_from_slice(&0x0409_u16.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());
    res.extend_from_slice(&0_u32.to_le_bytes());

    res.extend_from_slice(&payload);
    pad_dword(&mut res);
    res
}
