//! Embeds `Win32` `VS_VERSION_INFO` resources into `rupdf` and `rupdf-raster` on `Windows` `MSVC`.

#![forbid(unsafe_code)]

mod build_res;

use std::env;
use std::path::PathBuf;

use build_res::{VersionResSpec, resolve_build_version, resolve_release_date, write_version_res};

fn main() {
    println!("cargo:rerun-if-env-changed=RUPDF_BUILD_VERSION");
    println!("cargo:rerun-if-env-changed=RUPDF_RELEASE_DATE");
    println!("cargo:rerun-if-env-changed=SOURCE_DATE_EPOCH");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=build_res.rs");

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return;
    }

    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("Cargo sets OUT_DIR for build.rs"));
    let env_version = env::var("RUPDF_BUILD_VERSION").ok();
    let pkg_version = env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".to_owned());
    let version = resolve_build_version(env_version.as_deref(), &pkg_version);
    let env_date = env::var("RUPDF_RELEASE_DATE").ok();
    let release_date = resolve_release_date(env_date.as_deref());

    let specs = [
        VersionResSpec {
            bin_name: "rupdf",
            description: "RuPDF Multi-Format Document Engine CLI",
            original_filename: "rupdf.exe",
        },
        VersionResSpec {
            bin_name: "rupdf-raster",
            description: "RuPDF Multi-Format Rasterization CLI",
            original_filename: "rupdf-raster.exe",
        },
    ];

    for spec in specs {
        let res_path = write_version_res(&out_dir, spec, &version, &release_date)
            .expect("failed to write Windows version resource file");
        println!(
            "cargo:rustc-link-arg-bin={}={}",
            spec.bin_name,
            res_path.display()
        );
    }
}
