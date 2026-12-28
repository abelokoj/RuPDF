//! Colors on their way into a layer.

use std::sync::Arc;

use rupdf_color::{
    ColorError, ColorParams, ColorSpace, ColorSpaceKind, ComponentMask, Converter, Destination,
    ExtraChannels, Overprint, PaintSource, SeparationConverter, Separations, overprint_mask,
};

use crate::blend::Polarity;
use crate::pixmap::MAX_COLORANTS;
use crate::sample::Sample;
use crate::{AlphaChannel, Depth, PixelFormat, PixmapError};

/// The colorants of a layer: process components and spot colors.
#[derive(Debug, Clone)]
pub(crate) struct Inks {
    pub(crate) space: ColorSpace,
    pub(crate) polarity: Polarity,
    /// Which spot colors have a channel, are turned off, or are mixed from process colors.
    separations: Separations,
    spots: Arc<[String]>,
}

/// Whether pages can be drawn directly in a color space.
pub(crate) fn can_draw_in(space: &ColorSpace) -> bool {
    space.kind() != ColorSpaceKind::Bgr && Polarity::of(space).is_some()
}

impl Inks {
    pub(crate) fn new(space: &ColorSpace, separations: Separations) -> Result<Self, PixmapError> {
        let polarity = Polarity::of(space).ok_or(PixmapError::UnsupportedSpace)?;
        let spots: Arc<[String]> = separations
            .spots()
            .map(|spot| spot.name().to_owned())
            .collect();
        if !can_draw_in(space) {
            return Err(PixmapError::UnsupportedSpace);
        }
        if space.components() + spots.len() > MAX_COLORANTS {
            return Err(PixmapError::TooManyColorants);
        }
        Ok(Self {
            space: space.clone(),
            polarity,
            separations,
            spots,
        })
    }

    /// The same spot colors with other process colors.
    pub(crate) fn with_space(&self, space: &ColorSpace) -> Result<Self, PixmapError> {
        Self::new(space, self.separations.clone())
    }

    pub(crate) fn process(&self) -> usize {
        self.space.components()
    }

    pub(crate) fn colorants(&self) -> usize {
        self.space.components() + self.spots.len()
    }

    pub(crate) fn format(&self, alpha: AlphaChannel, depth: Depth) -> PixelFormat {
        PixelFormat {
            space: self.space.clone(),
            spots: Arc::clone(&self.spots),
            alpha,
            depth,
        }
    }

    /// Prepares the conversion of colors in `source` to these colorants.
    pub(crate) fn link(
        &self,
        source: &ColorSpace,
        params: ColorParams,
    ) -> Result<Link, ColorError> {
        if self.separations.is_empty() {
            Converter::new(source, &self.space, params).map(Link::Process)
        } else {
            self.separations
                .converter(source, &self.space, params)
                .map(Link::Inks)
        }
    }

    /// The colorants that painting `color` changes.
    fn written(
        &self,
        link: &Link,
        source: &ColorSpace,
        color: &[f32],
        overprint: Overprint,
    ) -> ComponentMask {
        match link {
            Link::Process(_) => {
                let destination = Destination {
                    process: &self.space,
                    spots: &self.spots,
                };
                overprint_mask(
                    source,
                    color,
                    PaintSource::CurrentColor,
                    &destination,
                    overprint,
                )
            }
            Link::Inks(converter) => converter.mask(color, PaintSource::CurrentColor, overprint),
        }
    }

    /// The colorants that images and shadings change.
    pub(crate) fn written_by_samples(
        &self,
        link: &Link,
        source: &ColorSpace,
        overprint: Overprint,
    ) -> ComponentMask {
        // The mask of sampled colors does not depend on their values.
        let color = source.default_color();
        match link {
            Link::Process(_) => {
                let destination = Destination {
                    process: &self.space,
                    spots: &self.spots,
                };
                overprint_mask(
                    source,
                    &color,
                    PaintSource::Sampled,
                    &destination,
                    overprint,
                )
            }
            Link::Inks(converter) => converter.mask(&color, PaintSource::Sampled, overprint),
        }
    }

    /// Fast lock-free conversion for common device spaces without spot colors.
    pub(crate) fn solid_fast(
        &self,
        source: &ColorSpace,
        color: &[f32],
        alpha: f32,
        overprint: Overprint,
        depth: Depth,
    ) -> Option<Solid> {
        if !self.separations.is_empty() {
            return None;
        }
        let at = |i: usize| clean_unit(color.get(i).copied().unwrap_or(0.0));
        match (source.kind(), self.space.kind()) {
            (ColorSpaceKind::Rgb, ColorSpaceKind::Rgb) => {
                let unit = [at(0), at(1), at(2)];
                Some(Solid::new(&unit, alpha, ComponentMask::first(3), depth))
            }
            (ColorSpaceKind::Gray, ColorSpaceKind::Rgb) => {
                let g = at(0);
                let unit = [g, g, g];
                Some(Solid::new(&unit, alpha, ComponentMask::first(3), depth))
            }
            (ColorSpaceKind::Gray, ColorSpaceKind::Gray) => {
                let unit = [at(0)];
                Some(Solid::new(&unit, alpha, ComponentMask::first(1), depth))
            }
            (ColorSpaceKind::Cmyk, ColorSpaceKind::Cmyk) => {
                let unit = [at(0), at(1), at(2), at(3)];
                let written = if overprint == Overprint::OnPreserveZero {
                    let mut mask = ComponentMask::NONE;
                    for (i, &ink) in unit.iter().enumerate() {
                        if ink > 0.0 {
                            mask |= ComponentMask::single(i);
                        }
                    }
                    mask
                } else {
                    ComponentMask::first(4)
                };
                Some(Solid::new(&unit, alpha, written, depth))
            }
            (ColorSpaceKind::Gray, ColorSpaceKind::Cmyk) => {
                let unit = [0.0, 0.0, 0.0, 1.0 - at(0)];
                Some(Solid::new(&unit, alpha, ComponentMask::first(4), depth))
            }
            _ => None,
        }
    }

    /// Converts a color using an already-prepared conversion link.
    pub(crate) fn solid_with_link(
        &self,
        link: &Link,
        source: &ColorSpace,
        color: &[f32],
        alpha: f32,
        overprint: Overprint,
        depth: Depth,
    ) -> Solid {
        let colorants = self.colorants();
        let mut unit = [0.0_f32; MAX_COLORANTS];
        link.convert(color, &mut unit[..colorants]);
        let written = self.written(link, source, color, overprint);
        Solid::new(&unit[..colorants], alpha, written, depth)
    }

    /// Converts a color for painting.
    #[cfg(test)]
    pub(crate) fn solid(
        &self,
        source: &ColorSpace,
        color: &[f32],
        alpha: f32,
        params: ColorParams,
        depth: Depth,
    ) -> Result<Solid, ColorError> {
        if let Some(solid) = self.solid_fast(source, color, alpha, params.overprint, depth) {
            return Ok(solid);
        }
        let link = self.link(source, params)?;
        Ok(self.solid_with_link(&link, source, color, alpha, params.overprint, depth))
    }
}

fn clean_unit(value: f32) -> f32 {
    if value.is_nan() {
        0.0
    } else {
        value.clamp(0.0, 1.0)
    }
}

/// Converts colors to the colorants of a layer.
#[derive(Debug, Clone)]
pub(crate) enum Link {
    /// To process components only.
    Process(Converter),
    /// To process components and spot colors.
    Inks(SeparationConverter),
}

impl Link {
    pub(crate) fn convert(&self, color: &[f32], out: &mut [f32]) {
        match self {
            Self::Process(converter) => converter.convert(color, out),
            Self::Inks(converter) => converter.convert(color, out),
        }
    }

    /// Converts straight pixels of `source` to straight pixels with `colorants` samples.
    ///
    /// Both kinds of pixel may be followed by one more sample, which is copied.
    pub(crate) fn convert_samples<S: Sample>(
        &self,
        source: &ColorSpace,
        input: &[S],
        output: &mut [S],
        colorants: usize,
        has_alpha: bool,
    ) {
        let extra = usize::from(has_alpha);
        match self {
            Self::Process(converter) => {
                let extra = ExtraChannels {
                    source: extra,
                    destination: extra,
                };
                S::convert(converter, input, output, extra);
            }
            Self::Inks(converter) => {
                let components = source.components();
                let is_index = source.kind() == ColorSpaceKind::Indexed;
                let ranges: Vec<(f32, f32)> = (0..components)
                    .map(|c| {
                        if is_index {
                            (0.0, S::SCALE)
                        } else {
                            source.component_range(c)
                        }
                    })
                    .collect();
                let mut color = vec![0.0; components];
                let mut result = vec![0.0; colorants];
                let mut last: Option<&[S]> = None;
                let pixels = input
                    .chunks_exact(components + extra)
                    .zip(output.chunks_exact_mut(colorants + extra));
                for (from, to) in pixels {
                    let (own, rest) = from.split_at(components);
                    if last != Some(own) {
                        for ((value, sample), (low, high)) in color.iter_mut().zip(own).zip(&ranges)
                        {
                            *value = low + (high - low) * sample.to_unit();
                        }
                        converter.convert(&color, &mut result);
                        last = Some(own);
                    }
                    let (new, new_rest) = to.split_at_mut(colorants);
                    for (sample, value) in new.iter_mut().zip(&result) {
                        *sample = S::from_unit(*value);
                    }
                    new_rest.copy_from_slice(rest);
                }
            }
        }
    }

    /// Converts straight opaque pixels of `source` into straight pixels with `colorants`
    /// colorants followed by full alpha (`S::MAX`).
    pub(crate) fn convert_samples_opaque<S: Sample>(
        &self,
        source: &ColorSpace,
        input: &[S],
        output: &mut [S],
        colorants: usize,
    ) {
        match self {
            Self::Process(converter) => {
                let extra = ExtraChannels {
                    source: 0,
                    destination: 1,
                };
                S::convert(converter, input, output, extra);
            }
            Self::Inks(converter) => {
                let components = source.components();
                let is_index = source.kind() == ColorSpaceKind::Indexed;
                let ranges: Vec<(f32, f32)> = (0..components)
                    .map(|c| {
                        if is_index {
                            (0.0, S::SCALE)
                        } else {
                            source.component_range(c)
                        }
                    })
                    .collect();
                let mut color = vec![0.0; components];
                let mut result = vec![0.0; colorants];
                let mut last: Option<&[S]> = None;
                let pixels = input
                    .chunks_exact(components)
                    .zip(output.chunks_exact_mut(colorants + 1));
                for (from, to) in pixels {
                    if last != Some(from) {
                        for ((value, sample), (low, high)) in
                            color.iter_mut().zip(from).zip(&ranges)
                        {
                            *value = low + (high - low) * sample.to_unit();
                        }
                        converter.convert(&color, &mut result);
                        last = Some(from);
                    }
                    let (new, alpha) = to.split_at_mut(colorants);
                    for (sample, value) in new.iter_mut().zip(&result) {
                        *sample = S::from_unit(*value);
                    }
                    alpha[0] = S::MAX;
                }
            }
        }
    }
}

/// Inline storage for small straight colorant vectors, avoiding heap allocations on common spaces.
#[derive(Debug, Clone)]
enum SolidUnit {
    Inline([f32; 4], u8),
    Heap(Box<[f32]>),
}

impl SolidUnit {
    fn from_slice(values: &[f32]) -> Self {
        if values.len() <= 4 {
            let mut arr = [0.0_f32; 4];
            arr[..values.len()].copy_from_slice(values);
            Self::Inline(arr, values.len() as u8)
        } else {
            Self::Heap(values.into())
        }
    }

    fn as_slice(&self) -> &[f32] {
        match self {
            Self::Inline(arr, len) => &arr[..usize::from(*len)],
            Self::Heap(slice) => slice,
        }
    }
}

/// Inline storage for one premultiplied solid pixel (colorants plus alpha).
#[derive(Debug, Clone, PartialEq, Eq)]
enum SolidPixel {
    EightInline([u8; 8], u8),
    EightHeap(Box<[u8]>),
    SixteenInline([u16; 8], u8),
    SixteenHeap(Box<[u16]>),
}

/// One color, ready to paint.
#[derive(Debug, Clone)]
pub(crate) struct Solid {
    /// Straight colorants from 0 to 1.
    unit: SolidUnit,
    pub(crate) alpha: f32,
    /// One premultiplied pixel, with alpha last.
    pixel: SolidPixel,
    /// The colorants that change.
    pub(crate) written: ComponentMask,
}

impl Solid {
    pub(crate) fn new(unit: &[f32], alpha: f32, written: ComponentMask, depth: Depth) -> Self {
        // NaN counts as opaque, like a missing value.
        let alpha = if alpha.is_nan() {
            1.0
        } else {
            alpha.clamp(0.0, 1.0)
        };
        let len = unit.len() + 1;
        let pixel = match depth {
            Depth::Eight => {
                let alpha_sample = u8::from_unit(alpha);
                if len <= 8 {
                    let mut buf = [0_u8; 8];
                    for (dst, &value) in buf[..unit.len()].iter_mut().zip(unit) {
                        *dst = u8::from_unit(value).mul(alpha_sample);
                    }
                    buf[unit.len()] = alpha_sample;
                    SolidPixel::EightInline(buf, len as u8)
                } else {
                    let mut buf = Vec::with_capacity(len);
                    buf.extend(
                        unit.iter()
                            .map(|&value| u8::from_unit(value).mul(alpha_sample)),
                    );
                    buf.push(alpha_sample);
                    SolidPixel::EightHeap(buf.into_boxed_slice())
                }
            }
            Depth::Sixteen => {
                let alpha_sample = u16::from_unit(alpha);
                if len <= 8 {
                    let mut buf = [0_u16; 8];
                    for (dst, &value) in buf[..unit.len()].iter_mut().zip(unit) {
                        *dst = u16::from_unit(value).mul(alpha_sample);
                    }
                    buf[unit.len()] = alpha_sample;
                    SolidPixel::SixteenInline(buf, len as u8)
                } else {
                    let mut buf = Vec::with_capacity(len);
                    buf.extend(
                        unit.iter()
                            .map(|&value| u16::from_unit(value).mul(alpha_sample)),
                    );
                    buf.push(alpha_sample);
                    SolidPixel::SixteenHeap(buf.into_boxed_slice())
                }
            }
        };
        Self {
            unit: SolidUnit::from_slice(unit),
            alpha,
            pixel,
            written,
        }
    }

    /// Straight colorants from 0 to 1.
    pub(crate) fn unit(&self) -> &[f32] {
        self.unit.as_slice()
    }

    /// Premultiplied 8-bit pixel samples (empty for 16-bit solids).
    pub(crate) fn pixel_8(&self) -> &[u8] {
        match &self.pixel {
            SolidPixel::EightInline(buf, len) => &buf[..usize::from(*len)],
            SolidPixel::EightHeap(buf) => buf,
            SolidPixel::SixteenInline(..) | SolidPixel::SixteenHeap(_) => &[],
        }
    }

    /// Premultiplied 16-bit pixel samples (empty for 8-bit solids).
    pub(crate) fn pixel_16(&self) -> &[u16] {
        match &self.pixel {
            SolidPixel::SixteenInline(buf, len) => &buf[..usize::from(*len)],
            SolidPixel::SixteenHeap(buf) => buf,
            SolidPixel::EightInline(..) | SolidPixel::EightHeap(_) => &[],
        }
    }

    /// Whether painting this changes nothing.
    pub(crate) fn is_invisible(&self) -> bool {
        self.alpha <= 0.0 || self.written.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use rupdf_color::{SeparationBehavior, TintTransform};

    use super::*;

    struct Gold;

    impl TintTransform for Gold {
        fn eval(&self, input: &[f32], output: &mut [f32]) {
            let amount = input.first().copied().unwrap_or(0.0);
            for (o, full) in output.iter_mut().zip([0.0, 0.2, 0.8, 0.0]) {
                *o = amount * full;
            }
        }
    }

    fn gold() -> ColorSpace {
        ColorSpace::separation(
            vec![String::from("Gold")],
            ColorSpace::device_cmyk(),
            Arc::new(Gold),
        )
    }

    #[test]
    fn spot_colors_get_their_own_channel() {
        let mut separations = Separations::new();
        separations.add_space(&gold(), SeparationBehavior::Spot);
        let inks = Inks::new(&ColorSpace::device_cmyk(), separations).expect("CMYK");
        assert_eq!(inks.colorants(), 5);
        let params = ColorParams {
            overprint: Overprint::On,
            ..ColorParams::default()
        };
        let solid = inks
            .solid(&gold(), &[0.5], 1.0, params, Depth::Eight)
            .expect("known spaces");
        assert_eq!(solid.pixel_8(), &[0, 0, 0, 0, 128, 255]);
        assert_eq!(solid.written, ComponentMask::single(4));
        let link = inks.link(&gold(), params).expect("known spaces");
        let mut out = [9_u8; 12];
        link.convert_samples(&gold(), &[255, 7, 0, 8], &mut out, 5, true);
        assert_eq!(out, [0, 0, 0, 0, 255, 7, 0, 0, 0, 0, 0, 8]);
    }

    #[test]
    fn unusable_spaces_are_refused() {
        let lab = ColorSpace::lab([0.96, 1.0, 0.82], [0.0; 3], [-100.0, 100.0, -100.0, 100.0]);
        for space in [lab, ColorSpace::device_bgr(), gold()] {
            assert!(Inks::new(&space, Separations::new()).is_err());
        }
    }

    #[test]
    fn alpha_is_cleaned() {
        let solid = |alpha| Solid::new(&[1.0], alpha, ComponentMask::first(1), Depth::Eight);
        assert!(solid(-3.0).is_invisible());
        assert_eq!(solid(f32::NAN).pixel_8(), &[255, 255]);
        assert_eq!(solid(0.5).pixel_8(), &[128, 128]);
    }
}
