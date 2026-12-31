//! Image files as documents with one page for each picture.

use std::sync::{Arc, OnceLock};

use rupdf_codec::image::ImageFormat;
use rupdf_core::{CancelToken, Diagnostics, DocumentFormat};
use rupdf_display::{DisplayList, Link, MetadataKey, PageError, PageOptions, PagedDocument};

use super::picture::Picture;
use crate::{OpenOptions, ReflowError};

/// Opens an image file of any format that `rupdf_codec::image` reads.
///
/// TIFF, GIF, JBIG2, PNM, and BMP files, and animations in other formats, have one page for each
/// picture. Pages have the size that the resolution of the file asks for, or 96 pixels per inch.
///
/// # Errors
///
/// Fails if the format is unknown or its headers are damaged.
pub fn open(data: Arc<[u8]>, options: &OpenOptions) -> Result<Arc<dyn PagedDocument>, ReflowError> {
    let first = Picture::load(Arc::clone(&data), 0, None, &options.diagnostics)?;
    Ok(Arc::new(ImageDocument {
        others: (1..first.frames()).map(|_| OnceLock::new()).collect(),
        first,
        data,
        diagnostics: options.diagnostics.clone(),
    }))
}

struct ImageDocument {
    data: Arc<[u8]>,
    first: Picture,
    /// The pages after the first; `None` for damaged ones.
    others: Vec<OnceLock<Option<Picture>>>,
    diagnostics: Diagnostics,
}

impl ImageDocument {
    /// Returns a page, or `None` if it exists but cannot be read.
    fn picture(&self, page: usize) -> Result<Option<&Picture>, PageError> {
        let Some(index) = page.checked_sub(1) else {
            return Ok(Some(&self.first));
        };
        let slot = self.others.get(index).ok_or(PageError::NoSuchPage(page))?;
        let picture = slot.get_or_init(|| {
            Picture::load(Arc::clone(&self.data), page, None, &self.diagnostics)
                .map_err(|error| {
                    self.diagnostics
                        .warn(format!("picture {}: {error}", page + 1));
                })
                .ok()
        });
        Ok(picture.as_ref())
    }
}

impl PagedDocument for ImageDocument {
    fn format(&self) -> DocumentFormat {
        DocumentFormat::Image
    }

    fn page_count(&self, _cancel: &CancelToken) -> Result<usize, PageError> {
        Ok(self.others.len() + 1)
    }

    fn page_size(&self, page: usize) -> Result<(f32, f32), PageError> {
        Ok(self.picture(page)?.unwrap_or(&self.first).page_size())
    }

    fn display_list(
        &self,
        page: usize,
        options: &PageOptions,
    ) -> Result<Arc<DisplayList>, PageError> {
        options.cancel.check()?;
        let picture = self
            .picture(page)?
            .ok_or(ReflowError::Corrupt("the picture cannot be read"))?;
        Ok(Arc::new(picture.page()))
    }

    fn links(&self, page: usize) -> Result<Vec<Link>, PageError> {
        if page > self.others.len() {
            return Err(PageError::NoSuchPage(page));
        }
        Ok(Vec::new())
    }

    fn metadata(&self, key: MetadataKey) -> Option<String> {
        (key == MetadataKey::Format).then(|| format_name(self.first.format()).to_owned())
    }

    fn take_warnings(&self) -> Vec<String> {
        self.diagnostics.take()
    }
}

const fn format_name(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Bmp => "BMP",
        ImageFormat::Gif => "GIF",
        ImageFormat::Jbig2 => "JBIG2",
        ImageFormat::Jpeg => "JPEG",
        ImageFormat::Jpeg2000 => "JPEG 2000",
        ImageFormat::JpegXl => "JPEG XL",
        ImageFormat::JpegXr => "JPEG XR",
        ImageFormat::Png => "PNG",
        ImageFormat::Pnm => "PNM",
        ImageFormat::Psd => "PSD",
        ImageFormat::Tiff => "TIFF",
        ImageFormat::WebP => "WebP",
        _ => "Image",
    }
}

const _: () = {
    const fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<ImageDocument>();
};

#[cfg(test)]
mod tests {
    use rupdf_codec::CodecError;
    use rupdf_display::Event;

    use super::*;

    fn isobmff_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let len = u32::try_from(8 + payload.len()).expect("box fits in u32");
        let mut out = Vec::with_capacity(8 + payload.len());
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(kind);
        out.extend_from_slice(payload);
        out
    }

    fn isobmff_full_box(kind: &[u8; 4], version: u8, flags: u32, payload: &[u8]) -> Vec<u8> {
        let mut body = Vec::with_capacity(4 + payload.len());
        body.push(version);
        body.push(((flags >> 16) & 0xFF) as u8);
        body.push(((flags >> 8) & 0xFF) as u8);
        body.push((flags & 0xFF) as u8);
        body.extend_from_slice(payload);
        isobmff_box(kind, &body)
    }

    fn minimal_valid_avif() -> Vec<u8> {
        // Minimal valid ISOBMFF AVIF container with `ftypavif` and `meta` (`hdlr`=`pict`,
        // `pitm`, `iinf`, `iprp`/`ipco`/`ispe`, `iloc`, `idat`) so `image::info` recognizes
        // `ImageFormat::Avif` with valid 4x4 dimensions before `Picture::load` refuses it.
        let ftyp = isobmff_box(b"ftyp", b"avif\0\0\0\0mif1avif");

        let mut hdlr_body = vec![0_u8; 4];
        hdlr_body.extend_from_slice(b"pict");
        hdlr_body.extend_from_slice(&[0_u8; 13]);
        let hdlr = isobmff_full_box(b"hdlr", 0, 0, &hdlr_body);

        let pitm = isobmff_full_box(b"pitm", 0, 0, &1_u16.to_be_bytes());

        let mut infe_body = Vec::new();
        infe_body.extend_from_slice(&1_u16.to_be_bytes());
        infe_body.extend_from_slice(&0_u16.to_be_bytes());
        infe_body.extend_from_slice(b"av01");
        infe_body.push(0);
        let infe = isobmff_full_box(b"infe", 2, 0, &infe_body);
        let mut iinf_body = 1_u16.to_be_bytes().to_vec();
        iinf_body.extend(infe);
        let iinf = isobmff_full_box(b"iinf", 0, 0, &iinf_body);

        let mut ispe_body = Vec::new();
        ispe_body.extend_from_slice(&4_u32.to_be_bytes());
        ispe_body.extend_from_slice(&4_u32.to_be_bytes());
        let ispe = isobmff_full_box(b"ispe", 0, 0, &ispe_body);
        let ipco = isobmff_box(b"ipco", &ispe);
        let mut ipma_body = Vec::new();
        ipma_body.extend_from_slice(&1_u32.to_be_bytes());
        ipma_body.extend_from_slice(&1_u16.to_be_bytes());
        ipma_body.push(1);
        ipma_body.push(1);
        let ipma = isobmff_full_box(b"ipma", 0, 0, &ipma_body);
        let mut iprp_body = ipco;
        iprp_body.extend(ipma);
        let iprp = isobmff_box(b"iprp", &iprp_body);

        let payload = [0x0A_u8, 0x00];
        let idat = isobmff_box(b"idat", &payload);
        let mut iloc_body = Vec::new();
        iloc_body.push(0x44); // offset_size=4, length_size=4
        iloc_body.push(0x00); // base_offset_size=0, index_size=0
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes()); // construction_method=1 (idat)
        iloc_body.extend_from_slice(&0_u16.to_be_bytes());
        iloc_body.extend_from_slice(&1_u16.to_be_bytes());
        iloc_body.extend_from_slice(&0_u32.to_be_bytes());
        iloc_body.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        let iloc = isobmff_full_box(b"iloc", 1, 0, &iloc_body);

        let mut meta_children = Vec::new();
        meta_children.extend(hdlr);
        meta_children.extend(pitm);
        meta_children.extend(iinf);
        meta_children.extend(iloc);
        meta_children.extend(iprp);
        meta_children.extend(idat);
        let meta = isobmff_full_box(b"meta", 0, 0, &meta_children);

        let mut file = ftyp;
        file.extend(meta);
        file
    }

    #[test]
    fn avif_is_explicitly_refused_as_unsupported() {
        let avif: Arc<[u8]> = Arc::from(minimal_valid_avif());
        assert_eq!(
            rupdf_codec::image::info(&avif)
                .expect("valid AVIF header parses")
                .format,
            ImageFormat::Avif
        );
        let err = open(avif, &OpenOptions::default())
            .err()
            .expect("AVIF must fail instead of opening as an empty page");
        assert!(
            matches!(err, ReflowError::Codec(CodecError::Unsupported(_))),
            "expected ReflowError::Codec(CodecError::Unsupported), got {err:?}"
        );
    }

    #[test]
    fn each_picture_is_a_page_of_its_own_size() {
        let file: Arc<[u8]> = Arc::from(&b"P5 4 2 255\n12345678P5 8 8 255\n"[..]);
        let document = open(file, &OpenOptions::default()).expect("an image");
        assert_eq!(document.page_count(&CancelToken::new()).ok(), Some(2));
        assert_eq!(document.page_size(0).ok(), Some((4.0, 2.0)));
        let list = document
            .display_list(0, &PageOptions::default())
            .expect("page 1");
        let events: Vec<&Event> = list.events().collect();
        let [Event::FillImage { transform, .. }] = events.as_slice() else {
            panic!("expected one image, got {events:?}");
        };
        assert_eq!((transform.a, transform.d, transform.f), (4.0, -2.0, 2.0));
        assert_eq!(
            document.metadata(MetadataKey::Format).as_deref(),
            Some("PNM")
        );
        assert!(matches!(
            document.page_size(2),
            Err(PageError::NoSuchPage(2))
        ));
        assert!(open(Arc::from(&b"text"[..]), &OpenOptions::default()).is_err());
    }
}
