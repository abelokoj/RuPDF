//! Pure-Rust, zero-dependency `Win32` `.res` (`VS_VERSION_INFO`) binary resource generator.
//!
//! Used by `build.rs` to embed standard `Windows` file-version metadata (`CompanyName`,
//! `FileDescription`, `FileVersion`, `ProductName`, `ProductVersion`, `Comments`,
//! `LegalCopyright`, `OriginalFilename`, `InternalName`) into `MSVC` executables without external
//! `rc.exe` or C build dependencies.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Default pre-release version when `RUPDF_BUILD_VERSION` is unset and `Cargo.toml` is `0.1.0`.
const DEFAULT_PRERELEASE_VERSION: &str = "0.1.0-beta.5";

/// Per-binary metadata embedded into a `Win32` `VS_VERSION_INFO` resource.
#[derive(Debug, Clone, Copy)]
pub(crate) struct VersionResSpec<'a> {
    /// Cargo `[[bin]]` target name (e.g. `"rupdf"`).
    pub(crate) bin_name: &'a str,
    /// Human-readable description shown in `Windows` Explorer file properties.
    pub(crate) description: &'a str,
    /// Original executable filename (e.g. `"rupdf.exe"`).
    pub(crate) original_filename: &'a str,
}

/// Parsed 4-part `Win32` file version `(major, minor, patch, build)` and pre-release flag.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ParsedVersionQuad {
    pub(crate) major: u16,
    pub(crate) minor: u16,
    pub(crate) patch: u16,
    pub(crate) build: u16,
    pub(crate) prerelease: bool,
}

impl ParsedVersionQuad {
    /// Formats the dotted 4-part `Win32` `FileVersion` string (e.g. `"0.1.0.5"`).
    #[must_use]
    pub(crate) fn dotted(self) -> String {
        format!(
            "{}.{}.{}.{}",
            self.major, self.minor, self.patch, self.build
        )
    }
}

/// Parses a semver or tag string (such as `"0.1.0-beta.5"`, `"v0.1.0"`, or `"1.2.3.4"`) into a
/// 4-part `Win32` version quad.
#[must_use]
pub(crate) fn parse_version_quad(raw: &str) -> ParsedVersionQuad {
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

    ParsedVersionQuad {
        major,
        minor,
        patch,
        build: core_build.or(pre_build).unwrap_or(0),
        prerelease: pre.is_some(),
    }
}

/// Converts Unix timestamp seconds (UTC) into an ISO-8601 `YYYY-MM-DD` date string.
#[must_use]
pub(crate) fn utc_date_from_unix_secs(unix_secs: i64) -> String {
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

/// Resolves the build release date from `RUPDF_RELEASE_DATE`, `SOURCE_DATE_EPOCH`, or the current
/// UTC date.
#[must_use]
pub(crate) fn resolve_release_date(env_date: Option<&str>) -> String {
    if let Some(date) = env_date.map(str::trim).filter(|s| !s.is_empty()) {
        return date.to_owned();
    }
    let secs = std::env::var("SOURCE_DATE_EPOCH")
        .ok()
        .and_then(|s| s.trim().parse::<i64>().ok())
        .unwrap_or_else(|| {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0_i64, |d| i64::try_from(d.as_secs()).unwrap_or(0))
        });
    utc_date_from_unix_secs(secs)
}

/// Resolves the display build version from `RUPDF_BUILD_VERSION` or falls back to `pkg_version`
/// (mapping `"0.1.0"` to `"0.1.0-beta.5"` to match `rupdf_core::BUILD_VERSION`).
#[must_use]
pub(crate) fn resolve_build_version(env_version: Option<&str>, pkg_version: &str) -> String {
    if let Some(v) = env_version
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| s.trim_start_matches(['v', 'V']))
        .filter(|s| !s.is_empty())
    {
        return v.to_owned();
    }
    if pkg_version.is_empty() || pkg_version == "0.1.0" {
        DEFAULT_PRERELEASE_VERSION.to_owned()
    } else {
        pkg_version.to_owned()
    }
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
        .expect("version string value exceeded 65535 UTF-16 code units");
    buf.extend_from_slice(&0_u16.to_le_bytes()); // wLength (patched below)
    buf.extend_from_slice(&val_words.to_le_bytes()); // wValueLength (WCHARs incl. NUL)
    buf.extend_from_slice(&1_u16.to_le_bytes()); // wType = 1 (text)
    push_utf16_nul(buf, key);
    pad_dword(buf);
    push_utf16_nul(buf, value);
    patch_u16_len(buf, start);
}

/// Builds a complete `Win32` binary `.res` file containing `RT_VERSION` (`16`), ID `1`,
/// language `0x0409` (`en-US`), with `VS_FIXEDFILEINFO`, `StringFileInfo` (`040904B0`), and
/// `VarFileInfo` (`Translation`).
#[must_use]
pub(crate) fn build_version_res(
    spec: VersionResSpec<'_>,
    version: &str,
    release_date: &str,
) -> Vec<u8> {
    let quad = parse_version_quad(version);
    let file_version = quad.dotted();
    let product_version = format!("{version} ({release_date})");
    let comments = format!("Built {release_date} \u{2014} AGPL-3.0-or-later");

    // 1. Build VS_VERSIONINFO payload.
    let mut payload = Vec::with_capacity(1024);
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wLength (patched at end)
    payload.extend_from_slice(&52_u16.to_le_bytes()); // wValueLength = sizeof(VS_FIXEDFILEINFO)
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wType = 0 (binary)
    push_utf16_nul(&mut payload, "VS_VERSION_INFO");
    pad_dword(&mut payload);

    // VS_FIXEDFILEINFO (52 bytes = 13 x u32).
    let ver_ms = (u32::from(quad.major) << 16) | u32::from(quad.minor);
    let ver_ls = (u32::from(quad.patch) << 16) | u32::from(quad.build);
    let file_flags: u32 = if quad.prerelease { 0x0000_0002 } else { 0 };
    for word in [
        0xFEEF_04BD_u32, // dwSignature
        0x0001_0000_u32, // dwStrucVersion (1.0)
        ver_ms,          // dwFileVersionMS
        ver_ls,          // dwFileVersionLS
        ver_ms,          // dwProductVersionMS
        ver_ls,          // dwProductVersionLS
        0x0000_003F_u32, // dwFileFlagsMask (VS_FFI_FILEFLAGSMASK)
        file_flags,      // dwFileFlags (VS_FF_PRERELEASE if pre-release)
        0x0004_0004_u32, // dwFileOS (VOS_NT_WINDOWS32)
        0x0000_0001_u32, // dwFileType (VFT_APP)
        0x0000_0000_u32, // dwFileSubtype (VFT2_UNKNOWN)
        0x0000_0000_u32, // dwFileDateMS
        0x0000_0000_u32, // dwFileDateLS
    ] {
        payload.extend_from_slice(&word.to_le_bytes());
    }

    // StringFileInfo block.
    pad_dword(&mut payload);
    let sfi_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wLength
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wValueLength
    payload.extend_from_slice(&1_u16.to_le_bytes()); // wType = 1 (text)
    push_utf16_nul(&mut payload, "StringFileInfo");
    pad_dword(&mut payload);

    // StringTable block (en-US = 0409, Unicode CP 1200 = 04B0).
    let st_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wLength
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wValueLength
    payload.extend_from_slice(&1_u16.to_le_bytes()); // wType = 1 (text)
    push_utf16_nul(&mut payload, "040904B0");
    pad_dword(&mut payload);

    let entries: [(&str, &str); 9] = [
        ("Comments", comments.as_str()),
        ("CompanyName", "RuPDF Contributors"),
        ("FileDescription", spec.description),
        ("FileVersion", file_version.as_str()),
        ("InternalName", spec.bin_name),
        (
            "LegalCopyright",
            "Copyright RuPDF Contributors (AGPL-3.0-or-later)",
        ),
        ("OriginalFilename", spec.original_filename),
        ("ProductName", "RuPDF"),
        ("ProductVersion", product_version.as_str()),
    ];
    for (key, value) in entries {
        push_string_entry(&mut payload, key, value);
    }
    patch_u16_len(&mut payload, st_start);
    patch_u16_len(&mut payload, sfi_start);

    // VarFileInfo block.
    pad_dword(&mut payload);
    let vfi_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wLength
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wValueLength
    payload.extend_from_slice(&1_u16.to_le_bytes()); // wType = 1 (text)
    push_utf16_nul(&mut payload, "VarFileInfo");
    pad_dword(&mut payload);

    // Translation Var block: 0x0409 (en-US) + 0x04B0 (Unicode).
    let var_start = payload.len();
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wLength
    payload.extend_from_slice(&4_u16.to_le_bytes()); // wValueLength = 4 bytes
    payload.extend_from_slice(&0_u16.to_le_bytes()); // wType = 0 (binary)
    push_utf16_nul(&mut payload, "Translation");
    pad_dword(&mut payload);
    payload.extend_from_slice(&0x0409_u16.to_le_bytes());
    payload.extend_from_slice(&0x04B0_u16.to_le_bytes());
    patch_u16_len(&mut payload, var_start);
    patch_u16_len(&mut payload, vfi_start);

    patch_u16_len(&mut payload, 0);

    // 2. Wrap payload in a valid 32-bit Win32 .res container.
    let mut res = Vec::with_capacity(64 + payload.len() + 4);

    // 32-byte empty header required at the start of every 32-bit .res file.
    res.extend_from_slice(&0_u32.to_le_bytes()); // DataSize
    res.extend_from_slice(&32_u32.to_le_bytes()); // HeaderSize
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes()); // Type prefix
    res.extend_from_slice(&0_u16.to_le_bytes()); // Type = 0
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes()); // Name prefix
    res.extend_from_slice(&0_u16.to_le_bytes()); // Name = 0
    res.extend_from_slice(&0_u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0_u16.to_le_bytes()); // MemoryFlags
    res.extend_from_slice(&0_u16.to_le_bytes()); // LanguageId
    res.extend_from_slice(&0_u32.to_le_bytes()); // Version
    res.extend_from_slice(&0_u32.to_le_bytes()); // Characteristics

    // 32-byte resource header for RT_VERSION (16), ID 1, en-US (0x0409).
    let data_size = u32::try_from(payload.len()).expect("version resource exceeded u32");
    res.extend_from_slice(&data_size.to_le_bytes()); // DataSize
    res.extend_from_slice(&32_u32.to_le_bytes()); // HeaderSize
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes()); // Type prefix
    res.extend_from_slice(&16_u16.to_le_bytes()); // RT_VERSION = 16
    res.extend_from_slice(&0xFFFF_u16.to_le_bytes()); // Name prefix
    res.extend_from_slice(&1_u16.to_le_bytes()); // VS_VERSION_INFO = 1
    res.extend_from_slice(&0_u32.to_le_bytes()); // DataVersion
    res.extend_from_slice(&0x0030_u16.to_le_bytes()); // MemoryFlags = MOVEABLE | PURE
    res.extend_from_slice(&0x0409_u16.to_le_bytes()); // LanguageId = en-US
    res.extend_from_slice(&0_u32.to_le_bytes()); // Version
    res.extend_from_slice(&0_u32.to_le_bytes()); // Characteristics

    res.extend_from_slice(&payload);
    pad_dword(&mut res);
    res
}

/// Writes a `.res` file for `spec` into `out_dir` and returns the written path.
pub(crate) fn write_version_res(
    out_dir: &Path,
    spec: VersionResSpec<'_>,
    version: &str,
    release_date: &str,
) -> Result<PathBuf, std::io::Error> {
    let bytes = build_version_res(spec, version, release_date);
    let path = out_dir.join(format!("{}.res", spec.bin_name));
    fs::write(&path, bytes)?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_u16_le(bytes: &[u8], off: usize) -> u16 {
        u16::from_le_bytes([bytes[off], bytes[off + 1]])
    }

    fn read_u32_le(bytes: &[u8], off: usize) -> u32 {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    }

    fn read_utf16_nul(bytes: &[u8], mut off: usize) -> (String, usize) {
        let mut units = Vec::new();
        while off + 1 < bytes.len() {
            let u = read_u16_le(bytes, off);
            off += 2;
            if u == 0 {
                break;
            }
            units.push(u);
        }
        (String::from_utf16(&units).expect("valid utf-16"), off)
    }

    fn align4(off: usize) -> usize {
        (off + 3) & !3
    }

    #[test]
    fn version_quad_and_utc_date_parsing_cover_releases_and_leap_years() {
        let beta = parse_version_quad("0.1.0-beta.5");
        assert_eq!(beta.dotted(), "0.1.0.5");
        assert!(beta.prerelease);

        let tagged = parse_version_quad("v1.4.2-rc.7");
        assert_eq!(tagged.dotted(), "1.4.2.7");
        assert!(tagged.prerelease);

        let stable = parse_version_quad("2.3.5");
        assert_eq!(stable.dotted(), "2.3.5.0");
        assert!(!stable.prerelease);

        assert_eq!(utc_date_from_unix_secs(0), "1970-01-01");
        assert_eq!(utc_date_from_unix_secs(951_782_400), "2000-02-29");
        assert_eq!(utc_date_from_unix_secs(1_709_164_800), "2024-02-29");
        assert_eq!(utc_date_from_unix_secs(1_798_502_400), "2026-12-29");

        assert_eq!(resolve_release_date(Some(" 2026-12-31 ")), "2026-12-31");
        assert_eq!(resolve_release_date(None).len(), 10);
        assert_eq!(
            resolve_build_version(Some("v0.1.0-beta.5"), "0.1.0"),
            "0.1.0-beta.5"
        );
        assert_eq!(resolve_build_version(None, "0.1.0"), "0.1.0-beta.5");
        assert_eq!(resolve_build_version(None, "1.2.3"), "1.2.3");
    }

    #[test]
    fn win32_res_layout_headers_fixed_info_and_utf16_strings_are_valid() {
        let spec = VersionResSpec {
            bin_name: "rupdf",
            description: "RuPDF Multi-Format Document Engine CLI",
            original_filename: "rupdf.exe",
        };
        let res = build_version_res(spec, "0.1.0-beta.5", "2026-12-31");

        // Whole file is DWORD-aligned and starts with 32-byte empty header + 32-byte RT_VERSION header.
        assert!(res.len().is_multiple_of(4));
        assert_eq!(read_u32_le(&res, 0), 0);
        assert_eq!(read_u32_le(&res, 4), 32);
        assert_eq!(read_u16_le(&res, 8), 0xFFFF);
        assert_eq!(read_u16_le(&res, 10), 0);

        // Second header: RT_VERSION (16), ID 1, en-US (0x0409).
        let data_size = read_u32_le(&res, 32) as usize;
        assert_eq!(read_u32_le(&res, 36), 32);
        assert_eq!(read_u16_le(&res, 40), 0xFFFF);
        assert_eq!(read_u16_le(&res, 42), 16);
        assert_eq!(read_u16_le(&res, 44), 0xFFFF);
        assert_eq!(read_u16_le(&res, 46), 1);
        assert_eq!(read_u16_le(&res, 52), 0x0030);
        assert_eq!(read_u16_le(&res, 54), 0x0409);

        // Parse VS_VERSIONINFO payload.
        let payload = &res[64..64 + data_size];
        let root_len = read_u16_le(payload, 0) as usize;
        assert_eq!(root_len, payload.len());
        assert_eq!(read_u16_le(payload, 2), 52); // sizeof(VS_FIXEDFILEINFO)
        assert_eq!(read_u16_le(payload, 4), 0); // binary
        let (root_key, after_key) = read_utf16_nul(payload, 6);
        assert_eq!(root_key, "VS_VERSION_INFO");

        let ffi_off = align4(after_key);
        assert_eq!(read_u32_le(payload, ffi_off), 0xFEEF_04BD); // signature
        assert_eq!(read_u32_le(payload, ffi_off + 8), 0x0000_0001); // 0.1
        assert_eq!(read_u32_le(payload, ffi_off + 12), 0x0000_0005); // 0.5
        assert_eq!(read_u32_le(payload, ffi_off + 28), 0x0000_0002); // VS_FF_PRERELEASE

        // Parse StringFileInfo -> StringTable (040904B0) -> String entries.
        let sfi_off = align4(ffi_off + 52);
        let sfi_len = read_u16_le(payload, sfi_off) as usize;
        let (sfi_key, after_sfi_key) = read_utf16_nul(payload, sfi_off + 6);
        assert_eq!(sfi_key, "StringFileInfo");

        let st_off = align4(after_sfi_key);
        let st_len = read_u16_le(payload, st_off) as usize;
        let (st_key, after_st_key) = read_utf16_nul(payload, st_off + 6);
        assert_eq!(st_key, "040904B0");

        let mut cursor = align4(after_st_key);
        let st_end = st_off + st_len;
        let mut pairs = Vec::new();
        while cursor < st_end {
            assert!(
                cursor.is_multiple_of(4),
                "String child must start DWORD-aligned"
            );
            let entry_len = read_u16_le(payload, cursor) as usize;
            let val_words = read_u16_le(payload, cursor + 2) as usize;
            assert_eq!(read_u16_le(payload, cursor + 4), 1);
            let (k, after_k) = read_utf16_nul(payload, cursor + 6);
            let val_off = align4(after_k);
            let (v, after_v) = read_utf16_nul(payload, val_off);
            assert_eq!((after_v - val_off) / 2, val_words);
            assert_eq!(after_v - cursor, entry_len);
            pairs.push((k, v));
            cursor = align4(cursor + entry_len);
        }

        let find = |k: &str| {
            pairs
                .iter()
                .find(|(key, _)| key == k)
                .map(|(_, v)| v.as_str())
        };
        assert_eq!(find("CompanyName"), Some("RuPDF Contributors"));
        assert_eq!(
            find("FileDescription"),
            Some("RuPDF Multi-Format Document Engine CLI")
        );
        assert_eq!(find("FileVersion"), Some("0.1.0.5"));
        assert_eq!(find("ProductName"), Some("RuPDF"));
        assert_eq!(find("ProductVersion"), Some("0.1.0-beta.5 (2026-12-31)"));
        assert_eq!(find("OriginalFilename"), Some("rupdf.exe"));
        assert_eq!(find("InternalName"), Some("rupdf"));
        assert_eq!(
            find("Comments"),
            Some("Built 2026-12-31 \u{2014} AGPL-3.0-or-later")
        );
        assert_eq!(
            find("LegalCopyright"),
            Some("Copyright RuPDF Contributors (AGPL-3.0-or-later)")
        );

        // Parse VarFileInfo -> Translation = (0x0409, 0x04B0).
        let vfi_off = align4(sfi_off + sfi_len);
        let (vfi_key, after_vfi_key) = read_utf16_nul(payload, vfi_off + 6);
        assert_eq!(vfi_key, "VarFileInfo");
        let var_off = align4(after_vfi_key);
        assert_eq!(read_u16_le(payload, var_off + 2), 4);
        assert_eq!(read_u16_le(payload, var_off + 4), 0);
        let (var_key, after_var_key) = read_utf16_nul(payload, var_off + 6);
        assert_eq!(var_key, "Translation");
        let tr_off = align4(after_var_key);
        assert_eq!(read_u16_le(payload, tr_off), 0x0409);
        assert_eq!(read_u16_le(payload, tr_off + 2), 0x04B0);

        // Verify disk write helper as well.
        let tmp_dir =
            std::env::temp_dir().join(format!("rupdf-build-res-test-{}", std::process::id()));
        fs::create_dir_all(&tmp_dir).expect("create temp dir");
        let written =
            write_version_res(&tmp_dir, spec, "0.1.0-beta.5", "2026-12-31").expect("write .res");
        assert_eq!(fs::read(&written).expect("read .res"), res);
        let _ = fs::remove_file(&written);
        let _ = fs::remove_dir(&tmp_dir);
    }
}
