//! PNG encoder on top of the `png` crate.

use std::borrow::Cow;
use std::cell::RefCell;
use std::io::{self, Write};
use std::rc::Rc;

use ::png::{BitDepth, ColorType, Compression, Filter, Info, PixelDimensions, StreamWriter, Unit};

use super::{AlphaUse, BandEncoder, MISSING_ROWS, Rows, Shape, check, refuse};
use crate::CodecError;
use crate::image::{AlphaMode, ImageData, SampleModel};

/// `'static` single-thread staging buffer that forwards encoded PNG chunks into the caller's
/// writer after each band, avoiding `png::StreamWriter<'static, W>`'s `W: 'static` requirement
/// without mutex locking.
#[derive(Clone, Default)]
struct StageBuf(Rc<RefCell<Vec<u8>>>);

impl StageBuf {
    fn drain_to<W: Write>(&self, sink: &mut W) -> io::Result<()> {
        let mut buf = self.0.borrow_mut();
        if !buf.is_empty() {
            sink.write_all(&buf)?;
            buf.clear();
        }
        Ok(())
    }
}

impl Write for StageBuf {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.borrow_mut().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn build_info(header: &ImageData) -> io::Result<(Info<'static>, Option<Shape>)> {
    let mut info = Info::with_size(header.width, header.height);
    info.bit_depth = match header.bits_per_component {
        1 => BitDepth::One,
        8 => BitDepth::Eight,
        _ => BitDepth::Sixteen,
    };
    let mut shape = None;
    match &header.model {
        SampleModel::Indexed { palette } if header.alpha == AlphaMode::None => {
            info.color_type = ColorType::Indexed;
            let entries = (palette.len() / 3).min(256);
            if entries == 0 {
                return Err(refuse(CodecError::Corrupt("empty palette")));
            }
            info.palette = Some(Cow::Owned(palette[..entries * 3].to_vec()));
        }
        _ if header.bits_per_component == 1 => info.color_type = ColorType::Grayscale,
        _ => {
            let shaped = Shape::new(header, AlphaUse::Straight);
            info.color_type = match (shaped.model(), shaped.has_alpha()) {
                (SampleModel::Gray, false) => ColorType::Grayscale,
                (SampleModel::Gray, true) => ColorType::GrayscaleAlpha,
                (SampleModel::Rgb, false) => ColorType::Rgb,
                (SampleModel::Rgb, true) => ColorType::Rgba,
                _ => return Err(refuse(CodecError::Unsupported("PNG colors"))),
            };
            shape = Some(shaped);
        }
    }
    info.pixel_dims = header.dpi.map(|(x, y)| {
        // Pixels per meter. Float to integer conversion clamps.
        let meter = |dpi: f32| (dpi / 0.0254).round() as u32;
        PixelDimensions {
            xppu: meter(x),
            yppu: meter(y),
            unit: Unit::Meter,
        }
    });
    info.icc_profile = header.icc.clone().map(Cow::Owned);
    Ok((info, shape))
}

/// Encodes a whole [`ImageData`] directly into a `Vec<u8>` without staging buffers or locks.
pub(super) fn encode_whole(image: &ImageData) -> Result<Vec<u8>, CodecError> {
    let mut out = Vec::with_capacity((image.data.len() / 4).max(256));
    write_whole_direct(&mut out, image).map_err(|error| {
        error
            .get_ref()
            .and_then(|error| error.downcast_ref::<CodecError>())
            .cloned()
            .unwrap_or(CodecError::Unsupported("image layout"))
    })?;
    Ok(out)
}

fn write_whole_direct(out: &mut Vec<u8>, image: &ImageData) -> io::Result<()> {
    check(image).map_err(refuse)?;
    let (info, mut shape) = build_info(image)?;
    let mut encoder = ::png::Encoder::with_info(out, info)?;
    encoder.set_compression(Compression::Fast);
    encoder.set_filter(Filter::Sub);
    let mut writer = encoder.write_header()?;
    let mut stream = writer.stream_writer()?;
    let direct = shape.as_ref().is_none_or(|s| s.direct);
    let row_bytes = image.row_bytes();
    if direct && image.stride == row_bytes {
        let total = row_bytes
            .checked_mul(image.height as usize)
            .ok_or_else(|| refuse(MISSING_ROWS))?;
        let data = image
            .data
            .get(..total)
            .ok_or_else(|| refuse(MISSING_ROWS))?;
        stream.write_all(data)?;
    } else {
        for y in 0..image.height {
            let row = image.row(y).ok_or_else(|| refuse(MISSING_ROWS))?;
            let row = match &mut shape {
                Some(shape) => shape.row(row),
                None => row,
            };
            stream.write_all(row)?;
        }
    }
    stream.finish()?;
    writer.finish()?;
    Ok(())
}

pub(super) struct Encoder<W: Write> {
    rows: Rows,
    /// `None` when rows can be written as they are.
    shape: Option<Shape>,
    sink: W,
    stage: StageBuf,
    out: StreamWriter<'static, StageBuf>,
}

impl<W: Write> Encoder<W> {
    pub(super) fn new(mut out: W, header: &ImageData) -> io::Result<Self> {
        let rows = Rows::new(header)?;
        let (info, shape) = build_info(header)?;
        let stage = StageBuf::default();
        let mut encoder = ::png::Encoder::with_info(stage.clone(), info)?;
        encoder.set_compression(Compression::Fast);
        encoder.set_filter(Filter::Sub);
        let stream = encoder.write_header()?.into_stream_writer()?;
        stage.drain_to(&mut out)?;
        Ok(Self {
            rows,
            shape,
            sink: out,
            stage,
            out: stream,
        })
    }
}

impl<W: Write> BandEncoder for Encoder<W> {
    fn write_rows(&mut self, rows: &[u8]) -> io::Result<()> {
        if self.shape.as_ref().is_none_or(|shape| shape.direct) {
            self.rows.consume(rows)?;
            self.out.write_all(rows)?;
        } else {
            for row in self.rows.split(rows)? {
                let row = match &mut self.shape {
                    Some(shape) => shape.row(row),
                    None => row,
                };
                self.out.write_all(row)?;
            }
        }
        self.stage.drain_to(&mut self.sink)
    }

    fn finish(mut self: Box<Self>) -> io::Result<()> {
        self.rows.finish()?;
        self.out.finish()?;
        self.stage.drain_to(&mut self.sink)?;
        self.sink.flush()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::png;
    use super::super::tests::{picture, read};
    use super::*;

    #[test]
    fn every_layout_comes_back() {
        for bits in [8, 16] {
            for model in [SampleModel::Gray, SampleModel::Rgb] {
                for alpha in [AlphaMode::None, AlphaMode::Straight] {
                    let mut image = picture(9, 5, bits, model.clone(), alpha);
                    image.icc = Some(b"profile".to_vec());
                    image.dpi = Some((300.0, 150.0));
                    let back = read(&png(&image).unwrap());
                    assert_eq!(back.data, image.data);
                    assert_eq!((back.model, back.alpha), (image.model, image.alpha));
                    assert_eq!(back.icc, image.icc);
                    let (x, y) = back.dpi.unwrap();
                    assert!((x - 300.0).abs() < 0.1 && (y - 150.0).abs() < 0.1);
                }
            }
        }
        let bits = picture(9, 5, 1, SampleModel::Gray, AlphaMode::None);
        let back = read(&png(&bits).unwrap());
        assert_eq!(back.bits_per_component, 1);
        for (a, b) in back.data.iter().zip(&bits.data) {
            assert_eq!(a >> 7, b >> 7);
        }
        let palette = Arc::from(&[1, 2, 3, 4, 5, 6][..]);
        let mut indexed = picture(2, 1, 8, SampleModel::Indexed { palette }, AlphaMode::None);
        indexed.data = vec![1, 0];
        let back = read(&png(&indexed).unwrap());
        assert_eq!((back.data, back.model), (indexed.data, indexed.model));
    }

    #[test]
    fn inks_are_refused() {
        let cmyk = picture(2, 2, 8, SampleModel::Cmyk, AlphaMode::None);
        assert!(png(&cmyk).is_err());
    }
}
