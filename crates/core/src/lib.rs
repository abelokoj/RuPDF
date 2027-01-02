//! The base of `RuPDF`: geometry, paths, limits, cancellation, caching, options, and formats.
//!
//! Page space has (0, 0) at the top left and y pointing down. Everything here is safe to share
//! between threads.

pub mod archive;
mod bits;
mod cache;
mod cancel;
mod color;
mod diagnostics;
mod format;
mod geometry;
mod limits;
mod natural;
pub mod number;
pub mod options;
pub mod page_space;
mod path;
pub mod text;
pub mod xml;

pub use bits::BitReader;
pub use cache::Cache;
pub use cancel::{CancelToken, Cancelled};
pub use color::ColorRgba8;
pub use diagnostics::Diagnostics;
pub use format::DocumentFormat;
pub use geometry::{IntRect, Matrix, Point, Quad, Rect};
pub use limits::Limits;
pub use natural::natural_cmp;
pub use path::{Path, PathSegment};

/// Build version string stamped at compile time (`RUPDF_BUILD_VERSION`, defaulting to
/// `"0.1.0-beta.6"`).
pub const BUILD_VERSION: &str = env!("RUPDF_BUILD_VERSION");

/// UTC release or build date (`YYYY-MM-DD`) stamped at compile time (`RUPDF_RELEASE_DATE`).
pub const RELEASE_DATE: &str = env!("RUPDF_RELEASE_DATE");

/// Formats a command-line or tool version banner as `"{bin_name} {BUILD_VERSION} ({RELEASE_DATE})"`.
#[must_use]
pub fn version_banner(bin_name: &str) -> String {
    format!("{bin_name} {BUILD_VERSION} ({RELEASE_DATE})")
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<BitReader<'static>>();
    assert_send_sync::<Cache<String, Vec<u8>>>();
    assert_send_sync::<CancelToken>();
    assert_send_sync::<Cancelled>();
    assert_send_sync::<ColorRgba8>();
    assert_send_sync::<Diagnostics>();
    assert_send_sync::<DocumentFormat>();
    assert_send_sync::<IntRect>();
    assert_send_sync::<Limits>();
    assert_send_sync::<Matrix>();
    assert_send_sync::<Path>();
    assert_send_sync::<Quad>();
    assert_send_sync::<Rect>();
    assert_send_sync::<options::OptionError>();
    assert_send_sync::<options::Options>();
    assert_send_sync::<page_space::PageGeometry>();
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_version_and_release_date_banner_are_well_formed() {
        assert!(!BUILD_VERSION.is_empty());
        let parts: Vec<&str> = RELEASE_DATE.split('-').collect();
        assert_eq!(parts.len(), 3, "unexpected RELEASE_DATE: {RELEASE_DATE:?}");
        assert_eq!(parts[0].len(), 4);
        assert_eq!(parts[1].len(), 2);
        assert_eq!(parts[2].len(), 2);
        let year: u32 = parts[0].parse().expect("4-digit year");
        let month: u32 = parts[1].parse().expect("2-digit month");
        let day: u32 = parts[2].parse().expect("2-digit day");
        assert!(year >= 1970);
        assert!((1..=12).contains(&month));
        assert!((1..=31).contains(&day));
        assert_eq!(
            version_banner("rupdf"),
            format!("rupdf {BUILD_VERSION} ({RELEASE_DATE})")
        );
    }
}
