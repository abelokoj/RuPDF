//! Image files with one page each.

use std::io::Write;

use rupdf_codec::image::encode::{BandFormat, Jpeg2000Quality, band_encoder, jpeg, jpeg2000, tiff};
use rupdf_core::options::Options;
use rupdf_display::DisplayList;

use super::{Abilities, Colors, Drawing, Job};
use crate::pages::{Context, PageExtras, PageWriter};
use crate::params::take_integer;
use crate::sink::{PageFiles, Repeat};
use crate::{OutputError, OutputFormat, Sink};

/// Good enough that few people see a difference.
const QUALITY: u8 = 90;

/// How the pixels of a page are stored.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Encoding {
    Bands(BandFormat),
    Jpeg(u8),
    Jpeg2000(Jpeg2000Quality),
    Tiff,
}

impl Encoding {
    pub(crate) fn jpeg(options: &mut Options) -> Result<Self, OutputError> {
        Ok(Self::Jpeg(take_quality(options)?.unwrap_or(QUALITY)))
    }

    /// Draws a page and writes it as one image file.
    pub(crate) fn write(
        self,
        job: Job,
        page: &DisplayList,
        out: &mut dyn Write,
    ) -> Result<(), OutputError> {
        let file = match self {
            Self::Bands(format) => {
                let mut encoder = band_encoder(out, format, &job.header)?;
                job.run(page, |rows| Ok(encoder.write_rows(rows)?))?;
                return Ok(encoder.finish()?);
            }
            Self::Jpeg(quality) => jpeg(&job.image(page)?, quality)?,
            Self::Jpeg2000(quality) => jpeg2000(&job.image(page)?, quality)?,
            Self::Tiff => tiff(&job.image(page)?)?,
        };
        Ok(out.write_all(&file)?)
    }
}

fn take_quality(options: &mut Options) -> Result<Option<u8>, OutputError> {
    let quality = take_integer(options, "quality", 1..=100, "a whole number from 1 to 100")?;
    Ok(quality.map(|quality| quality as u8))
}

fn take_encoding(format: OutputFormat, options: &mut Options) -> Result<Encoding, OutputError> {
    Ok(match format {
        OutputFormat::Png => Encoding::Bands(BandFormat::Png),
        OutputFormat::Jpeg => Encoding::jpeg(options)?,
        OutputFormat::Jpeg2000 => {
            let quality = take_quality(options)?.unwrap_or(QUALITY);
            Encoding::Jpeg2000(match options.take_bool("lossless")? {
                Some(true) => Jpeg2000Quality::Lossless,
                _ => Jpeg2000Quality::Lossy(quality),
            })
        }
        OutputFormat::Tiff => Encoding::Tiff,
        OutputFormat::Psd => Encoding::Bands(BandFormat::Psd),
        OutputFormat::Pam => Encoding::Bands(BandFormat::Pam),
        OutputFormat::Pkm => Encoding::Bands(BandFormat::Pkm),
        // One-bit pictures become PBM.
        OutputFormat::Pnm | OutputFormat::Pgm | OutputFormat::Ppm | OutputFormat::Pbm => {
            Encoding::Bands(BandFormat::Pnm)
        }
        _ => return Err(OutputError::Unsupported("this format as an image file")),
    })
}

const fn abilities(format: OutputFormat) -> Abilities {
    let colors: &'static [Colors] = match format {
        OutputFormat::Jpeg | OutputFormat::Jpeg2000 | OutputFormat::Psd | OutputFormat::Pam => {
            &[Colors::Rgb, Colors::Gray, Colors::Cmyk]
        }
        OutputFormat::Tiff => &[Colors::Rgb, Colors::Gray, Colors::Cmyk, Colors::Mono],
        OutputFormat::Pgm => &[Colors::Gray],
        OutputFormat::Ppm => &[Colors::Rgb],
        OutputFormat::Pbm => &[Colors::Mono],
        OutputFormat::Pkm => &[Colors::MonoInks],
        _ => &[Colors::Rgb, Colors::Gray, Colors::Mono],
    };
    Abilities {
        colors,
        alpha: matches!(
            format,
            OutputFormat::Png
                | OutputFormat::Jpeg2000
                | OutputFormat::Tiff
                | OutputFormat::Psd
                | OutputFormat::Pam
        ),
        deep: !matches!(format, OutputFormat::Jpeg),
        spots: matches!(
            format,
            OutputFormat::Tiff | OutputFormat::Psd | OutputFormat::Pam
        ),
        resolution: 72.0,
    }
}

/// Writes one image file per page.
struct ImageWriter {
    drawing: Drawing,
    encoding: Encoding,
    files: PageFiles,
    repeat: Repeat,
}

pub(crate) fn writer(
    format: OutputFormat,
    options: &mut Options,
    context: Context,
    sink: Sink,
) -> Result<Box<dyn PageWriter>, OutputError> {
    if format == OutputFormat::Tiff {
        let multipage = options.take_bool("multipage")?;
        let use_multipage = multipage.unwrap_or(!sink.is_pattern());
        if use_multipage {
            return Ok(Box::new(MultiPageTiffWriter {
                drawing: Drawing::take(options, &context, abilities(format))?,
                out: sink.into_single()?,
                written: 0,
                pending: None,
            }));
        }
    }
    Ok(Box::new(ImageWriter {
        encoding: take_encoding(format, options)?,
        drawing: Drawing::take(options, &context, abilities(format))?,
        files: sink.into_pages(),
        // Files of the PNM family may simply follow each other.
        repeat: match format {
            OutputFormat::Pnm
            | OutputFormat::Pgm
            | OutputFormat::Ppm
            | OutputFormat::Pam
            | OutputFormat::Pbm
            | OutputFormat::Pkm => Repeat::Allowed,
            _ => Repeat::Refused,
        },
    }))
}

/// Streams multi-page Classic TIFF 6.0 output with O(1) page buffering by chaining IFDs.
struct MultiPageTiffWriter {
    drawing: Drawing,
    out: Box<dyn Write + Send>,
    written: u32,
    pending: Option<PendingTiffPage>,
}

struct PendingTiffPage {
    bytes: Vec<u8>,
    is_first: bool,
    next_ifd_slot: usize,
}

impl PageWriter for MultiPageTiffWriter {
    fn page(&mut self, page: &DisplayList, _extras: &PageExtras) -> Result<(), OutputError> {
        let job = self.drawing.prepare(page)?;
        let mut encoded = tiff(&job.image(page)?)?;
        if !encoded.len().is_multiple_of(2) {
            encoded.push(0);
        }

        if let Some(mut prev) = self.pending.take() {
            let base = self.written;
            let delta = base
                .checked_sub(8)
                .ok_or(OutputError::LimitExceeded("TIFF header offset"))?;
            let (new_ifd, next_slot) = relocate_tiff_page(&mut encoded, delta)?;
            prev.bytes[prev.next_ifd_slot..prev.next_ifd_slot + 4]
                .copy_from_slice(&new_ifd.to_le_bytes());
            let slice = if prev.is_first {
                &prev.bytes[..]
            } else {
                &prev.bytes[8..]
            };
            self.out.write_all(slice)?;
            let added = u32::try_from(encoded.len() - 8)
                .map_err(|_| OutputError::LimitExceeded("TIFF file size"))?;
            self.written = base
                .checked_add(added)
                .ok_or(OutputError::LimitExceeded("TIFF file size"))?;
            self.pending = Some(PendingTiffPage {
                bytes: encoded,
                is_first: false,
                next_ifd_slot: next_slot,
            });
        } else {
            let (_, next_slot) = relocate_tiff_page(&mut encoded, 0)?;
            self.written = u32::try_from(encoded.len())
                .map_err(|_| OutputError::LimitExceeded("TIFF file size"))?;
            self.pending = Some(PendingTiffPage {
                bytes: encoded,
                is_first: true,
                next_ifd_slot: next_slot,
            });
        }
        Ok(())
    }

    fn finish(mut self: Box<Self>) -> Result<(), OutputError> {
        if let Some(last) = self.pending.take() {
            let slice = if last.is_first {
                &last.bytes[..]
            } else {
                &last.bytes[8..]
            };
            self.out.write_all(slice)?;
        }
        Ok(self.out.flush()?)
    }
}

/// Relocates all file offsets inside a little-endian Classic TIFF page by `delta`, returning
/// `(relocated_ifd_offset, next_ifd_slot_index_in_page)`.
fn relocate_tiff_page(page: &mut [u8], delta: u32) -> Result<(u32, usize), OutputError> {
    if page.len() < 14 || &page[..4] != b"II\x2a\0" {
        return Err(OutputError::Unsupported("non-classic TIFF page layout"));
    }
    let orig_ifd = u32::from_le_bytes([page[4], page[5], page[6], page[7]]);
    let ifd_idx = orig_ifd as usize;
    if ifd_idx + 2 > page.len() {
        return Err(OutputError::Unsupported("truncated TIFF IFD"));
    }
    let count = usize::from(u16::from_le_bytes([page[ifd_idx], page[ifd_idx + 1]]));
    let next_ifd_slot = ifd_idx + 2 + count * 12;
    if next_ifd_slot + 4 > page.len() {
        return Err(OutputError::Unsupported("truncated TIFF IFD entries"));
    }

    if delta > 0 {
        for i in 0..count {
            let entry = ifd_idx + 2 + i * 12;
            let tag = u16::from_le_bytes([page[entry], page[entry + 1]]);
            let kind = u16::from_le_bytes([page[entry + 2], page[entry + 3]]);
            let val_count = u32::from_le_bytes([
                page[entry + 4],
                page[entry + 5],
                page[entry + 6],
                page[entry + 7],
            ]) as usize;
            let total_bytes = tiff_field_type_size(kind).saturating_mul(val_count);
            if total_bytes > 4 {
                let old_off = u32::from_le_bytes([
                    page[entry + 8],
                    page[entry + 9],
                    page[entry + 10],
                    page[entry + 11],
                ]);
                let new_off = old_off
                    .checked_add(delta)
                    .ok_or(OutputError::LimitExceeded("TIFF file size"))?;
                page[entry + 8..entry + 12].copy_from_slice(&new_off.to_le_bytes());
                // Also relocate every element of StripOffsets (273) and TileOffsets (324).
                if matches!(tag, 273 | 324) && kind == 4 {
                    let arr_start = old_off as usize;
                    for s in 0..val_count {
                        let pos = arr_start + s * 4;
                        if pos + 4 <= page.len() {
                            let old_strip = u32::from_le_bytes([
                                page[pos],
                                page[pos + 1],
                                page[pos + 2],
                                page[pos + 3],
                            ]);
                            let new_strip = old_strip
                                .checked_add(delta)
                                .ok_or(OutputError::LimitExceeded("TIFF file size"))?;
                            page[pos..pos + 4].copy_from_slice(&new_strip.to_le_bytes());
                        }
                    }
                }
            } else if matches!(tag, 273 | 324) && kind == 4 && val_count == 1 {
                let old_strip = u32::from_le_bytes([
                    page[entry + 8],
                    page[entry + 9],
                    page[entry + 10],
                    page[entry + 11],
                ]);
                let new_strip = old_strip
                    .checked_add(delta)
                    .ok_or(OutputError::LimitExceeded("TIFF file size"))?;
                page[entry + 8..entry + 12].copy_from_slice(&new_strip.to_le_bytes());
            }
        }
    }

    let relocated_ifd = orig_ifd
        .checked_add(delta)
        .ok_or(OutputError::LimitExceeded("TIFF file size"))?;
    Ok((relocated_ifd, next_ifd_slot))
}

const fn tiff_field_type_size(kind: u16) -> usize {
    match kind {
        1 | 2 | 6 | 7 => 1,
        3 | 8 => 2,
        4 | 9 | 11 => 4,
        5 | 10 | 12 => 8,
        _ => 1,
    }
}

impl PageWriter for ImageWriter {
    fn page(&mut self, page: &DisplayList, _extras: &PageExtras) -> Result<(), OutputError> {
        let job = self.drawing.prepare(page)?;
        let mut out = self.files.next(self.repeat)?;
        self.encoding.write(job, page, &mut out)?;
        Ok(out.flush()?)
    }

    fn finish(self: Box<Self>) -> Result<(), OutputError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rupdf_codec::image::{
        DecodeOptions, ImageFormat, SampleModel, decode_image_checked, detect,
    };

    use super::super::tests::half_black;
    use super::*;
    use crate::{WriterOptions, create_writer};

    fn write(format: OutputFormat, options: &str) -> Vec<u8> {
        let (sink, buffer) = Sink::memory();
        let options = WriterOptions::parse(options).expect("valid options");
        let mut writer = create_writer(format, options, sink).expect("writer");
        writer.add_page(&half_black(40.0, 20.0)).expect("page");
        writer.finish().expect("end");
        buffer.take()
    }

    #[test]
    fn files_decode_to_the_page() {
        for (format, options, kind, model) in [
            (OutputFormat::Png, "", ImageFormat::Png, SampleModel::Rgb),
            (
                OutputFormat::Jpeg,
                "colorspace=cmyk,quality=100",
                ImageFormat::Jpeg,
                SampleModel::Cmyk,
            ),
            (
                OutputFormat::Jpeg2000,
                "lossless,colorspace=gray",
                ImageFormat::Jpeg2000,
                SampleModel::Gray,
            ),
            (
                OutputFormat::Tiff,
                "colorspace=mono",
                ImageFormat::Tiff,
                SampleModel::Gray,
            ),
            (
                OutputFormat::Psd,
                "colorspace=cmyk",
                ImageFormat::Psd,
                SampleModel::Cmyk,
            ),
            (
                OutputFormat::Pam,
                "colorspace=cmyk",
                ImageFormat::Pnm,
                SampleModel::Cmyk,
            ),
            (OutputFormat::Pbm, "", ImageFormat::Pnm, SampleModel::Gray),
        ] {
            let file = write(format, options);
            assert_eq!(detect(&file), Some(kind));
            let decoded = decode_image_checked(&file, &DecodeOptions::default()).expect("image");
            assert_eq!(decoded.error, None);
            let image = decoded.image;
            assert_eq!((image.width, image.height), (40, 20), "{format:?}");
            assert_eq!(image.model, model, "{format:?}");
        }
    }

    #[test]
    fn ink_dots_are_full_or_none() {
        let file = write(OutputFormat::Pkm, "halftone=screen");
        let samples = &file[file.len() - 40 * 20 * 4..];
        assert!(samples.iter().all(|sample| [0, 1, 255].contains(sample)));
        assert!(samples.iter().any(|sample| *sample > 0));
    }

    #[test]
    fn streams_hold_one_png_but_many_pgm_files() {
        for (format, fits) in [(OutputFormat::Png, false), (OutputFormat::Pgm, true)] {
            let (sink, _) = Sink::memory();
            let mut writer = create_writer(format, WriterOptions::default(), sink).expect("writer");
            let page = half_black(4.0, 2.0);
            writer.add_page(&page).expect("first page");
            assert_eq!(writer.add_page(&page).is_ok(), fits, "{format:?}");
        }
    }

    #[test]
    fn multipage_tiff_writes_all_pages_into_one_file() {
        let (sink, buffer) = Sink::memory();
        let options = WriterOptions::parse("resolution=72,colorspace=rgb").expect("valid");
        let mut writer = create_writer(OutputFormat::Tiff, options, sink).expect("tiff writer");
        writer.add_page(&half_black(20.0, 10.0)).expect("page 1");
        writer.add_page(&half_black(32.0, 16.0)).expect("page 2");
        writer.add_page(&half_black(12.0, 24.0)).expect("page 3");
        writer.finish().expect("finish");

        let bytes = buffer.take();
        let header = rupdf_codec::image::info(&bytes).expect("tiff info");
        assert_eq!(header.format, ImageFormat::Tiff);
        assert_eq!(header.frames, 3);

        for (frame, expected_size) in [(0, (20, 10)), (1, (32, 16)), (2, (12, 24))] {
            let decoded = decode_image_checked(
                &bytes,
                &DecodeOptions {
                    frame,
                    ..DecodeOptions::default()
                },
            )
            .expect("decode tiff frame");
            assert_eq!(decoded.error, None);
            assert_eq!(
                (decoded.image.width, decoded.image.height),
                expected_size,
                "frame {frame}"
            );
        }

        // Explicit `multipage=no` enforces single-page-per-stream.
        let (sink2, _) = Sink::memory();
        let single_opts = WriterOptions::parse("multipage=no").expect("single opts");
        let mut single =
            create_writer(OutputFormat::Tiff, single_opts, sink2).expect("single tiff");
        let page = half_black(8.0, 8.0);
        single.add_page(&page).expect("first");
        assert!(matches!(
            single.add_page(&page),
            Err(OutputError::OnePagePerFile)
        ));
    }
}
