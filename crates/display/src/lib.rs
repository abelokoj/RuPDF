//! Drawing events, the devices that receive them, and recorded display lists.
//!
//! Interpreters turn pages into [`Event`]s. Anything that consumes pages (the rasterizer, text
//! extraction, output writers) implements [`Device`]. A [`DisplayList`] records events so that
//! several threads can replay one page at the same time.

mod bounds;
mod device;
mod document;
mod event;
mod image;
mod list;
mod paint;
mod shading;
mod structure;
mod text;
mod trace;

pub use bounds::BoundsDevice;
pub use device::{Device, DeviceError, TeeDevice};
pub use document::{
    DEFAULT_MAX_CHARS, DEFAULT_MAX_EVENTS, DEFAULT_MAX_FORM_EXPANSIONS,
    DEFAULT_MAX_NESTED_FORM_EXPANSIONS, Destination, DestinationView, Layout, Link, LinkTarget,
    MetadataKey, OutlineItem, PageError, PageOptions, PageParts, PagedDocument, Usage,
};

/// Alias for [`PageOptions`] controlling page interpretation and [`DisplayList`] construction.
pub type DisplayOptions = PageOptions;
pub use event::{
    Backdrop, Event, Group, ImageFit, Mask, MaskKind, MetatextKind, RenderHints, Tile,
};
pub use image::{
    EncodedImage, EncodedKind, Image, ImageKind, ImageRequest, ImageSource, ImageSourceError,
    Interpolation, PackedBitmap, Raster, RasterSamples,
};
pub use list::{DisplayList, DisplayListBuilder, ReplayOptions};
pub use paint::{BlendMode, FillRule, LineCap, LineJoin, Paint, StrokeStyle};
pub use shading::{ColorFunction, Mesh, MeshPart, MeshVertex, Shading, ShadingKind};
pub use structure::{ListNumbering, StructureAttributes, StructureRole, TableScope};
pub use text::{GlyphDrawing, GlyphProgram, Text, TextFont, TextGlyph, TextSpan};
pub use trace::TraceDevice;

const _: () = {
    const fn assert_shared<T: Send + Sync>() {}
    assert_shared::<DisplayList>();
    assert_shared::<Event>();
    assert_shared::<Image>();
    assert_shared::<PageOptions>();
    assert_shared::<Shading>();
    assert_shared::<StructureAttributes>();
    assert_shared::<Text>();
};
