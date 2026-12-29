//! Print job pipeline (`E-64`): page range resolution, scaling, duplex, orientation, raster
//! spooling, and headless test/system spooler backends.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use rupdf::{Document, RenderConfig};
use rupdf_color::ColorSpace;
use rupdf_core::{CancelToken, Matrix};
use rupdf_display::{PageParts, Usage};
use rupdf_render::{AlphaChannel, Background, Depth, Pixmap, Samples};

use crate::error::ViewerError;

/// Default print resolution in DPI (`150` balances crispness and spool size; callers may raise to
/// `300` or `600` DPI).
pub const DEFAULT_PRINT_DPI: f32 = 150.0;

/// Default US Letter media width in PDF points (`8.5 in`).
pub const LETTER_WIDTH_PT: f32 = 612.0;

/// Default US Letter media height in PDF points (`11.0 in`).
pub const LETTER_HEIGHT_PT: f32 = 792.0;

/// PWG Raster v2 file sync word (`RaS2`, PWG 5102.4).
const PWG_SYNC_WORD: &[u8; 4] = b"RaS2";

/// Size in bytes of one PWG Raster v2 page header (`PageHeader2`, PWG 5102.4 section 4.3).
const PWG_PAGE_HEADER_BYTES: usize = 1796;

/// Maximum identical consecutive scanlines represented by one PWG line-repeat count byte.
const PWG_MAX_REPEAT_ROWS: usize = 256;

/// Maximum pixels represented by one PWG `PackBits` packet count byte.
const PWG_MAX_PACK_PIXELS: usize = 128;

/// Process-wide monotonic sequence number ensuring unique exclusive temporary spool filenames.
static SPOOL_FILE_SEQ: AtomicU64 = AtomicU64::new(0);

/// Subset of document pages to include in a print job.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
#[non_exhaustive]
pub enum PrintPageRange {
    /// Print every page in the document in order (`0..page_count`).
    #[default]
    All,
    /// Print only a single 0-based page index.
    Current(usize),
    /// Print an explicit ordered list of 0-based page indices.
    Range(Vec<usize>),
}

impl PrintPageRange {
    /// Parses a 1-based user page range specification such as `"1-3, 5, 8-10"` into a
    /// [`PrintPageRange::Range`].
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError::InvalidState`] if the specification is empty, malformed, or refers
    /// to pages outside `1..=page_count`.
    pub fn parse_spec(spec: &str, page_count: usize) -> Result<Self, ViewerError> {
        let trimmed = spec.trim();
        if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("all") {
            return Ok(Self::All);
        }
        let mut pages = Vec::new();
        for part in trimmed.split(',') {
            let token = part.trim();
            if token.is_empty() {
                continue;
            }
            if let Some((start_s, end_s)) = token.split_once('-') {
                let start: usize = start_s.trim().parse().map_err(|_| {
                    ViewerError::InvalidState(format!("invalid page number `{start_s}`"))
                })?;
                let end: usize = end_s.trim().parse().map_err(|_| {
                    ViewerError::InvalidState(format!("invalid page number `{end_s}`"))
                })?;
                if start == 0 || end == 0 || start > end || end > page_count {
                    return Err(ViewerError::InvalidState(format!(
                        "page range {start}-{end} out of bounds for {page_count} pages"
                    )));
                }
                for p1 in start..=end {
                    pages.push(p1 - 1);
                }
            } else {
                let p1: usize = token.parse().map_err(|_| {
                    ViewerError::InvalidState(format!("invalid page number `{token}`"))
                })?;
                if p1 == 0 || p1 > page_count {
                    return Err(ViewerError::InvalidState(format!(
                        "page {p1} out of bounds for {page_count} pages"
                    )));
                }
                pages.push(p1 - 1);
            }
        }
        if pages.is_empty() {
            return Err(ViewerError::InvalidState(
                "page range produced no pages".to_owned(),
            ));
        }
        Ok(Self::Range(pages))
    }

    /// Resolves the ordered 0-based page indices for a document with `page_count` pages.
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError::InvalidState`] when the document has zero pages or any requested
    /// page index is out of range.
    pub fn resolve(&self, page_count: usize) -> Result<Vec<usize>, ViewerError> {
        if page_count == 0 {
            return Err(ViewerError::InvalidState(
                "cannot print an empty document".to_owned(),
            ));
        }
        match self {
            Self::All => Ok((0..page_count).collect()),
            Self::Current(page) => {
                if *page >= page_count {
                    return Err(ViewerError::InvalidState(format!(
                        "current page {} out of range (count {page_count})",
                        page + 1
                    )));
                }
                Ok(vec![*page])
            }
            Self::Range(pages) => {
                if pages.is_empty() {
                    return Err(ViewerError::InvalidState(
                        "print page range is empty".to_owned(),
                    ));
                }
                for &page in pages {
                    if page >= page_count {
                        return Err(ViewerError::InvalidState(format!(
                            "page {} out of range (count {page_count})",
                            page + 1
                        )));
                    }
                }
                Ok(pages.clone())
            }
        }
    }
}

/// How each page is scaled onto the target print media sheet.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
#[non_exhaustive]
pub enum PrintScalingMode {
    /// Uniformly scale up or down to fit inside the target sheet.
    #[default]
    Fit,
    /// Scale down only when the page exceeds the target sheet; smaller pages keep actual size.
    ShrinkToFit,
    /// Print at 100% (`1:1`) physical size.
    ActualSize,
    /// Scale by an explicit percentage (e.g. `50.0` = 50%, `125.0` = 125%).
    CustomPercent(f32),
}

/// Duplex (double-sided) binding edge setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PrintDuplex {
    /// Single-sided printing.
    #[default]
    Simplex,
    /// Double-sided, flipping along the long edge (standard book/report).
    LongEdge,
    /// Double-sided, flipping along the short edge (calendar/notepad).
    ShortEdge,
}

/// Target sheet orientation policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PrintOrientation {
    /// Automatically rotate wide pages onto landscape sheets to minimize clipping.
    #[default]
    Auto,
    /// Force portrait sheet orientation.
    Portrait,
    /// Force landscape sheet orientation.
    Landscape,
}

/// Output color policy for printed sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum PrintColorMode {
    /// Full `sRGB` color output.
    #[default]
    Color,
    /// Device grayscale output.
    Grayscale,
}

/// Multi-copy page ordering mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[non_exhaustive]
pub enum CollationMode {
    /// Complete copies in sequence (`1, 2, 3, 1, 2, 3`).
    #[default]
    Collated,
    /// Repeat each page before moving to the next (`1, 1, 2, 2, 3, 3`).
    Uncollated,
}

/// Complete configuration for executing a document print job (`E-64`).
#[derive(Debug, Clone)]
#[non_exhaustive]
pub struct PrintJobConfig {
    /// Human-readable job title sent to the print spooler.
    pub job_name: String,
    /// Optional OS printer queue name (`None` selects the default printer).
    pub printer_name: Option<String>,
    /// Selected page subset.
    pub page_range: PrintPageRange,
    /// Page-to-sheet scaling policy.
    pub scaling: PrintScalingMode,
    /// Duplex binding mode.
    pub duplex: PrintDuplex,
    /// Sheet orientation policy.
    pub orientation: PrintOrientation,
    /// Color or grayscale rendering.
    pub color_mode: PrintColorMode,
    /// Number of copies (`>= 1`).
    pub copies: u16,
    /// Copy ordering policy.
    pub collation: CollationMode,
    /// Target rasterization resolution in DPI.
    pub dpi: f32,
    /// Portrait sheet width in PDF points (default Letter `612.0`).
    pub media_width_pt: f32,
    /// Portrait sheet height in PDF points (default Letter `792.0`).
    pub media_height_pt: f32,
}

impl Default for PrintJobConfig {
    fn default() -> Self {
        Self {
            job_name: "RuPDF Document".to_owned(),
            printer_name: None,
            page_range: PrintPageRange::All,
            scaling: PrintScalingMode::Fit,
            duplex: PrintDuplex::Simplex,
            orientation: PrintOrientation::Auto,
            color_mode: PrintColorMode::Color,
            copies: 1,
            collation: CollationMode::Collated,
            dpi: DEFAULT_PRINT_DPI,
            media_width_pt: LETTER_WIDTH_PT,
            media_height_pt: LETTER_HEIGHT_PT,
        }
    }
}

impl PrintJobConfig {
    /// Creates a print configuration with standard Letter defaults.
    #[must_use]
    pub fn new(job_name: impl Into<String>) -> Self {
        Self {
            job_name: job_name.into(),
            ..Self::default()
        }
    }
}

/// User-selectable print dialog options forwarded to page rendering and OS print spoolers (`F-17`).
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct PrintOptions {
    /// Target OS printer queue name (`None` or blank selects the system default printer).
    pub printer_name: Option<String>,
    /// 1-based page range specification (e.g. `"all"`, `"1-3, 5"`); `None` or blank prints all pages.
    pub page_range: Option<String>,
    /// Number of copies to print (`>= 1`).
    pub copies: u16,
    /// Duplex (single-sided or double-sided) binding mode.
    pub duplex: PrintDuplex,
    /// Page orientation policy.
    pub orientation: PrintOrientation,
    /// Scales pages to fit the printable sheet when `true`, or prints at actual size when `false`.
    pub fit_to_page: bool,
    /// Color or grayscale print output mode.
    pub color_mode: PrintColorMode,
}

impl Default for PrintOptions {
    fn default() -> Self {
        Self {
            printer_name: None,
            page_range: None,
            copies: 1,
            duplex: PrintDuplex::Simplex,
            orientation: PrintOrientation::Auto,
            fit_to_page: true,
            color_mode: PrintColorMode::Color,
        }
    }
}

impl PrintOptions {
    /// Creates default print options (`default printer`, `all pages`, `1 copy`, `simplex`, `auto`,
    /// `fit-to-page`, `color`).
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Derives [`PrintOptions`] from an existing [`PrintJobConfig`].
    #[must_use]
    pub fn from_config(config: &PrintJobConfig) -> Self {
        Self {
            printer_name: config.printer_name.clone(),
            page_range: Self::format_page_range(&config.page_range),
            copies: config.copies.max(1),
            duplex: config.duplex,
            orientation: config.orientation,
            fit_to_page: matches!(
                config.scaling,
                PrintScalingMode::Fit | PrintScalingMode::ShrinkToFit
            ),
            color_mode: config.color_mode,
        }
    }

    /// Converts these user options into a validated [`PrintJobConfig`] for a document with
    /// `page_count` pages.
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError::InvalidState`] if `copies == 0` or `page_range` is invalid or out
    /// of bounds for `page_count`.
    pub fn to_job_config(
        &self,
        job_name: impl Into<String>,
        page_count: usize,
    ) -> Result<PrintJobConfig, ViewerError> {
        if self.copies == 0 {
            return Err(ViewerError::InvalidState(
                "print copy count must be at least 1".to_owned(),
            ));
        }
        let page_range = match self.page_range.as_deref().map(str::trim) {
            None | Some("") => PrintPageRange::All,
            Some(spec) => PrintPageRange::parse_spec(spec, page_count)?,
        };
        let printer_name = self
            .printer_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned);
        let mut cfg = PrintJobConfig::new(job_name);
        cfg.printer_name = printer_name;
        cfg.page_range = page_range;
        cfg.copies = self.copies;
        cfg.duplex = self.duplex;
        cfg.orientation = self.orientation;
        cfg.scaling = if self.fit_to_page {
            PrintScalingMode::Fit
        } else {
            PrintScalingMode::ActualSize
        };
        cfg.color_mode = self.color_mode;
        Ok(cfg)
    }

    /// Formats a [`PrintPageRange`] into a compact 1-based CUPS/spooler range string (such as
    /// `"1-3,5"`), or returns `None` for [`PrintPageRange::All`].
    #[must_use]
    pub fn format_page_range(range: &PrintPageRange) -> Option<String> {
        match range {
            PrintPageRange::All => None,
            PrintPageRange::Current(page) => Some((page + 1).to_string()),
            PrintPageRange::Range(pages) if pages.is_empty() => None,
            PrintPageRange::Range(pages) => {
                let mut parts: Vec<String> = Vec::new();
                let mut run_start = pages[0] + 1;
                let mut run_end = run_start;
                for &p in &pages[1..] {
                    let p1 = p + 1;
                    if p1 == run_end + 1 {
                        run_end = p1;
                    } else {
                        if run_start == run_end {
                            parts.push(run_start.to_string());
                        } else {
                            parts.push(format!("{run_start}-{run_end}"));
                        }
                        run_start = p1;
                        run_end = p1;
                    }
                }
                if run_start == run_end {
                    parts.push(run_start.to_string());
                } else {
                    parts.push(format!("{run_start}-{run_end}"));
                }
                Some(parts.join(","))
            }
        }
    }
}

/// One rasterized page delivered to a [`PrintSpooler`].
#[derive(Debug, Clone)]
pub struct PrintPageRaster {
    /// 0-based page index in the source document.
    pub page_index: usize,
    /// 0-based copy index (`0..copies`).
    pub copy_index: u16,
    /// Width of [`Self::pixels_rgba8`] in pixels.
    pub width: u32,
    /// Height of [`Self::pixels_rgba8`] in pixels.
    pub height: u32,
    /// Effective print DPI.
    pub dpi: f32,
    /// Effective scale factor applied relative to 100% document points.
    pub scale_factor: f32,
    /// Whether the sheet was oriented landscape.
    pub landscape: bool,
    /// Tightly packed RGBA8 pixel buffer (`width * height * 4` bytes).
    pub pixels_rgba8: Vec<u8>,
}

impl PrintPageRaster {
    /// Encodes this page into a PWG Raster v2 page header (1796 bytes) followed by PWG 5102.4
    /// `PackBits`-compressed 24-bit `sRGB` scanlines suitable for streaming to `CUPS` / IPP
    /// Everywhere printers.
    #[must_use]
    pub fn encode_pwg_page(&self, duplex: PrintDuplex) -> Vec<u8> {
        let mut header = [0_u8; PWG_PAGE_HEADER_BYTES];
        let pwg_tag = b"PwgRaster";
        header[0..pwg_tag.len()].copy_from_slice(pwg_tag);
        // Duplex flag at offset 272 (4 bytes big-endian) and tumble at offset 368.
        let duplex_u32: u32 = u32::from(duplex != PrintDuplex::Simplex);
        header[272..276].copy_from_slice(&duplex_u32.to_be_bytes());
        let tumble_u32: u32 = u32::from(duplex == PrintDuplex::ShortEdge);
        header[368..372].copy_from_slice(&tumble_u32.to_be_bytes());
        // HWResolution X/Y at offsets 276..284 (DPI).
        let dpi_u32 = self.dpi.round().clamp(72.0, 2400.0) as u32;
        header[276..280].copy_from_slice(&dpi_u32.to_be_bytes());
        header[280..284].copy_from_slice(&dpi_u32.to_be_bytes());
        // NumCopies = 1 (impressions are already expanded in the spool stream).
        header[340..344].copy_from_slice(&1_u32.to_be_bytes());
        // PageSize X/Y in PDF points at offsets 352..360.
        let page_size_x = ((f64::from(self.width) * 72.0) / f64::from(dpi_u32))
            .round()
            .max(1.0) as u32;
        let page_size_y = ((f64::from(self.height) * 72.0) / f64::from(dpi_u32))
            .round()
            .max(1.0) as u32;
        header[352..356].copy_from_slice(&page_size_x.to_be_bytes());
        header[356..360].copy_from_slice(&page_size_y.to_be_bytes());
        // Width / Height / BitsPerColor / BitsPerPixel / BytesPerLine / ColorOrder / ColorSpace.
        let bpl = self.width.saturating_mul(3);
        header[372..376].copy_from_slice(&self.width.to_be_bytes());
        header[376..380].copy_from_slice(&self.height.to_be_bytes());
        header[384..388].copy_from_slice(&8_u32.to_be_bytes()); // BitsPerColor = 8
        header[388..392].copy_from_slice(&24_u32.to_be_bytes()); // BitsPerPixel = 24
        header[392..396].copy_from_slice(&bpl.to_be_bytes());
        header[396..400].copy_from_slice(&0_u32.to_be_bytes()); // Chunky RGB
        header[400..404].copy_from_slice(&19_u32.to_be_bytes()); // PWG sRGB = 19
        header[420..424].copy_from_slice(&3_u32.to_be_bytes()); // NumColors = 3
        // PWG 5102.4 CrossFeedTransform / FeedTransform = +1 (no back-side mirroring).
        header[456..460].copy_from_slice(&1_u32.to_be_bytes());
        header[460..464].copy_from_slice(&1_u32.to_be_bytes());
        // ImageBoxRight / ImageBoxBottom covering the full page, AlternatePrimary = white.
        header[472..476].copy_from_slice(&self.width.to_be_bytes());
        header[476..480].copy_from_slice(&self.height.to_be_bytes());
        header[480..484].copy_from_slice(&0x00ff_ffff_u32.to_be_bytes());

        let mut out = Vec::with_capacity(PWG_PAGE_HEADER_BYTES + (self.width as usize) * 4);
        out.extend_from_slice(&header);
        pwg_packbits_encode_rgb24(
            self.width as usize,
            self.height as usize,
            &self.pixels_rgba8,
            &mut out,
        );
        out
    }
}

fn flush_pwg_packbits_row(row_rgb: &[u8], repeat_count: usize, out: &mut Vec<u8>) {
    if repeat_count == 0 || row_rgb.is_empty() {
        return;
    }
    out.push((repeat_count - 1) as u8);
    let (pixels, _) = row_rgb.as_chunks::<3>();
    let mut rest = pixels;
    while let [first, after @ ..] = rest {
        let equal = 1 + after
            .iter()
            .take(PWG_MAX_PACK_PIXELS - 1)
            .take_while(|px| *px == first)
            .count();
        let mixed = rest
            .windows(2)
            .position(|pair| pair[0] == pair[1])
            .unwrap_or(rest.len())
            .min(PWG_MAX_PACK_PIXELS);
        let used = if equal > 1 || mixed < 2 {
            out.push((equal - 1) as u8);
            out.extend_from_slice(first);
            equal
        } else {
            out.push((257 - mixed) as u8);
            for px in &rest[..mixed] {
                out.extend_from_slice(px);
            }
            mixed
        };
        rest = &rest[used..];
    }
}

fn pwg_packbits_encode_rgb24(width: usize, height: usize, pixels_rgba8: &[u8], out: &mut Vec<u8>) {
    if width == 0 || height == 0 {
        return;
    }
    let row_rgb_len = width.saturating_mul(3);
    let row_rgba_len = width.saturating_mul(4);
    let mut prev_row: Vec<u8> = Vec::with_capacity(row_rgb_len);
    let mut cur_row: Vec<u8> = Vec::with_capacity(row_rgb_len);
    let mut repeat_count: usize = 0;

    for row_idx in 0..height {
        cur_row.clear();
        let src_start = row_idx.saturating_mul(row_rgba_len);
        let src_end = src_start.saturating_add(row_rgba_len);
        if let Some(src_row) = pixels_rgba8.get(src_start..src_end) {
            for px in src_row.as_chunks::<4>().0 {
                cur_row.push(px[0]);
                cur_row.push(px[1]);
                cur_row.push(px[2]);
            }
        } else {
            cur_row.resize(row_rgb_len, 255);
        }

        if repeat_count > 0 && repeat_count < PWG_MAX_REPEAT_ROWS && prev_row == cur_row {
            repeat_count += 1;
        } else {
            flush_pwg_packbits_row(&prev_row, repeat_count, out);
            std::mem::swap(&mut prev_row, &mut cur_row);
            repeat_count = 1;
        }
    }
    flush_pwg_packbits_row(&prev_row, repeat_count, out);
}

/// Encodes rasterized pages into a self-contained multi-page baseline `RGB24` `TIFF` suitable for
/// direct per-job printing through `.NET` `System.Drawing.Printing.PrintDocument` on `Windows`.
fn encode_raster_tiff(pages: &[PrintPageRaster]) -> Result<Vec<u8>, ViewerError> {
    if pages.is_empty() {
        return Err(ViewerError::InvalidState(
            "cannot encode empty Windows print job".to_owned(),
        ));
    }

    const NUM_TAGS: u16 = 13;
    const IFD_BYTES: usize = 2 + (NUM_TAGS as usize) * 12 + 4;
    const AUX_BYTES: usize = 6 + 8 + 8; // BitsPerSample (3 x u16) + XResolution + YResolution

    let mut out = Vec::with_capacity(8 + pages.len() * (IFD_BYTES + AUX_BYTES + 1024));
    // Little-endian TIFF 6.0 header (`II`, magic 42, first IFD offset patched below).
    out.extend_from_slice(b"II");
    out.extend_from_slice(&42_u16.to_le_bytes());
    let mut prev_ifd_ptr_pos = out.len();
    out.extend_from_slice(&0_u32.to_le_bytes());

    let total_pages_u16 = u16::try_from(pages.len()).unwrap_or(u16::MAX);

    let push_tag = |buf: &mut Vec<u8>, tag: u16, field_type: u16, count: u32, value_or_off: u32| {
        buf.extend_from_slice(&tag.to_le_bytes());
        buf.extend_from_slice(&field_type.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf.extend_from_slice(&value_or_off.to_le_bytes());
    };

    for (idx, page) in pages.iter().enumerate() {
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        let ifd_offset = u32::try_from(out.len())
            .map_err(|_| ViewerError::Platform("Windows print TIFF exceeded 4 GiB".to_owned()))?;
        out[prev_ifd_ptr_pos..prev_ifd_ptr_pos + 4].copy_from_slice(&ifd_offset.to_le_bytes());

        let width = page.width.max(1);
        let height = page.height.max(1);
        let rgb_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|px| px.checked_mul(3))
            .ok_or_else(|| ViewerError::Platform("print page dimensions overflowed".to_owned()))?;
        let rgb_len_u32 = u32::try_from(rgb_len)
            .map_err(|_| ViewerError::Platform("print page raster exceeded 4 GiB".to_owned()))?;

        let aux_base = ifd_offset
            .checked_add(IFD_BYTES as u32)
            .ok_or_else(|| ViewerError::Platform("Windows print TIFF exceeded 4 GiB".to_owned()))?;
        let bps_offset = aux_base;
        let xres_offset = aux_base + 6;
        let yres_offset = aux_base + 14;
        let pixel_offset = aux_base
            .checked_add(AUX_BYTES as u32)
            .ok_or_else(|| ViewerError::Platform("Windows print TIFF exceeded 4 GiB".to_owned()))?;
        let _end_check = pixel_offset
            .checked_add(rgb_len_u32)
            .ok_or_else(|| ViewerError::Platform("Windows print TIFF exceeded 4 GiB".to_owned()))?;

        let page_num_u16 = u16::try_from(idx).unwrap_or(u16::MAX);
        let page_num_packed = u32::from(page_num_u16) | (u32::from(total_pages_u16) << 16);

        out.extend_from_slice(&NUM_TAGS.to_le_bytes());
        push_tag(&mut out, 256, 4, 1, width); // ImageWidth
        push_tag(&mut out, 257, 4, 1, height); // ImageLength
        push_tag(&mut out, 258, 3, 3, bps_offset); // BitsPerSample = [8, 8, 8]
        push_tag(&mut out, 259, 3, 1, 1); // Compression = Uncompressed
        push_tag(&mut out, 262, 3, 1, 2); // PhotometricInterpretation = RGB
        push_tag(&mut out, 273, 4, 1, pixel_offset); // StripOffsets
        push_tag(&mut out, 277, 3, 1, 3); // SamplesPerPixel = 3
        push_tag(&mut out, 278, 4, 1, height); // RowsPerStrip
        push_tag(&mut out, 279, 4, 1, rgb_len_u32); // StripByteCounts
        push_tag(&mut out, 282, 5, 1, xres_offset); // XResolution
        push_tag(&mut out, 283, 5, 1, yres_offset); // YResolution
        push_tag(&mut out, 296, 3, 1, 2); // ResolutionUnit = Inch
        push_tag(&mut out, 297, 3, 2, page_num_packed); // PageNumber

        prev_ifd_ptr_pos = out.len();
        out.extend_from_slice(&0_u32.to_le_bytes()); // Next IFD offset (patched on next page)

        // Auxiliary tag values: BitsPerSample, XResolution, YResolution.
        for bits in [8_u16, 8, 8] {
            out.extend_from_slice(&bits.to_le_bytes());
        }
        let dpi_milli = (f64::from(page.dpi.clamp(72.0, 2400.0)) * 1000.0).round() as u32;
        for _ in 0..2 {
            out.extend_from_slice(&dpi_milli.to_le_bytes());
            out.extend_from_slice(&1000_u32.to_le_bytes());
        }

        // Unpacked RGB24 pixels.
        let start = out.len();
        out.reserve(rgb_len);
        for px in page.pixels_rgba8.as_chunks::<4>().0 {
            if out.len() - start >= rgb_len {
                break;
            }
            out.push(px[0]);
            out.push(px[1]);
            out.push(px[2]);
        }
        let written = out.len() - start;
        if written < rgb_len {
            out.resize(start + rgb_len, 255);
        }
    }

    Ok(out)
}

fn default_private_spool_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(unix)]
    let base = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    #[cfg(not(any(unix, target_os = "windows")))]
    let base = std::env::temp_dir();

    base.join(format!("rupdf-print-spool-{}", std::process::id()))
}

fn prepare_private_spool_dir(dir: &Path, restrict_permissions: bool) -> Result<(), ViewerError> {
    if let Ok(meta) = fs::symlink_metadata(dir) {
        if meta.file_type().is_symlink() {
            return Err(ViewerError::Platform(
                "refusing to write print spool into symlinked directory".to_owned(),
            ));
        }
        if !meta.is_dir() {
            return Err(ViewerError::Platform(
                "print spool path exists and is not a directory".to_owned(),
            ));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        if !dir.exists() {
            fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
        }
        if restrict_permissions {
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = restrict_permissions;
        fs::create_dir_all(dir)?;
    }
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return Err(ViewerError::Platform(
            "print spool directory verification failed".to_owned(),
        ));
    }
    Ok(())
}

fn write_spool_file_exclusive(path: &Path, bytes: &[u8]) -> Result<(), ViewerError> {
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(path)?;
    file.write_all(bytes)?;
    file.flush()?;
    Ok(())
}

/// Summary returned upon completing [`execute_print_job`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrintJobSummary {
    /// Spooler-assigned job identifier.
    pub job_id: String,
    /// Human-readable job title.
    pub job_name: String,
    /// Total rendered page impressions submitted (pages * copies).
    pub pages_printed: usize,
    /// Number of copies requested.
    pub copies: u16,
    /// Effective duplex setting.
    pub duplex: PrintDuplex,
    /// Total bytes accepted by the spooler.
    pub bytes_spooled: usize,
}

/// Pluggable thread-safe backend that receives rasterized print pages (`E-64`).
pub trait PrintSpooler: Send + Sync {
    /// Starts a new print job and returns its spooler job identifier.
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError`] if the spooler cannot initialize the job.
    fn begin_job(&self, config: &PrintJobConfig, total_pages: usize)
    -> Result<String, ViewerError>;

    /// Submits one rasterized page to `job_id`, returning the number of spooled bytes written.
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError`] if the job is unknown or spooling fails.
    fn submit_page(&self, job_id: &str, page: &PrintPageRaster) -> Result<usize, ViewerError>;

    /// Completes `job_id` and returns the total spooled byte count.
    ///
    /// # Errors
    ///
    /// Returns [`ViewerError`] if finalizing or flushing the job fails.
    fn finish_job(&self, job_id: &str) -> Result<usize, ViewerError>;

    /// Aborts an in-flight print job (for example after cooperative cancellation).
    fn cancel_job(&self, job_id: &str);
}

/// One job recorded inside [`MemorySpooler`] for headless testing and inspection.
#[derive(Debug, Clone)]
pub struct RecordedPrintJob {
    /// Assigned job identifier.
    pub job_id: String,
    /// Job configuration passed to [`PrintSpooler::begin_job`].
    pub config: PrintJobConfig,
    /// Every rasterized page submitted to this job in submission order.
    pub pages: Vec<PrintPageRaster>,
    /// Whether [`PrintSpooler::finish_job`] completed cleanly.
    pub finished: bool,
    /// Whether [`PrintSpooler::cancel_job`] was called.
    pub cancelled: bool,
    /// Total raster bytes received.
    pub total_bytes: usize,
}

/// Headless in-memory [`PrintSpooler`] recording every rendered page for automated tests.
#[derive(Debug, Default)]
pub struct MemorySpooler {
    next_id: AtomicU64,
    jobs: Mutex<Vec<RecordedPrintJob>>,
}

impl MemorySpooler {
    /// Creates an empty in-memory print spooler.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns a snapshot of every recorded print job.
    #[must_use]
    pub fn jobs(&self) -> Vec<RecordedPrintJob> {
        self.jobs
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Returns the total number of pages recorded across all jobs.
    #[must_use]
    pub fn total_pages(&self) -> usize {
        self.jobs
            .lock()
            .map_or(0, |guard| guard.iter().map(|j| j.pages.len()).sum())
    }

    /// Clears all recorded jobs.
    pub fn clear(&self) {
        if let Ok(mut guard) = self.jobs.lock() {
            guard.clear();
        }
    }
}

impl PrintSpooler for MemorySpooler {
    fn begin_job(
        &self,
        config: &PrintJobConfig,
        _total_pages: usize,
    ) -> Result<String, ViewerError> {
        let id = format!(
            "mem-job-{}",
            self.next_id.fetch_add(1, Ordering::Relaxed) + 1
        );
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| ViewerError::InvalidState("memory spooler lock poisoned".to_owned()))?;
        guard.push(RecordedPrintJob {
            job_id: id.clone(),
            config: config.clone(),
            pages: Vec::new(),
            finished: false,
            cancelled: false,
            total_bytes: 0,
        });
        Ok(id)
    }

    fn submit_page(&self, job_id: &str, page: &PrintPageRaster) -> Result<usize, ViewerError> {
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| ViewerError::InvalidState("memory spooler lock poisoned".to_owned()))?;
        let job = guard
            .iter_mut()
            .find(|j| j.job_id == job_id)
            .ok_or_else(|| ViewerError::InvalidState(format!("unknown print job `{job_id}`")))?;
        let bytes = page.pixels_rgba8.len();
        job.total_bytes = job.total_bytes.saturating_add(bytes);
        job.pages.push(page.clone());
        Ok(bytes)
    }

    fn finish_job(&self, job_id: &str) -> Result<usize, ViewerError> {
        let mut guard = self
            .jobs
            .lock()
            .map_err(|_| ViewerError::InvalidState("memory spooler lock poisoned".to_owned()))?;
        let job = guard
            .iter_mut()
            .find(|j| j.job_id == job_id)
            .ok_or_else(|| ViewerError::InvalidState(format!("unknown print job `{job_id}`")))?;
        job.finished = true;
        Ok(job.total_bytes)
    }

    fn cancel_job(&self, job_id: &str) {
        if let Ok(mut guard) = self.jobs.lock()
            && let Some(job) = guard.iter_mut().find(|j| j.job_id == job_id)
        {
            job.cancelled = true;
        }
    }
}

#[derive(Debug, Clone)]
struct SpoolJobBuffer {
    config: PrintJobConfig,
    pwg_bytes: Vec<u8>,
    win_pages: Vec<PrintPageRaster>,
}

type CompletedSpoolJob = (String, Vec<u8>, Option<PathBuf>);

/// Non-blocking OS print spooler preparing PWG Raster (`RaS2`) or `Windows` multi-page `TIFF`
/// spool files and dispatching them to the system print queue (`lp`/`lpr` on Unix, per-job `.NET`
/// `System.Drawing.Printing.PrintDocument` on `Windows`).
#[derive(Debug)]
pub struct SystemCommandSpooler {
    next_id: AtomicU64,
    spool_dir: Option<PathBuf>,
    dispatch_to_os: bool,
    command_override: Option<String>,
    in_flight: Mutex<HashMap<String, SpoolJobBuffer>>,
    last_completed: Mutex<Option<CompletedSpoolJob>>,
}

impl Default for SystemCommandSpooler {
    fn default() -> Self {
        Self::system_default()
    }
}

impl SystemCommandSpooler {
    /// Creates a spooler that prepares PWG Raster spool bytes in memory (no filesystem writes or
    /// OS print submission). Intended for headless staging and unit tests.
    #[must_use]
    pub fn in_memory_staging() -> Self {
        Self {
            next_id: AtomicU64::new(0),
            spool_dir: None,
            dispatch_to_os: false,
            command_override: None,
            in_flight: Mutex::new(HashMap::new()),
            last_completed: Mutex::new(None),
        }
    }

    /// Creates a spooler that writes finished PWG Raster spool files into `spool_dir` without
    /// invoking an OS print command.
    #[must_use]
    pub fn with_spool_dir(spool_dir: impl Into<PathBuf>) -> Self {
        Self {
            next_id: AtomicU64::new(0),
            spool_dir: Some(spool_dir.into()),
            dispatch_to_os: false,
            command_override: None,
            in_flight: Mutex::new(HashMap::new()),
            last_completed: Mutex::new(None),
        }
    }

    /// Creates a real OS print spooler that writes a unique spool file under a private
    /// per-user/per-process directory and submits it to the platform print queue (`lp`/`lpr` on
    /// Unix, per-job `.NET` `System.Drawing.Printing.PrintDocument` on `Windows`), removing the
    /// temporary file immediately after synchronous submission.
    #[must_use]
    pub fn system_default() -> Self {
        Self {
            next_id: AtomicU64::new(0),
            spool_dir: Some(default_private_spool_dir()),
            dispatch_to_os: true,
            command_override: None,
            in_flight: Mutex::new(HashMap::new()),
            last_completed: Mutex::new(None),
        }
    }

    /// Creates an OS-dispatching spooler writing into `spool_dir` and invoking `command` with
    /// [`Self::build_cups_args`] (useful for custom print commands and deterministic error tests).
    #[must_use]
    pub fn with_os_command(spool_dir: impl Into<PathBuf>, command: impl Into<String>) -> Self {
        Self {
            next_id: AtomicU64::new(0),
            spool_dir: Some(spool_dir.into()),
            dispatch_to_os: true,
            command_override: Some(command.into()),
            in_flight: Mutex::new(HashMap::new()),
            last_completed: Mutex::new(None),
        }
    }

    /// Returns the raw PWG Raster bytes produced by the most recently finished job, if any.
    #[must_use]
    pub fn last_spooled_bytes(&self) -> Option<Vec<u8>> {
        self.last_completed
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().map(|(_, bytes, _)| bytes.clone()))
    }

    /// Returns the written spool file path of the most recently finished job, if a spool directory
    /// was configured.
    #[must_use]
    pub fn last_spool_path(&self) -> Option<PathBuf> {
        self.last_completed
            .lock()
            .ok()
            .and_then(|guard| guard.as_ref().and_then(|(_, _, path)| path.clone()))
    }

    /// Builds sanitized `CUPS` `lp` command arguments for dispatching a staged PWG/PDF spool file
    /// to an OS print queue, forwarding printer name, job title, duplex, orientation, fit-to-page
    /// scaling, and color mode options.
    #[must_use]
    pub fn build_cups_args(config: &PrintJobConfig, spool_path: &Path) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(printer) = &config.printer_name
            && !printer.trim().is_empty()
        {
            args.push("-d".to_owned());
            args.push(printer.trim().to_owned());
        }
        args.push("-t".to_owned());
        args.push(config.job_name.clone());
        // The spool stream already contains every requested copy in collation order, so always
        // request 1 copy from CUPS to avoid multiplying by `copies` a second time.
        args.push("-n".to_owned());
        args.push("1".to_owned());
        push_cups_job_options(
            &mut args,
            config.duplex,
            config.orientation,
            config.scaling,
            config.color_mode,
        );
        args.push("-o".to_owned());
        args.push("document-format=image/pwg-raster".to_owned());
        args.push("--".to_owned());
        args.push(spool_path.display().to_string());
        args
    }

    /// Builds sanitized BSD `lpr` command arguments for dispatching a staged PWG spool file when
    /// `lp` is unavailable, preserving printer, title, duplex, orientation, scaling, and color.
    #[must_use]
    pub fn build_lpr_args(config: &PrintJobConfig, spool_path: &Path) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(printer) = &config.printer_name
            && !printer.trim().is_empty()
        {
            args.push("-P".to_owned());
            args.push(printer.trim().to_owned());
        }
        args.push("-T".to_owned());
        args.push(config.job_name.clone());
        args.push("-#".to_owned());
        args.push("1".to_owned());
        push_cups_job_options(
            &mut args,
            config.duplex,
            config.orientation,
            config.scaling,
            config.color_mode,
        );
        args.push("-o".to_owned());
        args.push("document-format=image/pwg-raster".to_owned());
        args.push("--".to_owned());
        args.push(spool_path.display().to_string());
        args
    }

    /// Builds sanitized `CUPS` `lp` command arguments directly from [`PrintOptions`] for
    /// submitting a source document where the spooler applies page ranges and copy counts.
    #[must_use]
    pub fn build_lp_options_args(
        options: &PrintOptions,
        job_name: &str,
        doc_path: &Path,
    ) -> Vec<String> {
        let mut args = Vec::new();
        if let Some(printer) = &options.printer_name
            && !printer.trim().is_empty()
        {
            args.push("-d".to_owned());
            args.push(printer.trim().to_owned());
        }
        args.push("-t".to_owned());
        args.push(job_name.to_owned());
        args.push("-n".to_owned());
        args.push(options.copies.max(1).to_string());
        if let Some(range) = options.page_range.as_deref().map(str::trim)
            && !range.is_empty()
            && !range.eq_ignore_ascii_case("all")
        {
            args.push("-P".to_owned());
            args.push(range.to_owned());
        }
        let scaling = if options.fit_to_page {
            PrintScalingMode::Fit
        } else {
            PrintScalingMode::ActualSize
        };
        push_cups_job_options(
            &mut args,
            options.duplex,
            options.orientation,
            scaling,
            options.color_mode,
        );
        args.push("--".to_owned());
        args.push(doc_path.display().to_string());
        args
    }

    /// Builds sanitized Windows `PowerShell` print dispatch arguments and environment variables.
    ///
    /// Uses a per-job `.NET` `System.Drawing.Printing.PrintDocument` / `PrinterSettings` script so
    /// printer selection, copies, collation, duplex (`Simplex`/`Vertical`/`Horizontal`), color,
    /// orientation, and scaling apply strictly to this print job without mutating OS printer
    /// defaults. All user-supplied values are passed strictly via `RUPDF_PRINT_*` environment
    /// variables so no shell interpolation or command injection is possible.
    #[must_use]
    pub fn build_windows_print_command(
        config: &PrintJobConfig,
        spool_path: &Path,
    ) -> (Vec<String>, Vec<(String, String)>) {
        let duplex_mode = match config.duplex {
            PrintDuplex::Simplex => "Simplex",
            PrintDuplex::LongEdge => "Vertical",
            PrintDuplex::ShortEdge => "Horizontal",
        };
        let orientation = match config.orientation {
            PrintOrientation::Auto => "Auto",
            PrintOrientation::Portrait => "Portrait",
            PrintOrientation::Landscape => "Landscape",
        };
        let fit_to_page = matches!(
            config.scaling,
            PrintScalingMode::Fit | PrintScalingMode::ShrinkToFit
        );
        let color_bool = config.color_mode == PrintColorMode::Color;
        let collate_bool = config.collation == CollationMode::Collated;

        let mut env_vars = vec![
            (
                "RUPDF_PRINT_FILE".to_owned(),
                spool_path.display().to_string(),
            ),
            ("RUPDF_PRINT_JOB_NAME".to_owned(), config.job_name.clone()),
            (
                "RUPDF_PRINT_COPIES".to_owned(),
                config.copies.clamp(1, i16::MAX as u16).to_string(),
            ),
            (
                "RUPDF_PRINT_COLLATE".to_owned(),
                if collate_bool { "true" } else { "false" }.to_owned(),
            ),
            ("RUPDF_PRINT_DUPLEX".to_owned(), duplex_mode.to_owned()),
            ("RUPDF_PRINT_ORIENTATION".to_owned(), orientation.to_owned()),
            (
                "RUPDF_PRINT_FIT".to_owned(),
                if fit_to_page { "1" } else { "0" }.to_owned(),
            ),
            (
                "RUPDF_PRINT_COLOR".to_owned(),
                if color_bool { "true" } else { "false" }.to_owned(),
            ),
        ];
        if let Some(pages) = PrintOptions::format_page_range(&config.page_range) {
            env_vars.push(("RUPDF_PRINT_PAGES".to_owned(), pages));
        }
        if let Some(printer) = &config.printer_name
            && !printer.trim().is_empty()
        {
            env_vars.push(("RUPDF_PRINT_PRINTER".to_owned(), printer.trim().to_owned()));
        }

        let script = "\
Add-Type -AssemblyName System.Drawing; \
$img = [System.Drawing.Image]::FromFile($env:RUPDF_PRINT_FILE); \
$doc = New-Object System.Drawing.Printing.PrintDocument; \
try { \
$doc.DocumentName = $env:RUPDF_PRINT_JOB_NAME; \
$doc.PrintController = New-Object System.Drawing.Printing.StandardPrintController; \
if (-not [string]::IsNullOrWhiteSpace($env:RUPDF_PRINT_PRINTER)) { \
$doc.PrinterSettings.PrinterName = $env:RUPDF_PRINT_PRINTER \
}; \
$doc.PrinterSettings.Copies = [int16][int]$env:RUPDF_PRINT_COPIES; \
$doc.PrinterSettings.Collate = [System.Convert]::ToBoolean($env:RUPDF_PRINT_COLLATE); \
if ($doc.PrinterSettings.CanDuplex) { \
$doc.PrinterSettings.Duplex = [System.Drawing.Printing.Duplex]::$env:RUPDF_PRINT_DUPLEX \
}; \
$doc.DefaultPageSettings.Color = [System.Convert]::ToBoolean($env:RUPDF_PRINT_COLOR); \
if ($env:RUPDF_PRINT_ORIENTATION -eq 'Landscape') { \
$doc.DefaultPageSettings.Landscape = $true \
} elseif ($env:RUPDF_PRINT_ORIENTATION -eq 'Portrait') { \
$doc.DefaultPageSettings.Landscape = $false \
}; \
$dim = [System.Drawing.Imaging.FrameDimension]::Page; \
$total = $img.GetFrameCount($dim); \
$state = @{ Index = 0 }; \
$doc.add_BeginPrint({ $state.Index = 0 }); \
$doc.add_QueryPageSettings({ \
param($sender, $qe); \
if ($env:RUPDF_PRINT_ORIENTATION -eq 'Auto') { \
$img.SelectActiveFrame($dim, $state.Index); \
$qe.PageSettings.Landscape = ($img.Width -gt $img.Height) \
} \
}); \
$doc.add_PrintPage({ \
param($sender, $pe); \
$img.SelectActiveFrame($dim, $state.Index); \
$bounds = $pe.PageBounds; \
if ($env:RUPDF_PRINT_FIT -eq '1') { \
$sx = $bounds.Width / [double][Math]::Max(1, $img.Width); \
$sy = $bounds.Height / [double][Math]::Max(1, $img.Height); \
$s = [Math]::Min($sx, $sy); \
$dw = [int][Math]::Round($img.Width * $s); \
$dh = [int][Math]::Round($img.Height * $s); \
$dx = $bounds.Left + [int][Math]::Floor(($bounds.Width - $dw) / 2); \
$dy = $bounds.Top + [int][Math]::Floor(($bounds.Height - $dh) / 2); \
$pe.Graphics.DrawImage($img, $dx, $dy, $dw, $dh) \
} else { \
$rx = if ($img.HorizontalResolution -gt 0) { $img.HorizontalResolution } else { 96.0 }; \
$ry = if ($img.VerticalResolution -gt 0) { $img.VerticalResolution } else { 96.0 }; \
$dw = [int][Math]::Round(($img.Width / $rx) * 100.0); \
$dh = [int][Math]::Round(($img.Height / $ry) * 100.0); \
$pe.Graphics.DrawImage($img, $bounds.Left, $bounds.Top, $dw, $dh) \
}; \
$state.Index++; \
$pe.HasMorePages = ($state.Index -lt $total) \
}); \
$doc.Print() \
} finally { \
$doc.Dispose(); \
$img.Dispose() \
}"
        .to_owned();

        let args = vec![
            "-NoProfile".to_owned(),
            "-NonInteractive".to_owned(),
            "-Command".to_owned(),
            script,
        ];
        (args, env_vars)
    }
}

fn push_cups_job_options(
    args: &mut Vec<String>,
    duplex: PrintDuplex,
    orientation: PrintOrientation,
    scaling: PrintScalingMode,
    color_mode: PrintColorMode,
) {
    let sides = match duplex {
        PrintDuplex::Simplex => "one-sided",
        PrintDuplex::LongEdge => "two-sided-long-edge",
        PrintDuplex::ShortEdge => "two-sided-short-edge",
    };
    args.push("-o".to_owned());
    args.push(format!("sides={sides}"));
    match orientation {
        PrintOrientation::Auto => {}
        PrintOrientation::Portrait => {
            args.push("-o".to_owned());
            args.push("orientation-requested=3".to_owned());
        }
        PrintOrientation::Landscape => {
            args.push("-o".to_owned());
            args.push("orientation-requested=4".to_owned());
        }
    }
    match scaling {
        PrintScalingMode::Fit | PrintScalingMode::ShrinkToFit => {
            args.push("-o".to_owned());
            args.push("fit-to-page".to_owned());
        }
        PrintScalingMode::ActualSize => {
            args.push("-o".to_owned());
            args.push("print-scaling=none".to_owned());
        }
        PrintScalingMode::CustomPercent(_) => {}
    }
    if color_mode == PrintColorMode::Grayscale {
        args.push("-o".to_owned());
        args.push("ColorModel=Gray".to_owned());
    }
}

impl SystemCommandSpooler {
    fn uses_windows_tiff_spool(&self) -> bool {
        cfg!(target_os = "windows") && self.dispatch_to_os && self.command_override.is_none()
    }
}

impl PrintSpooler for SystemCommandSpooler {
    fn begin_job(
        &self,
        config: &PrintJobConfig,
        _total_pages: usize,
    ) -> Result<String, ViewerError> {
        let id = format!(
            "sys-job-{}",
            self.next_id.fetch_add(1, Ordering::Relaxed) + 1
        );
        let mut pwg_bytes = Vec::with_capacity(PWG_SYNC_WORD.len());
        pwg_bytes.extend_from_slice(PWG_SYNC_WORD);
        let mut guard = self
            .in_flight
            .lock()
            .map_err(|_| ViewerError::InvalidState("system spooler lock poisoned".to_owned()))?;
        guard.insert(
            id.clone(),
            SpoolJobBuffer {
                config: config.clone(),
                pwg_bytes,
                win_pages: Vec::new(),
            },
        );
        Ok(id)
    }

    fn submit_page(&self, job_id: &str, page: &PrintPageRaster) -> Result<usize, ViewerError> {
        let emit_tiff = self.uses_windows_tiff_spool();
        let mut guard = self
            .in_flight
            .lock()
            .map_err(|_| ViewerError::InvalidState("system spooler lock poisoned".to_owned()))?;
        let job = guard
            .get_mut(job_id)
            .ok_or_else(|| ViewerError::InvalidState(format!("unknown print job `{job_id}`")))?;
        if emit_tiff {
            // `PrintDocument` applies `PrinterSettings.Copies` and `Collate` natively per job, so
            // only record the first copy's raster frames to avoid multiplying copies twice.
            let len = page.pixels_rgba8.len();
            if page.copy_index == 0 || job.win_pages.is_empty() {
                job.win_pages.push(page.clone());
            }
            return Ok(len);
        }
        let encoded = page.encode_pwg_page(job.config.duplex);
        let len = encoded.len();
        job.pwg_bytes.extend_from_slice(&encoded);
        Ok(len)
    }

    fn finish_job(&self, job_id: &str) -> Result<usize, ViewerError> {
        let emit_tiff = self.uses_windows_tiff_spool();
        let job = {
            let mut guard = self.in_flight.lock().map_err(|_| {
                ViewerError::InvalidState("system spooler lock poisoned".to_owned())
            })?;
            guard
                .remove(job_id)
                .ok_or_else(|| ViewerError::InvalidState(format!("unknown print job `{job_id}`")))?
        };
        let spool_bytes = if emit_tiff {
            encode_raster_tiff(&job.win_pages)?
        } else {
            job.pwg_bytes
        };
        let ext = if emit_tiff { "tif" } else { "pwg" };
        let total = spool_bytes.len();
        let written_path = if let Some(dir) = &self.spool_dir {
            prepare_private_spool_dir(dir, self.dispatch_to_os)?;
            let seq = SPOOL_FILE_SEQ.fetch_add(1, Ordering::Relaxed);
            let filename = if self.dispatch_to_os {
                let nanos = SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map_or(0, |d| d.as_nanos());
                format!("rupdf-{}-{nanos}-{seq}-{job_id}.{ext}", std::process::id())
            } else {
                format!("{job_id}.{ext}")
            };
            let path = dir.join(filename);
            write_spool_file_exclusive(&path, &spool_bytes)?;
            if self.dispatch_to_os {
                let dispatch_res =
                    dispatch_spool_file(&job.config, &path, self.command_override.as_deref());
                let _ = fs::remove_file(&path);
                dispatch_res?;
                None
            } else {
                Some(path)
            }
        } else {
            if self.dispatch_to_os {
                return Err(ViewerError::Platform(
                    "print spool directory is not configured".to_owned(),
                ));
            }
            None
        };
        if let Ok(mut done) = self.last_completed.lock() {
            *done = Some((job_id.to_owned(), spool_bytes, written_path));
        }
        Ok(total)
    }

    fn cancel_job(&self, job_id: &str) {
        if let Ok(mut guard) = self.in_flight.lock() {
            guard.remove(job_id);
        }
    }
}

fn dispatch_spool_file(
    config: &PrintJobConfig,
    spool_path: &Path,
    command_override: Option<&str>,
) -> Result<(), ViewerError> {
    if let Some(program) = command_override {
        let args = SystemCommandSpooler::build_cups_args(config, spool_path);
        let output = Command::new(program).args(&args).output().map_err(|err| {
            ViewerError::Platform(format!("print command `{program}` unavailable: {err}"))
        })?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                format!("exit status {}", output.status)
            } else {
                stderr
            };
            return Err(ViewerError::Platform(format!(
                "print command `{program}` failed: {detail}"
            )));
        }
        return Ok(());
    }

    #[cfg(unix)]
    {
        let args = SystemCommandSpooler::build_cups_args(config, spool_path);
        match Command::new("lp").args(&args).output() {
            Ok(output) if output.status.success() => Ok(()),
            Ok(output) => {
                let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                let detail = if stderr.is_empty() {
                    format!("exit status {}", output.status)
                } else {
                    stderr
                };
                Err(ViewerError::Platform(format!(
                    "lp could not submit print job: {detail}"
                )))
            }
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                let lpr_args = SystemCommandSpooler::build_lpr_args(config, spool_path);
                let output = Command::new("lpr").args(&lpr_args).output().map_err(|e| {
                    ViewerError::Platform(format!(
                        "no OS print spooler available (`lp` and `lpr` not found): {e}"
                    ))
                })?;
                if output.status.success() {
                    Ok(())
                } else {
                    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
                    let detail = if stderr.is_empty() {
                        format!("exit status {}", output.status)
                    } else {
                        stderr
                    };
                    Err(ViewerError::Platform(format!(
                        "lpr could not submit print job: {detail}"
                    )))
                }
            }
            Err(err) => Err(ViewerError::Platform(format!(
                "failed to start `lp` print spooler: {err}"
            ))),
        }
    }

    #[cfg(target_os = "windows")]
    {
        let (ps_args, env_vars) =
            SystemCommandSpooler::build_windows_print_command(config, spool_path);
        let mut cmd = Command::new("powershell");
        cmd.args(&ps_args);
        for (key, val) in env_vars {
            cmd.env(key, val);
        }
        let output = cmd.output().map_err(|err| {
            ViewerError::Platform(format!("Windows print spooler unavailable: {err}"))
        })?;
        if output.status.success() {
            Ok(())
        } else {
            let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            let detail = if stderr.is_empty() {
                format!("exit status {}", output.status)
            } else {
                stderr
            };
            Err(ViewerError::Platform(format!(
                "Windows print submission failed: {detail}"
            )))
        }
    }

    #[cfg(not(any(unix, target_os = "windows")))]
    {
        let _ = (config, spool_path);
        Err(ViewerError::Platform(
            "no OS print spooler available on this platform".to_owned(),
        ))
    }
}

/// Renders selected pages of `doc` according to `config` and streams them into `spooler`,
/// honoring cooperative cancellation via `cancel`.
///
/// # Errors
///
/// Returns [`ViewerError`] if `config` is invalid, rendering fails, `cancel` is triggered, or the
/// spooler rejects the job.
pub fn execute_print_job(
    doc: &Document,
    config: &PrintJobConfig,
    spooler: &dyn PrintSpooler,
    cancel: &CancelToken,
) -> Result<PrintJobSummary, ViewerError> {
    cancel.check()?;
    if !config.dpi.is_finite() || config.dpi <= 0.0 {
        return Err(ViewerError::InvalidState(
            "print DPI must be a positive finite value".to_owned(),
        ));
    }
    if config.copies == 0 {
        return Err(ViewerError::InvalidState(
            "print copy count must be at least 1".to_owned(),
        ));
    }
    let pages = config.page_range.resolve(doc.page_count())?;
    let total_impressions = pages.len().saturating_mul(usize::from(config.copies));
    let job_id = spooler.begin_job(config, total_impressions)?;

    // Build impression schedule respecting collation mode.
    let mut schedule: Vec<(usize, u16)> = Vec::with_capacity(total_impressions);
    match config.collation {
        CollationMode::Collated => {
            for copy_idx in 0..config.copies {
                for &page_idx in &pages {
                    schedule.push((page_idx, copy_idx));
                }
            }
        }
        CollationMode::Uncollated => {
            for &page_idx in &pages {
                for copy_idx in 0..config.copies {
                    schedule.push((page_idx, copy_idx));
                }
            }
        }
    }

    let mut pages_printed = 0_usize;
    let mut rendered_cache: HashMap<usize, PrintPageRaster> = HashMap::new();

    for (page_idx, copy_idx) in schedule {
        if cancel.is_cancelled() {
            spooler.cancel_job(&job_id);
            return Err(ViewerError::Cancelled);
        }
        let base_raster = if let Some(cached) = rendered_cache.get(&page_idx) {
            cached.clone()
        } else {
            let raster = match render_print_page(doc, page_idx, config, cancel) {
                Ok(r) => r,
                Err(err) => {
                    spooler.cancel_job(&job_id);
                    return Err(err);
                }
            };
            rendered_cache.insert(page_idx, raster.clone());
            raster
        };
        let mut impression = base_raster;
        impression.copy_index = copy_idx;
        if let Err(err) = spooler.submit_page(&job_id, &impression) {
            spooler.cancel_job(&job_id);
            return Err(err);
        }
        pages_printed += 1;
    }

    let bytes_spooled = spooler.finish_job(&job_id)?;
    Ok(PrintJobSummary {
        job_id,
        job_name: config.job_name.clone(),
        pages_printed,
        copies: config.copies,
        duplex: config.duplex,
        bytes_spooled,
    })
}

fn render_print_page(
    doc: &Document,
    page_index: usize,
    config: &PrintJobConfig,
    cancel: &CancelToken,
) -> Result<PrintPageRaster, ViewerError> {
    let page = doc.page(page_index)?;
    let bounds = page.bounds();
    let page_w = bounds.width().max(1.0);
    let page_h = bounds.height().max(1.0);

    let natural_landscape = page_w > page_h;
    let landscape = match config.orientation {
        PrintOrientation::Auto => natural_landscape,
        PrintOrientation::Portrait => false,
        PrintOrientation::Landscape => true,
    };
    let rotate_90 = (landscape && page_h > page_w) || (!landscape && page_w > page_h);
    let (oriented_w, oriented_h) = if rotate_90 {
        (page_h, page_w)
    } else {
        (page_w, page_h)
    };

    let (sheet_w, sheet_h) = if landscape {
        (
            config.media_width_pt.max(config.media_height_pt).max(1.0),
            config.media_width_pt.min(config.media_height_pt).max(1.0),
        )
    } else {
        (
            config.media_width_pt.min(config.media_height_pt).max(1.0),
            config.media_width_pt.max(config.media_height_pt).max(1.0),
        )
    };

    let scale_factor = match config.scaling {
        PrintScalingMode::Fit => (sheet_w / oriented_w).min(sheet_h / oriented_h),
        PrintScalingMode::ShrinkToFit => (sheet_w / oriented_w).min(sheet_h / oriented_h).min(1.0),
        PrintScalingMode::ActualSize => 1.0,
        PrintScalingMode::CustomPercent(pct) => {
            if pct.is_finite() && pct > 0.0 {
                (pct / 100.0).clamp(0.05, 10.0)
            } else {
                1.0
            }
        }
    };

    let effective_dpi = (config.dpi * scale_factor).clamp(18.0, 1200.0);
    let px_scale = effective_dpi / 72.0;
    let base = Matrix::scale(px_scale, px_scale);
    let transform = if rotate_90 {
        let rotated = base.concat(Matrix::rotate(90.0));
        let rect = rotated.transform_rect(bounds);
        if rect.is_valid() && !rect.is_infinite() {
            rotated.concat(Matrix::translate(-rect.x0, -rect.y0))
        } else {
            rotated
        }
    } else {
        base
    };
    let color_space = match config.color_mode {
        PrintColorMode::Color => ColorSpace::device_rgb(),
        PrintColorMode::Grayscale => ColorSpace::device_gray(),
    };

    let render_cfg = RenderConfig::for_dpi(effective_dpi)
        .with_transform(transform)
        .with_color_space(color_space)
        .with_alpha(AlphaChannel::None)
        .with_background(Background::Paper)
        .with_depth(Depth::Eight)
        .with_parts(PageParts::All)
        .with_usage(Usage::Print)
        .with_cancel(cancel.clone());

    let pixmap = page.render(&render_cfg)?;
    let pixels_rgba8 = pixmap_to_rgba8(&pixmap);

    Ok(PrintPageRaster {
        page_index,
        copy_index: 0,
        width: pixmap.width(),
        height: pixmap.height(),
        dpi: config.dpi,
        scale_factor,
        landscape,
        pixels_rgba8,
    })
}

fn pixmap_to_rgba8(pixmap: &Pixmap) -> Vec<u8> {
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let area = pixmap.area();
    let channels = pixmap.channels();
    let has_alpha = pixmap.has_alpha();
    let mut out = vec![255_u8; width.saturating_mul(height).saturating_mul(4)];
    let Samples::Eight(_) = pixmap.samples() else {
        return out;
    };
    for row_idx in 0..height {
        let y = area.y0 + row_idx as i32;
        let Some(src_row) = pixmap.row_8(y) else {
            continue;
        };
        let dst_row = &mut out[row_idx * width * 4..(row_idx + 1) * width * 4];
        for (x, dst_px) in dst_row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let base = x * channels;
            let (r, g, b, a) = match (channels, has_alpha) {
                (1, false) => {
                    let g = src_row.get(base).copied().unwrap_or(255);
                    (g, g, g, 255)
                }
                (2, true) => {
                    let g = src_row.get(base).copied().unwrap_or(255);
                    let a = src_row.get(base + 1).copied().unwrap_or(255);
                    (g, g, g, a)
                }
                (3, false) => (
                    src_row.get(base).copied().unwrap_or(255),
                    src_row.get(base + 1).copied().unwrap_or(255),
                    src_row.get(base + 2).copied().unwrap_or(255),
                    255,
                ),
                (c, true) if c >= 4 => (
                    src_row.get(base).copied().unwrap_or(255),
                    src_row.get(base + 1).copied().unwrap_or(255),
                    src_row.get(base + 2).copied().unwrap_or(255),
                    src_row.get(base + c - 1).copied().unwrap_or(255),
                ),
                _ => (
                    src_row.get(base).copied().unwrap_or(255),
                    src_row.get(base + 1).copied().unwrap_or(255),
                    src_row.get(base + 2).copied().unwrap_or(255),
                    255,
                ),
            };
            dst_px[0] = r;
            dst_px[1] = g;
            dst_px[2] = b;
            dst_px[3] = a;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use rupdf::OpenOptions;
    use rupdf_pdf::syntax::{Dict, Edit, File as PdfFile, Object};

    use super::*;

    fn sample_doc(pages: usize) -> Document {
        let mut edit = Edit::new(&PdfFile::empty());
        for idx in 0..pages {
            let mut page = Dict::new();
            page.set(
                "MediaBox",
                vec![
                    Object::Int(0),
                    Object::Int(0),
                    Object::Int(200),
                    Object::Int(300),
                ],
            );
            edit.insert_page(idx, page).expect("insert page");
        }
        Document::from_pdf_file(edit.commit(), &OpenOptions::default())
    }

    #[test]
    fn page_range_spec_parsing_and_print_execution_work() {
        let range = PrintPageRange::parse_spec("1-2, 4", 5).expect("parse range");
        assert_eq!(range.resolve(5).expect("resolve"), vec![0, 1, 3]);
        assert!(PrintPageRange::parse_spec("6", 5).is_err());

        let doc = sample_doc(3);
        let spooler = MemorySpooler::new();
        let mut cfg = PrintJobConfig::new("Unit Test Job");
        cfg.page_range = PrintPageRange::Range(vec![0, 2]);
        cfg.duplex = PrintDuplex::LongEdge;
        cfg.copies = 2;
        cfg.dpi = 72.0;

        let summary =
            execute_print_job(&doc, &cfg, &spooler, &CancelToken::new()).expect("execute print");
        assert_eq!(summary.pages_printed, 4);
        assert_eq!(summary.duplex, PrintDuplex::LongEdge);
        assert_eq!(spooler.total_pages(), 4);
        let jobs = spooler.jobs();
        assert_eq!(jobs.len(), 1);
        assert!(jobs[0].finished);
        assert!(!jobs[0].cancelled);
    }

    #[test]
    fn system_command_spooler_emits_pwg_raster_header_and_cups_args() {
        let doc = sample_doc(1);
        let spooler = SystemCommandSpooler::in_memory_staging();
        let mut cfg = PrintJobConfig::new("Report");
        cfg.printer_name = Some("OfficeLaser".to_owned());
        cfg.duplex = PrintDuplex::ShortEdge;
        cfg.dpi = 72.0;
        let summary = execute_print_job(&doc, &cfg, &spooler, &CancelToken::new()).expect("print");
        assert_eq!(summary.pages_printed, 1);

        let bytes = spooler.last_spooled_bytes().expect("pwg bytes");
        assert!(bytes.starts_with(b"RaS2PwgRaster"));
        assert!(bytes.len() > PWG_PAGE_HEADER_BYTES + 4);

        let args = SystemCommandSpooler::build_cups_args(&cfg, Path::new("job.pwg"));
        assert!(args.contains(&"OfficeLaser".to_owned()));
        assert!(args.contains(&"sides=two-sided-short-edge".to_owned()));
    }

    #[test]
    fn system_command_spooler_reports_error_when_print_command_unavailable() {
        let doc = sample_doc(1);
        let spool_dir =
            std::env::temp_dir().join(format!("rupdf-print-test-err-{}", std::process::id()));
        let spooler = SystemCommandSpooler::with_os_command(
            &spool_dir,
            "rupdf_nonexistent_print_spooler_binary_xyz",
        );
        let mut cfg = PrintJobConfig::new("Unavailable Printer Test");
        cfg.dpi = 72.0;

        let err = execute_print_job(&doc, &cfg, &spooler, &CancelToken::new())
            .expect_err("unavailable print command must fail");
        let msg = err.to_string();
        assert!(
            msg.contains("unavailable") || msg.contains("failed"),
            "unexpected print error: {msg}"
        );
        // Temporary spool file must be removed even when submission fails.
        let leftover = fs::read_dir(&spool_dir)
            .map(|iter| iter.count())
            .unwrap_or(0);
        assert_eq!(leftover, 0, "temp spool file leaked after failed dispatch");
        let _ = fs::remove_dir_all(&spool_dir);
    }

    fn decode_pwg_packbits_rgb24(data: &[u8], width: usize, height: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width * height * 3);
        let mut pos = 0;
        let mut rows_done = 0;
        while rows_done < height && pos < data.len() {
            let line_rep = usize::from(data[pos]) + 1;
            pos += 1;
            let mut row = Vec::with_capacity(width * 3);
            while row.len() < width * 3 && pos < data.len() {
                let code = data[pos];
                pos += 1;
                if code < 128 {
                    let count = usize::from(code) + 1;
                    let px = &data[pos..pos + 3];
                    pos += 3;
                    for _ in 0..count {
                        row.extend_from_slice(px);
                    }
                } else {
                    let count = 257 - usize::from(code);
                    row.extend_from_slice(&data[pos..pos + count * 3]);
                    pos += count * 3;
                }
            }
            for _ in 0..line_rep {
                out.extend_from_slice(&row);
                rows_done += 1;
            }
        }
        out
    }

    #[test]
    fn pwg_packbits_roundtrip_header_fields_and_single_copy_cups_args() {
        let page = PrintPageRaster {
            page_index: 0,
            copy_index: 0,
            width: 4,
            height: 3,
            dpi: 144.0,
            scale_factor: 1.0,
            landscape: false,
            pixels_rgba8: vec![
                // Row 0: [R, R, G, B]
                255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255,
                // Row 1: identical to Row 0 (tests line-repeat encoding)
                255, 0, 0, 255, 255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255,
                // Row 2: [W, B, G, R] (literal run)
                255, 255, 255, 255, 0, 0, 255, 255, 0, 255, 0, 255, 255, 0, 0, 255,
            ],
        };
        let encoded = page.encode_pwg_page(PrintDuplex::LongEdge);
        assert_eq!(&encoded[0..9], b"PwgRaster");
        assert_eq!(
            u32::from_be_bytes(encoded[340..344].try_into().expect("num_copies")),
            1
        );
        assert_eq!(
            u32::from_be_bytes(encoded[352..356].try_into().expect("page_size_x")),
            2
        );
        assert_eq!(
            u32::from_be_bytes(encoded[356..360].try_into().expect("page_size_y")),
            2
        );
        assert_eq!(
            u32::from_be_bytes(encoded[456..460].try_into().expect("cross_feed")),
            1
        );
        assert_eq!(
            u32::from_be_bytes(encoded[460..464].try_into().expect("feed")),
            1
        );
        let decoded = decode_pwg_packbits_rgb24(&encoded[PWG_PAGE_HEADER_BYTES..], 4, 3);
        let expected: Vec<u8> = page
            .pixels_rgba8
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|px| [px[0], px[1], px[2]])
            .collect();
        assert_eq!(decoded, expected);

        let second_page = PrintPageRaster {
            page_index: 1,
            ..page.clone()
        };
        let tiff_bytes = encode_raster_tiff(&[page, second_page]).expect("encode raster tiff");
        assert_eq!(&tiff_bytes[0..2], b"II");
        assert_eq!(u16::from_le_bytes([tiff_bytes[2], tiff_bytes[3]]), 42);
        let first_ifd =
            u32::from_le_bytes(tiff_bytes[4..8].try_into().expect("first ifd")) as usize;
        let first_count =
            u16::from_le_bytes([tiff_bytes[first_ifd], tiff_bytes[first_ifd + 1]]) as usize;
        assert_eq!(first_count, 13);
        let next_off_pos = first_ifd + 2 + first_count * 12;
        let second_ifd = u32::from_le_bytes(
            tiff_bytes[next_off_pos..next_off_pos + 4]
                .try_into()
                .expect("second ifd"),
        ) as usize;
        assert!(second_ifd > next_off_pos);
        let second_count =
            u16::from_le_bytes([tiff_bytes[second_ifd], tiff_bytes[second_ifd + 1]]) as usize;
        assert_eq!(second_count, 13);
        let end_off_pos = second_ifd + 2 + second_count * 12;
        assert_eq!(
            u32::from_le_bytes(
                tiff_bytes[end_off_pos..end_off_pos + 4]
                    .try_into()
                    .expect("terminal ifd")
            ),
            0
        );

        let mut cfg = PrintJobConfig::new("Multi Copy");
        cfg.copies = 3;
        let args = SystemCommandSpooler::build_cups_args(&cfg, Path::new("job.pwg"));
        let n_idx = args.iter().position(|a| a == "-n").expect("cups -n flag");
        assert_eq!(args[n_idx + 1], "1");
    }

    #[test]
    fn forced_print_orientation_rotates_rendered_page_ninety_degrees() {
        // Portrait page (200x300) printed with forced Landscape must rotate to width > height.
        let doc = sample_doc(1);
        let spooler = MemorySpooler::new();
        let mut cfg = PrintJobConfig::new("Forced Landscape");
        cfg.orientation = PrintOrientation::Landscape;
        cfg.scaling = PrintScalingMode::ActualSize;
        cfg.dpi = 72.0;

        execute_print_job(&doc, &cfg, &spooler, &CancelToken::new()).expect("print landscape");
        let jobs = spooler.jobs();
        let page = &jobs[0].pages[0];
        assert!(page.landscape);
        assert!(
            page.width > page.height,
            "expected rotated landscape pixels, got {}x{}",
            page.width,
            page.height
        );
    }

    #[test]
    fn print_options_build_cups_lpr_lp_and_windows_spooler_arguments() {
        let mut opts = PrintOptions::new();
        opts.printer_name = Some("StudioLaser".to_owned());
        opts.page_range = Some("1-2, 4".to_owned());
        opts.copies = 3;
        opts.duplex = PrintDuplex::LongEdge;
        opts.orientation = PrintOrientation::Landscape;
        opts.fit_to_page = true;
        opts.color_mode = PrintColorMode::Grayscale;

        let cfg = opts
            .to_job_config("Quarterly Report", 5)
            .expect("valid cfg");
        assert_eq!(cfg.printer_name.as_deref(), Some("StudioLaser"));
        assert_eq!(cfg.page_range, PrintPageRange::Range(vec![0, 1, 3]));
        assert_eq!(cfg.copies, 3);
        assert_eq!(cfg.duplex, PrintDuplex::LongEdge);
        assert_eq!(cfg.orientation, PrintOrientation::Landscape);
        assert_eq!(cfg.scaling, PrintScalingMode::Fit);
        assert_eq!(cfg.color_mode, PrintColorMode::Grayscale);
        assert_eq!(
            PrintOptions::format_page_range(&cfg.page_range).as_deref(),
            Some("1-2,4")
        );

        let cups = SystemCommandSpooler::build_cups_args(&cfg, Path::new("/tmp/job.pwg"));
        assert!(cups.windows(2).any(|w| w == ["-d", "StudioLaser"]));
        assert!(cups.windows(2).any(|w| w == ["-t", "Quarterly Report"]));
        assert!(cups.contains(&"sides=two-sided-long-edge".to_owned()));
        assert!(cups.contains(&"orientation-requested=4".to_owned()));
        assert!(cups.contains(&"fit-to-page".to_owned()));
        assert!(cups.contains(&"ColorModel=Gray".to_owned()));

        let lpr = SystemCommandSpooler::build_lpr_args(&cfg, Path::new("/tmp/job.pwg"));
        assert!(lpr.windows(2).any(|w| w == ["-P", "StudioLaser"]));
        assert!(lpr.windows(2).any(|w| w == ["-T", "Quarterly Report"]));
        assert!(lpr.contains(&"sides=two-sided-long-edge".to_owned()));
        assert!(lpr.contains(&"orientation-requested=4".to_owned()));
        assert!(lpr.contains(&"fit-to-page".to_owned()));
        assert!(lpr.contains(&"ColorModel=Gray".to_owned()));

        let direct_lp = SystemCommandSpooler::build_lp_options_args(
            &opts,
            "Quarterly Report",
            Path::new("report.pdf"),
        );
        assert!(direct_lp.windows(2).any(|w| w == ["-n", "3"]));
        assert!(direct_lp.windows(2).any(|w| w == ["-P", "1-2, 4"]));
        assert!(direct_lp.contains(&"fit-to-page".to_owned()));

        let (win_args, win_env) =
            SystemCommandSpooler::build_windows_print_command(&cfg, Path::new(r"C:\tmp\job.tif"));
        // S-15: must never mutate persistent OS printer defaults via `Set-PrintConfiguration` or
        // shell verbs; uses per-job `.NET` `System.Drawing.Printing.PrintDocument` instead.
        assert!(
            !win_args
                .iter()
                .any(|a| a.contains("Set-PrintConfiguration"))
        );
        assert!(!win_args.iter().any(|a| a.contains("Start-Process")));
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("System.Drawing.Printing.PrintDocument"))
        );
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("PrinterSettings.PrinterName"))
        );
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("PrinterSettings.Copies"))
        );
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("PrinterSettings.Duplex"))
        );
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("DefaultPageSettings.Color"))
        );
        assert!(
            win_args
                .iter()
                .any(|a| a.contains("DefaultPageSettings.Landscape"))
        );
        assert!(win_args.iter().any(|a| a.contains("add_BeginPrint")));
        // Never interpolate user-controlled strings directly into PowerShell script text.
        assert!(!win_args.iter().any(|a| a.contains("StudioLaser")));
        assert!(win_env.contains(&("RUPDF_PRINT_PRINTER".to_owned(), "StudioLaser".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_COPIES".to_owned(), "3".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_COLLATE".to_owned(), "true".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_DUPLEX".to_owned(), "Vertical".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_ORIENTATION".to_owned(), "Landscape".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_FIT".to_owned(), "1".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_COLOR".to_owned(), "false".to_owned())));
        assert!(win_env.contains(&("RUPDF_PRINT_PAGES".to_owned(), "1-2,4".to_owned())));

        // Default system printer uses the exact same per-job PrintDocument path without PrinterName.
        let mut default_cfg = cfg.clone();
        default_cfg.printer_name = None;
        default_cfg.duplex = PrintDuplex::ShortEdge;
        default_cfg.color_mode = PrintColorMode::Color;
        let (default_args, default_env) = SystemCommandSpooler::build_windows_print_command(
            &default_cfg,
            Path::new(r"C:\tmp\default.tif"),
        );
        assert_eq!(default_args, win_args);
        assert!(!default_env.iter().any(|(k, _)| k == "RUPDF_PRINT_PRINTER"));
        assert!(default_env.contains(&("RUPDF_PRINT_DUPLEX".to_owned(), "Horizontal".to_owned())));
        assert!(default_env.contains(&("RUPDF_PRINT_COLOR".to_owned(), "true".to_owned())));

        // Actual-size mode emits `print-scaling=none`, `RUPDF_PRINT_FIT=0`, and `Simplex`.
        let mut actual_opts = opts.clone();
        actual_opts.fit_to_page = false;
        actual_opts.orientation = PrintOrientation::Portrait;
        actual_opts.duplex = PrintDuplex::Simplex;
        let actual_cfg = actual_opts.to_job_config("Actual", 5).expect("actual cfg");
        let actual_cups = SystemCommandSpooler::build_cups_args(&actual_cfg, Path::new("a.pwg"));
        assert!(actual_cups.contains(&"print-scaling=none".to_owned()));
        assert!(actual_cups.contains(&"orientation-requested=3".to_owned()));
        let (_, actual_env) =
            SystemCommandSpooler::build_windows_print_command(&actual_cfg, Path::new("a.tif"));
        assert!(actual_env.contains(&("RUPDF_PRINT_FIT".to_owned(), "0".to_owned())));
        assert!(actual_env.contains(&("RUPDF_PRINT_DUPLEX".to_owned(), "Simplex".to_owned())));

        // Copies above i16::MAX clamp safely to 32767 so PowerShell `[int16]` never overflows.
        let mut huge_copies = actual_cfg.clone();
        huge_copies.copies = u16::MAX;
        let (_, huge_env) =
            SystemCommandSpooler::build_windows_print_command(&huge_copies, Path::new("a.tif"));
        assert!(huge_env.contains(&("RUPDF_PRINT_COPIES".to_owned(), "32767".to_owned())));

        // Invalid options are rejected cleanly.
        let mut bad_copies = PrintOptions::new();
        bad_copies.copies = 0;
        assert!(bad_copies.to_job_config("Bad", 5).is_err());

        let mut bad_pages = PrintOptions::new();
        bad_pages.page_range = Some("1-99".to_owned());
        assert!(bad_pages.to_job_config("Bad", 5).is_err());
    }
}
