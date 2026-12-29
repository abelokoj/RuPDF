//! Dedicated streaming/banded printer rasterizer CLI (`rupdf-raster`).

#![forbid(unsafe_code)]

use std::process::ExitCode;

fn main() -> ExitCode {
    rupdf_cli::run_raster_process()
}
