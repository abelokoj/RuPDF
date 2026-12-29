//! Encapsulated `PostScript` (`EPSF-3.0`) single-page vector and image writer.
//!
//! Emits DSC-compliant `%!PS-Adobe-3.0 EPSF-3.0` documents with exact integer `%%BoundingBox`
//! and floating-point `%%HiResBoundingBox` comments, never using forbidden device operators such
//! as `setpagedevice`. Clean vector paths, strokes, fills, clips, text outlines, and opaque
//! images are written as native `PostScript` vector and image operators; pages containing
//! transparency, blend modes, shadings, soft masks, or patterns (or when `rasterize=yes`) fall
//! back seamlessly to a Level 3 compressed raster image wrapped in valid `EPSF-3.0`.

use std::fmt::Write as _;
use std::io::{self, Write};
use std::sync::Arc;

use rupdf_codec::encode_ascii85;
use rupdf_color::{
    ColorParams, ColorSpace, ColorSpaceKind, ConverterCache, DefaultColorSpaces, ExtraChannels,
};
use rupdf_core::number::format_real_f32 as num;
use rupdf_core::options::Options;
use rupdf_core::{Matrix, Path, PathSegment, Rect};
use rupdf_display::{
    BlendMode, Device, DeviceError, DisplayList, Event, FillRule, Image, ImageRequest, LineCap,
    LineJoin, Paint, RasterSamples, ReplayOptions, StrokeStyle, Text, TextFont,
};

use super::{abilities, size_in_points};
use crate::deflate::Deflater;
use crate::pages::{Context, DocumentInfo, PageExtras, PageWriter};
use crate::raster::{Colors, Drawing};
use crate::sink::{PageFiles, Repeat};
use crate::{OutputError, Sink};

/// Color converter cache budget for vector EPS emission.
const CONVERTER_CACHE_BYTES: usize = 4 << 20;

/// Raw bytes encoded per ASCII85 line (multiple of 4 so lines stay <= 75 chars).
const ASCII85_LINE_BYTES: usize = 56;

struct EpsWriter {
    drawing: Drawing,
    rasterize: bool,
    context: Context,
    info: DocumentInfo,
    files: PageFiles,
}

pub(super) fn writer(
    options: &mut Options,
    context: Context,
    sink: Sink,
) -> Result<Box<dyn PageWriter>, OutputError> {
    let rasterize = options.take_bool("rasterize")?.unwrap_or(false);
    let colors = &[Colors::Rgb, Colors::Gray, Colors::Cmyk, Colors::Mono];
    let drawing = Drawing::take(options, &context, abilities(colors, 300.0))?;
    Ok(Box::new(EpsWriter {
        drawing,
        rasterize,
        context,
        info: DocumentInfo::default(),
        files: sink.into_pages(),
    }))
}

impl PageWriter for EpsWriter {
    fn set_info(&mut self, info: &DocumentInfo) {
        self.info = info.clone();
    }

    fn page(&mut self, page: &DisplayList, _extras: &PageExtras) -> Result<(), OutputError> {
        let bounds = page.bounds();
        if bounds.is_empty() || bounds.is_infinite() {
            return Err(OutputError::Unsupported("a page without a size"));
        }
        let mut out = self.files.next(Repeat::Refused)?;
        if self.rasterize || requires_raster_fallback(page) {
            self.write_raster_eps(page, &mut out)?;
        } else {
            self.write_vector_eps(page, bounds, &mut out)?;
        }
        out.flush()?;
        Ok(())
    }

    fn finish(self: Box<Self>) -> Result<(), OutputError> {
        Ok(())
    }
}

impl EpsWriter {
    fn write_header(
        &self,
        out: &mut dyn Write,
        width: f32,
        height: f32,
        language_level: u8,
    ) -> io::Result<()> {
        let urx = (width.ceil() as i64).max(1);
        let ury = (height.ceil() as i64).max(1);
        writeln!(out, "%!PS-Adobe-3.0 EPSF-3.0")?;
        writeln!(out, "%%BoundingBox: 0 0 {urx} {ury}")?;
        writeln!(
            out,
            "%%HiResBoundingBox: 0 0 {} {}",
            num(width),
            num(height)
        )?;
        if let Some(title) = &self.info.title {
            let safe = sanitize_dsc_comment(title);
            if !safe.is_empty() {
                writeln!(out, "%%Title: {safe}")?;
            }
        }
        if let Some(author) = &self.info.author {
            let safe = sanitize_dsc_comment(author);
            if !safe.is_empty() {
                writeln!(out, "%%For: {safe}")?;
            }
        }
        writeln!(out, "%%Creator: RuPDF")?;
        writeln!(out, "%%LanguageLevel: {language_level}")?;
        writeln!(out, "%%DocumentData: Clean7Bit")?;
        writeln!(out, "%%Pages: 1")?;
        writeln!(out, "%%EndComments")?;
        writeln!(out, "%%BeginProlog")?;
        writeln!(out, "%%EndProlog")?;
        writeln!(out, "%%BeginSetup")?;
        writeln!(out, "%%EndSetup")?;
        Ok(())
    }

    fn write_vector_eps(
        &self,
        page: &DisplayList,
        bounds: Rect,
        out: &mut dyn Write,
    ) -> Result<(), OutputError> {
        let width = bounds.width();
        let height = bounds.height();
        self.write_header(out, width, height, 2)?;
        out.write_all(b"gsave\n")?;

        let to_eps = Matrix::new(1.0, 0.0, 0.0, -1.0, -bounds.x0, bounds.y1);
        let mut device = EpsVectorDevice {
            out: String::new(),
            to_eps,
            context: &self.context,
            defaults: Arc::new(DefaultColorSpaces::default()),
            converters: ConverterCache::new(CONVERTER_CACHE_BYTES),
            clip_depth: 0,
        };
        let replay = ReplayOptions {
            cancel: self.context.cancel.clone(),
            ..ReplayOptions::default()
        };
        page.replay(&mut device, &replay)?;
        while device.clip_depth > 0 {
            device.out.push_str("grestore\n");
            device.clip_depth -= 1;
        }
        out.write_all(device.out.as_bytes())?;
        out.write_all(b"grestore\n%%Trailer\n%%EOF\n")?;
        Ok(())
    }

    fn write_raster_eps(
        &mut self,
        page: &DisplayList,
        out: &mut dyn Write,
    ) -> Result<(), OutputError> {
        let job = self.drawing.prepare(page)?;
        let (width, height) = size_in_points(&job.header);
        self.write_header(out, width, height, 3)?;
        let (space, count) = match self.drawing.colors() {
            Colors::Gray | Colors::Mono => ("Gray", 1),
            Colors::Rgb => ("RGB", 3),
            Colors::Cmyk | Colors::MonoInks => ("CMYK", 4),
        };
        let (columns, rows) = (job.header.width, job.header.height);
        let decode = ["0 1"; 4][..count].join(" ");
        write!(
            out,
            "gsave\n\
             {} {} scale\n\
             /Device{space} setcolorspace\n\
             << /ImageType 1 /Width {columns} /Height {rows} /BitsPerComponent {bits}\n\
             /Decode [{decode}] /ImageMatrix [{columns} 0 0 -{rows} 0 {rows}]\n\
             /DataSource currentfile /ASCII85Decode filter /FlateDecode filter >> image\n",
            num(width),
            num(height),
            bits = job.header.bits_per_component,
        )?;
        let mut encoder = Deflater::zlib(Ascii85Writer::new(&mut *out));
        job.run(page, |band| Ok(encoder.write_all(band)?))?;
        encoder.finish()?.finish()?;
        out.write_all(b"\ngrestore\n%%Trailer\n%%EOF\n")?;
        Ok(())
    }
}

/// Returns `true` when `page` uses constructs classic `PostScript` cannot express natively as
/// vectors without loss (transparency, blend modes, shadings, soft masks, patterns, or Type 3 /
/// color-table glyph programs).
fn requires_raster_fallback(page: &DisplayList) -> bool {
    for event in page.events() {
        match event {
            Event::FillShading { .. }
            | Event::BeginMask(_)
            | Event::BeginTile(_)
            | Event::ClipStrokePath { .. }
            | Event::ClipText { .. }
            | Event::ClipStrokeText { .. }
            | Event::ClipStencil { .. } => return true,
            Event::BeginGroup(group)
                if group.alpha < 1.0 - 1e-4 || group.blend_mode != BlendMode::Normal =>
            {
                return true;
            }
            Event::FillPath { paint, .. }
            | Event::StrokePath { paint, .. }
            | Event::FillStencil { paint, .. }
                if paint.alpha < 1.0 - 1e-4 =>
            {
                return true;
            }
            Event::FillText { text, paint, .. } | Event::StrokeText { text, paint, .. } => {
                if paint.alpha < 1.0 - 1e-4 || text_needs_raster(text) {
                    return true;
                }
            }
            Event::FillImage { image, alpha, .. }
                if *alpha < 1.0 - 1e-4 || image.soft_mask().is_some() =>
            {
                return true;
            }
            _ => {}
        }
    }
    false
}

fn text_needs_raster(text: &Text) -> bool {
    for span in &text.spans {
        match &span.font {
            TextFont::Program(_) => return true,
            TextFont::Font(font) if font.has_color_tables() => {
                if span
                    .glyphs
                    .iter()
                    .any(|g| g.id.is_some_and(|id| font.color_glyph(id).is_some()))
                {
                    return true;
                }
            }
            TextFont::Font(_) => {}
        }
    }
    false
}

fn sanitize_dsc_comment(text: &str) -> String {
    text.chars()
        .map(|c| if matches!(c, ' '..='~') { c } else { '?' })
        .take(200)
        .collect()
}

struct EpsVectorDevice<'a> {
    out: String,
    to_eps: Matrix,
    context: &'a Context,
    defaults: Arc<DefaultColorSpaces>,
    converters: ConverterCache,
    clip_depth: usize,
}

impl EpsVectorDevice<'_> {
    fn check_limit(&self) -> Result<(), DeviceError> {
        if self.out.len() > self.context.limits.max_decoded_stream {
            return Err(DeviceError::LimitExceeded("EPS output buffer"));
        }
        Ok(())
    }

    fn emit_paint(&mut self, paint: &Paint) {
        let resolved = self.defaults.resolve(&paint.space);
        match resolved.kind() {
            ColorSpaceKind::Gray => {
                let g = paint.components.first().copied().unwrap_or(0.0);
                let _ = writeln!(self.out, "{} setgray", num(g.clamp(0.0, 1.0)));
            }
            ColorSpaceKind::Rgb => {
                let r = paint.components.first().copied().unwrap_or(0.0);
                let g = paint.components.get(1).copied().unwrap_or(0.0);
                let b = paint.components.get(2).copied().unwrap_or(0.0);
                let _ = writeln!(
                    self.out,
                    "{} {} {} setrgbcolor",
                    num(r.clamp(0.0, 1.0)),
                    num(g.clamp(0.0, 1.0)),
                    num(b.clamp(0.0, 1.0)),
                );
            }
            ColorSpaceKind::Cmyk => {
                let c = paint.components.first().copied().unwrap_or(0.0);
                let m = paint.components.get(1).copied().unwrap_or(0.0);
                let y = paint.components.get(2).copied().unwrap_or(0.0);
                let k = paint.components.get(3).copied().unwrap_or(0.0);
                let _ = writeln!(
                    self.out,
                    "{} {} {} {} setcmykcolor",
                    num(c.clamp(0.0, 1.0)),
                    num(m.clamp(0.0, 1.0)),
                    num(y.clamp(0.0, 1.0)),
                    num(k.clamp(0.0, 1.0)),
                );
            }
            _ => {
                let mut rgb = [0.0_f32; 3];
                if let Ok(converter) =
                    self.converters
                        .converter(&resolved, &ColorSpace::device_rgb(), paint.params)
                {
                    converter.convert(&paint.components, &mut rgb);
                }
                let _ = writeln!(
                    self.out,
                    "{} {} {} setrgbcolor",
                    num(rgb[0].clamp(0.0, 1.0)),
                    num(rgb[1].clamp(0.0, 1.0)),
                    num(rgb[2].clamp(0.0, 1.0)),
                );
            }
        }
    }

    fn emit_path(&mut self, path: &Path, matrix: Matrix) {
        self.out.push_str("newpath\n");
        for segment in path.segments() {
            match *segment {
                PathSegment::MoveTo(p) => {
                    let q = matrix.transform_point(p);
                    let _ = writeln!(self.out, "{} {} moveto", num(q.x), num(q.y));
                }
                PathSegment::LineTo(p) => {
                    let q = matrix.transform_point(p);
                    let _ = writeln!(self.out, "{} {} lineto", num(q.x), num(q.y));
                }
                PathSegment::CurveTo(c1, c2, end) => {
                    let q1 = matrix.transform_point(c1);
                    let q2 = matrix.transform_point(c2);
                    let qe = matrix.transform_point(end);
                    let _ = writeln!(
                        self.out,
                        "{} {} {} {} {} {} curveto",
                        num(q1.x),
                        num(q1.y),
                        num(q2.x),
                        num(q2.y),
                        num(qe.x),
                        num(qe.y),
                    );
                }
                PathSegment::Close => self.out.push_str("closepath\n"),
            }
        }
    }

    fn emit_stroke_style(&mut self, style: &StrokeStyle) {
        let width = if style.width.is_finite() && style.width >= 0.0 {
            style.width
        } else {
            1.0
        };
        let _ = writeln!(self.out, "{} setlinewidth", num(width));
        let cap = match style.start_cap {
            LineCap::Butt | LineCap::Triangle => 0,
            LineCap::Round => 1,
            LineCap::Square => 2,
        };
        let _ = writeln!(self.out, "{cap} setlinecap");
        let join = match style.join {
            LineJoin::Miter | LineJoin::MiterClip => 0,
            LineJoin::Round => 1,
            LineJoin::Bevel => 2,
        };
        let _ = writeln!(self.out, "{join} setlinejoin");
        let miter = if style.miter_limit.is_finite() && style.miter_limit >= 1.0 {
            style.miter_limit
        } else {
            10.0
        };
        let _ = writeln!(self.out, "{} setmiterlimit", num(miter));
        if style.dashes.is_empty() {
            self.out.push_str("[] 0 setdash\n");
        } else {
            self.out.push('[');
            for (idx, &d) in style.dashes.iter().enumerate() {
                if idx > 0 {
                    self.out.push(' ');
                }
                let _ = write!(self.out, "{}", num(d.max(0.0)));
            }
            let _ = writeln!(self.out, "] {} setdash", num(style.dash_phase));
        }
    }

    fn emit_text_outlines(
        &mut self,
        text: &Text,
        transform: Matrix,
        paint: &Paint,
        stroke: Option<&StrokeStyle>,
    ) -> Result<(), DeviceError> {
        let mut combined = Path::new();
        for span in &text.spans {
            let TextFont::Font(font) = &span.font else {
                continue;
            };
            for glyph in &span.glyphs {
                let Some(id) = glyph.id else { continue };
                let Some(outline) = font.outline(id) else {
                    continue;
                };
                if outline.is_empty() {
                    continue;
                }
                let m = span
                    .glyph_matrix(glyph)
                    .concat(transform)
                    .concat(self.to_eps);
                combined.append(&outline.transformed(m));
            }
        }
        if combined.is_empty() {
            return Ok(());
        }
        self.out.push_str("gsave\n");
        self.emit_paint(paint);
        if let Some(style) = stroke {
            let scale = transform.expansion().max(1e-4);
            let mut scaled = style.clone();
            scaled.width *= scale;
            self.emit_stroke_style(&scaled);
            self.emit_path(&combined, Matrix::IDENTITY);
            self.out.push_str("stroke\n");
        } else {
            self.emit_path(&combined, Matrix::IDENTITY);
            self.out.push_str("fill\n");
        }
        self.out.push_str("grestore\n");
        self.check_limit()
    }

    fn emit_image(
        &mut self,
        image: &Image,
        transform: Matrix,
        params: ColorParams,
    ) -> Result<(), DeviceError> {
        let request = ImageRequest {
            reduce: 0,
            limit: self.context.limits.max_bitmap,
        };
        let raster = image
            .decode(request, &self.context.cancel)
            .map_err(|err| DeviceError::Other(Box::new(err)))?;
        let width = raster.width;
        let height = raster.height;
        if width == 0 || height == 0 {
            return Ok(());
        }
        let comps = usize::from(raster.components).max(1);
        let raw_8: Vec<u8> = match &raster.samples {
            RasterSamples::Eight(bytes) => bytes.clone(),
            RasterSamples::Sixteen(words) => words.iter().map(|&w| (w >> 8) as u8).collect(),
        };
        let stripped = if raster.has_alpha {
            composite_over_white(&raw_8, comps)
        } else {
            raw_8
        };

        let resolved = image
            .color_space()
            .map(|cs| self.defaults.resolve(cs))
            .unwrap_or_else(ColorSpace::device_rgb);
        let (ps_space, decode, pixels) = match resolved.kind() {
            ColorSpaceKind::Gray if comps == 1 => ("Gray", "0 1", stripped),
            ColorSpaceKind::Rgb if comps == 3 => ("RGB", "0 1 0 1 0 1", stripped),
            ColorSpaceKind::Cmyk if comps == 4 => ("CMYK", "0 1 0 1 0 1 0 1", stripped),
            _ => {
                let converter = self
                    .converters
                    .converter(&resolved, &ColorSpace::device_rgb(), params)
                    .map_err(|err| DeviceError::Other(Box::new(err)))?;
                let pixel_count = (width as usize).saturating_mul(height as usize);
                let mut rgb = vec![0_u8; pixel_count.saturating_mul(3)];
                converter.convert_pixels_8(
                    &stripped,
                    &mut rgb,
                    ExtraChannels {
                        source: 0,
                        destination: 0,
                    },
                );
                ("RGB", "0 1 0 1 0 1", rgb)
            }
        };

        let m = transform.concat(self.to_eps);
        let _ = writeln!(
            self.out,
            "gsave\n\
             [{} {} {} {} {} {}] concat\n\
             /Device{ps_space} setcolorspace\n\
             << /ImageType 1 /Width {width} /Height {height} /BitsPerComponent 8\n\
             /Decode [{decode}] /ImageMatrix [{width} 0 0 -{height} 0 {height}]\n\
             /DataSource currentfile /ASCII85Decode filter >> image",
            num(m.a),
            num(m.b),
            num(m.c),
            num(m.d),
            num(m.e),
            num(m.f),
        );
        let mut ascii85 = Vec::new();
        let mut writer = Ascii85Writer::new(&mut ascii85);
        writer.write_all(&pixels)?;
        writer.finish()?;
        self.out.push_str(&String::from_utf8_lossy(&ascii85));
        self.out.push_str("\ngrestore\n");
        self.check_limit()
    }
}

fn composite_over_white(samples: &[u8], comps: usize) -> Vec<u8> {
    let stride = comps + 1;
    let pixels = samples.len() / stride;
    let mut out = Vec::with_capacity(pixels * comps);
    for px in samples.chunks_exact(stride) {
        let alpha = u16::from(px[comps]);
        let inv = 255 - alpha;
        for &c in &px[..comps] {
            let blended = (u16::from(c) * alpha + 255 * inv + 127) / 255;
            out.push(blended as u8);
        }
    }
    out
}

impl Device for EpsVectorDevice<'_> {
    fn event(&mut self, event: &Event) -> Result<(), DeviceError> {
        self.context.cancel.check()?;
        match event {
            Event::SetDefaultColorSpaces(defaults) => {
                self.defaults = Arc::clone(defaults);
            }
            Event::FillPath {
                path,
                rule,
                transform,
                paint,
            } => {
                if path.is_empty() || paint.alpha <= 0.0 {
                    return Ok(());
                }
                self.out.push_str("gsave\n");
                self.emit_paint(paint);
                self.emit_path(path, transform.concat(self.to_eps));
                match rule {
                    FillRule::NonZero => self.out.push_str("fill\n"),
                    FillRule::EvenOdd => self.out.push_str("eofill\n"),
                }
                self.out.push_str("grestore\n");
                self.check_limit()?;
            }
            Event::StrokePath {
                path,
                style,
                transform,
                paint,
            } => {
                if path.is_empty() || paint.alpha <= 0.0 {
                    return Ok(());
                }
                self.out.push_str("gsave\n");
                self.emit_paint(paint);
                if *transform == Matrix::IDENTITY {
                    self.emit_stroke_style(style);
                    self.emit_path(path, self.to_eps);
                } else {
                    let m = transform.concat(self.to_eps);
                    let _ = writeln!(
                        self.out,
                        "[{} {} {} {} {} {}] concat",
                        num(m.a),
                        num(m.b),
                        num(m.c),
                        num(m.d),
                        num(m.e),
                        num(m.f),
                    );
                    self.emit_stroke_style(style);
                    self.emit_path(path, Matrix::IDENTITY);
                }
                self.out.push_str("stroke\n");
                self.out.push_str("grestore\n");
                self.check_limit()?;
            }
            Event::ClipPath {
                path,
                rule,
                transform,
            } => {
                self.out.push_str("gsave\n");
                self.clip_depth += 1;
                self.emit_path(path, transform.concat(self.to_eps));
                match rule {
                    FillRule::NonZero => self.out.push_str("clip newpath\n"),
                    FillRule::EvenOdd => self.out.push_str("eoclip newpath\n"),
                }
                self.check_limit()?;
            }
            Event::PopClip => {
                if self.clip_depth > 0 {
                    self.out.push_str("grestore\n");
                    self.clip_depth -= 1;
                }
            }
            Event::FillText {
                text,
                transform,
                paint,
            } => {
                if paint.alpha > 0.0 {
                    self.emit_text_outlines(text, *transform, paint, None)?;
                }
            }
            Event::StrokeText {
                text,
                style,
                transform,
                paint,
            } => {
                if paint.alpha > 0.0 {
                    self.emit_text_outlines(text, *transform, paint, Some(style))?;
                }
            }
            Event::FillImage {
                image,
                transform,
                alpha,
                params,
            } => {
                if *alpha > 0.0 {
                    self.emit_image(image, *transform, *params)?;
                }
            }
            Event::FillStencil {
                image,
                transform,
                paint,
            } => {
                if paint.alpha > 0.0 {
                    self.emit_image(image, *transform, paint.params)?;
                }
            }
            _ => {}
        }
        Ok(())
    }
}

/// Streams bytes as 7-bit clean ASCII85 lines that never start with `%`.
struct Ascii85Writer<W> {
    out: W,
    pending: Vec<u8>,
}

impl<W: Write> Ascii85Writer<W> {
    const fn new(out: W) -> Self {
        Self {
            out,
            pending: Vec::new(),
        }
    }

    fn write_chunk(out: &mut W, bytes: &[u8]) -> io::Result<()> {
        if bytes.is_empty() {
            return Ok(());
        }
        let encoded = encode_ascii85(bytes);
        let body = encoded.strip_suffix(b"~>").unwrap_or(&encoded);
        if body.first() == Some(&b'%') {
            out.write_all(b" ")?;
        }
        out.write_all(body)
    }

    fn finish(mut self) -> io::Result<()> {
        Self::write_chunk(&mut self.out, &self.pending)?;
        self.out.write_all(b"~>")
    }
}

impl<W: Write> Write for Ascii85Writer<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.pending.extend_from_slice(data);
        let whole = self.pending.len() - self.pending.len() % ASCII85_LINE_BYTES;
        for chunk in self.pending[..whole].as_chunks::<ASCII85_LINE_BYTES>().0 {
            Self::write_chunk(&mut self.out, chunk)?;
            self.out.write_all(b"\n")?;
        }
        self.pending.drain(..whole);
        Ok(data.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use rupdf_core::Point;

    use super::*;
    use crate::picture::tests::two_pixels;
    use crate::raster::tests::half_black;
    use crate::{OutputFormat, WriterOptions, create_writer};

    #[test]
    fn emits_valid_vector_epsf_3_with_exact_bounding_box() {
        let mut page = DisplayList::builder(Rect::new(0.0, 0.0, 200.5, 100.25));
        let mut fill_rect = Path::new();
        fill_rect.rect(Rect::new(10.0, 20.0, 90.0, 60.0));
        page.push(Event::FillPath {
            path: Arc::new(fill_rect),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::rgb(0.25, 0.5, 0.75),
        });
        let mut curve = Path::new();
        curve.move_to(Point::new(10.0, 80.0)).curve_to(
            Point::new(40.0, 10.0),
            Point::new(80.0, 10.0),
            Point::new(120.0, 80.0),
        );
        page.push(Event::StrokePath {
            path: Arc::new(curve),
            style: Arc::new(StrokeStyle {
                width: 2.5,
                start_cap: LineCap::Round,
                join: LineJoin::Bevel,
                dashes: Arc::from([4.0, 2.0]),
                dash_phase: 1.0,
                ..StrokeStyle::default()
            }),
            transform: Matrix::IDENTITY,
            paint: Paint::cmyk(0.0, 1.0, 1.0, 0.0),
        });

        let (sink, buffer) = Sink::memory();
        let mut writer =
            create_writer(OutputFormat::Eps, WriterOptions::default(), sink).expect("eps writer");
        writer.set_info(&DocumentInfo {
            title: Some("Vector Figure\n1".to_owned()),
            ..DocumentInfo::default()
        });
        writer.add_page(&page.finish()).expect("page");
        writer.finish().expect("finish");

        let bytes = buffer.take();
        assert!(
            bytes.iter().all(u8::is_ascii),
            "EPS must be Clean7Bit ASCII"
        );
        let eps = String::from_utf8(bytes).expect("UTF-8");
        assert!(eps.starts_with("%!PS-Adobe-3.0 EPSF-3.0\n"), "{eps}");
        assert!(eps.contains("%%BoundingBox: 0 0 201 101\n"), "{eps}");
        assert!(
            eps.contains("%%HiResBoundingBox: 0 0 200.5 100.25\n"),
            "{eps}"
        );
        assert!(eps.contains("%%Title: Vector Figure?1\n"), "{eps}");
        assert!(!eps.contains("setpagedevice"), "forbidden in EPS: {eps}");
        assert!(eps.contains("0.25 0.5 0.75 setrgbcolor\n"), "{eps}");
        assert!(eps.contains("0 1 1 0 setcmykcolor\n"), "{eps}");
        assert!(eps.contains("2.5 setlinewidth\n"), "{eps}");
        assert!(eps.contains("[4 2] 1 setdash\n"), "{eps}");
        assert!(eps.contains("curveto\n"), "{eps}");
        assert!(eps.contains("fill\n") && eps.contains("stroke\n"), "{eps}");
        assert!(eps.ends_with("%%Trailer\n%%EOF\n"), "{eps}");
    }

    #[test]
    fn embeds_vector_images_and_falls_back_on_transparency() {
        // 1. Opaque image stays in Level 2 vector/image EPS.
        let mut img_page = DisplayList::builder(Rect::new(0.0, 0.0, 80.0, 40.0));
        img_page.push(Event::FillImage {
            image: two_pixels(false, None),
            transform: Matrix::new(80.0, 0.0, 0.0, -40.0, 0.0, 40.0),
            alpha: 1.0,
            params: ColorParams::default(),
        });
        let (sink, buf) = Sink::memory();
        let mut writer =
            create_writer(OutputFormat::Eps, WriterOptions::default(), sink).expect("writer");
        writer.add_page(&img_page.finish()).expect("page");
        writer.finish().expect("finish");
        let eps = String::from_utf8(buf.take()).expect("ASCII");
        assert!(eps.contains("%%LanguageLevel: 2\n"), "{eps}");
        assert!(eps.contains("/ASCII85Decode filter >> image\n"), "{eps}");
        assert!(eps.contains("~>\ngrestore\n"), "{eps}");

        // 2. Translucent shape triggers clean raster EPSF-3.0 fallback.
        let mut alpha_page = DisplayList::builder(Rect::new(0.0, 0.0, 40.0, 20.0));
        let mut rect = Path::new();
        rect.rect(Rect::new(0.0, 0.0, 40.0, 20.0));
        alpha_page.push(Event::FillPath {
            path: Arc::new(rect),
            rule: FillRule::NonZero,
            transform: Matrix::IDENTITY,
            paint: Paint::rgb(1.0, 0.0, 0.0).with_alpha(0.5),
        });
        let (sink2, buf2) = Sink::memory();
        let opts = WriterOptions::parse("resolution=72").expect("opts");
        let mut writer2 = create_writer(OutputFormat::Eps, opts, sink2).expect("writer2");
        writer2.add_page(&alpha_page.finish()).expect("page");
        writer2.finish().expect("finish");
        let eps2 = String::from_utf8(buf2.take()).expect("ASCII");
        assert!(eps2.starts_with("%!PS-Adobe-3.0 EPSF-3.0\n"), "{eps2}");
        assert!(eps2.contains("%%LanguageLevel: 3\n"), "{eps2}");
        assert!(eps2.contains("/FlateDecode filter >> image\n"), "{eps2}");
        assert!(!eps2.contains("setpagedevice"), "{eps2}");
    }

    #[test]
    fn single_stream_refuses_second_eps_page() {
        let (sink, _) = Sink::memory();
        let mut writer =
            create_writer(OutputFormat::Eps, WriterOptions::default(), sink).expect("writer");
        let page = half_black(20.0, 10.0);
        writer.add_page(&page).expect("first page");
        assert!(matches!(
            writer.add_page(&page),
            Err(OutputError::OnePagePerFile)
        ));
    }
}
