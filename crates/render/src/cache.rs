//! Results kept for reuse while drawing.

use std::fmt;
use std::sync::Arc;

use rupdf_color::{ColorParams, ColorSpace, DefaultColorSpaces};
use rupdf_core::{Cache, IntRect};
use rupdf_display::{GlyphProgram, Image, ImageFit};

use crate::coverage::Coverage;
use crate::image::Prepared;
use crate::raster::AntiAliasing;
use crate::{Depth, Pixmap};

/// Where a glyph comes from. Both numbers are unique while the entry exists.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum FontKey {
    Font(u64),
    /// Address of a glyph program, which the entry keeps alive.
    Program(usize),
}

/// A glyph at a size and a position between pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct GlyphKey {
    pub(crate) font: FontKey,
    pub(crate) glyph: u32,
    /// Bits of the scaling part of the matrix.
    pub(crate) matrix: [u32; 4],
    pub(crate) phase: (u8, u8),
    pub(crate) mode: AntiAliasing,
    /// Glyph programs around this one, which decide how deep it may nest further ones.
    pub(crate) nesting: usize,
}

/// Coverage storage for a cached glyph mask.
pub(crate) enum MaskData {
    /// Span-encoded coverage for large glyphs or `AnyPartOfPixel` mode.
    Sparse(Coverage),
    /// Tight row-major 8-bit alpha bitmap for small glyphs.
    Dense { area: IntRect, alpha: Box<[u8]> },
}

impl MaskData {
    pub(crate) const fn area(&self) -> IntRect {
        match self {
            Self::Sparse(coverage) => coverage.area(),
            Self::Dense { area, .. } => *area,
        }
    }

    pub(crate) fn bytes(&self) -> usize {
        match self {
            Self::Sparse(coverage) => coverage.bytes(),
            Self::Dense { alpha, .. } => size_of::<Self>() + alpha.len(),
        }
    }
}

pub(crate) struct GlyphMask {
    pub(crate) data: MaskData,
    /// Keeps the address in the key from being used again.
    pub(crate) _owner: Option<Arc<dyn GlyphProgram>>,
}

/// An image, resized and converted for one use.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct ImageKey {
    pub(crate) id: usize,
    pub(crate) size: (u32, u32),
    /// Colors wanted, or `None` for coverage.
    pub(crate) colors: Option<(ColorSpace, ColorSpace, ColorParams)>,
    pub(crate) depth: Depth,
}

/// One period of a pattern as a bitmap.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct CellKey {
    pub(crate) id: u64,
    /// Bits of the matrix, the cell, and the steps.
    pub(crate) geometry: [u32; 12],
    /// Pixels of the bitmap.
    pub(crate) size: (u32, u32),
    pub(crate) space: ColorSpace,
    pub(crate) colorants: usize,
    pub(crate) depth: Depth,
    pub(crate) fit: ImageFit,
    /// Patterns around this one, which decide how deep it may nest further ones.
    pub(crate) nesting: usize,
    /// Address of the default color spaces, which the entry keeps alive; 0 for none.
    pub(crate) defaults: usize,
}

pub(crate) struct Cell {
    pub(crate) pixmap: Pixmap,
    /// Keeps the address in the key from being used again.
    pub(crate) _defaults: Option<Arc<DefaultColorSpaces>>,
}

/// Number of slots in a device-local direct-mapped L1 glyph mask cache.
const L1_GLYPH_SLOTS: usize = 2048;

/// Small non-locking per-device L1 cache of recently used glyph masks.
#[derive(Default)]
pub(crate) struct GlyphL1 {
    slots: Vec<Option<(GlyphKey, Arc<GlyphMask>)>>,
}

impl fmt::Debug for GlyphL1 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GlyphL1")
            .field("allocated", &!self.slots.is_empty())
            .finish_non_exhaustive()
    }
}

impl GlyphL1 {
    pub(crate) const fn new() -> Self {
        Self { slots: Vec::new() }
    }

    #[inline]
    pub(crate) fn get(&self, key: &GlyphKey) -> Option<&GlyphMask> {
        let entry = self.slots.get(l1_slot(key))?.as_ref()?;
        if entry.0 == *key {
            Some(&entry.1)
        } else {
            None
        }
    }

    pub(crate) fn insert(&mut self, key: GlyphKey, mask: Arc<GlyphMask>) {
        if self.slots.is_empty() {
            self.slots.resize_with(L1_GLYPH_SLOTS, || None);
        }
        self.slots[l1_slot(&key)] = Some((key, mask));
    }
}

#[inline]
fn l1_slot(key: &GlyphKey) -> usize {
    let font_bits = match key.font {
        FontKey::Font(id) => id,
        FontKey::Program(addr) => addr as u64,
    };
    let mut h = font_bits.wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ u64::from(key.glyph).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ ((u64::from(key.phase.0) << 4) | u64::from(key.phase.1))
            .wrapping_mul(0x94D0_49BB_1331_11EB)
        ^ (u64::from(key.matrix[0]) ^ u64::from(key.matrix[3]).rotate_left(16));
    h ^= h >> 33;
    h = h.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    h ^= h >> 33;
    (h as usize) & (L1_GLYPH_SLOTS - 1)
}

/// Caches shared by all threads that draw with the same options.
#[derive(Debug)]
pub(crate) struct RenderCache {
    pub(crate) glyphs: Cache<GlyphKey, GlyphMask>,
    pub(crate) images: Cache<ImageKey, Prepared>,
    pub(crate) cells: Cache<CellKey, Cell>,
    /// Bitmap glyphs as images, so that `images` recognizes them.
    pub(crate) glyph_images: Cache<(u64, u32), Image>,
}

impl RenderCache {
    /// Splits `max_bytes` between the caches; images are by far the largest.
    pub(crate) fn new(max_bytes: usize) -> Self {
        Self {
            glyphs: Cache::new(max_bytes / 8),
            images: Cache::new(max_bytes / 2),
            cells: Cache::new(max_bytes / 4),
            glyph_images: Cache::new(max_bytes / 8),
        }
    }
}
