use crate::{Aabb, SegmentCollector};

pub enum ReadGlyphOutlineError<Inner> {
    NotFound,
    ShouldRasterize,
    Other(Inner),
}

pub trait FontProvider {
    type GlyphId: Clone;
    type DrawSettings;
    type ReadFontError;

    /// Get the length in font unit corresponding to 1 em.
    ///
    /// # Parameters
    /// - `id`: Identifier of the glyph, may be used if this provider provides more than one font.
    fn length_per_em(&self, id: Self::GlyphId, settings: &Self::DrawSettings) -> f32;

    /// Collect the outline of a glyph.
    ///
    /// # Parameters
    /// - `id`: Identifier of the glyph to collect the outline of.
    /// - `settings`: Outline settings.
    /// - `collector`: Outline segment collector. For each segment of the outline, call the
    ///   corresponding method of `collector`.
    ///
    /// # Errors
    /// - Implementors may error if a glyph is not found, if a glyph doesn't have any outline and
    ///   should be rasterized instead, or any other error when reading font data.
    fn collect_outline<'collect>(
        &self,
        id: Self::GlyphId,
        settings: &Self::DrawSettings,
        collector: &mut SegmentCollector<'collect>,
    ) -> Result<Aabb, ReadGlyphOutlineError<Self::ReadFontError>>;
}

/// Rect in texture space.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphRect {
    pub min_x: usize,
    pub min_y: usize,
    pub max_x: usize,
    pub max_y: usize,
    pub padding_x: usize,
    pub padding_y: usize,
}

pub struct GlyphSize {
    pub(crate) width: usize,
    pub(crate) height: usize,
}

impl GlyphSize {
    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }
}

pub trait TextureWriter {
    /// Allocate a region in the texture for the glyph.
    fn pixels_per_em(&self) -> f32;

    /// Allocate a region in the texture for the glyph.
    fn allocate_glyph(&mut self, size: GlyphSize) -> GlyphRect;

    /// Write color data to a texture.
    fn write_to_texture(&mut self, data: &[u8], rect: GlyphRect);
}
