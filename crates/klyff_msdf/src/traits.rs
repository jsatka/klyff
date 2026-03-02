//! Traits that users must implement and related data types.

use crate::{Aabb, SegmentCollector};

pub enum ReadGlyphOutlineError<Inner> {
    NotFound,
    ShouldRasterize,
    Other(Inner),
}

/// Represents font data sources.
pub trait FontProvider {
    /// Identifier of a single glyph.
    type GlyphId: Clone;

    /// Caller supplied parameters that influence how metrics and outlines are produced.
    type DrawSettings;

    /// Provider-specific error when font data can not be decoded.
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
    /// # Returns
    /// The bounding box of the glyph in font units, if operation is successful.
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

/// Region of a texture atlas.
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct GlyphRect {
    /// Minimum x value of the region.
    pub min_x: usize,
    /// Minimum y value of the region.
    pub min_y: usize,
    /// Maximum x value of the region.
    pub max_x: usize,
    /// Maximum y value of the region.
    pub max_y: usize,
    /// Padding of the region in the x axis. Must be smaller than (`max_x` - `min_x`) / 2
    pub padding_x: usize,
    /// Padding of the region in the y axis. Must be smaller than (`max_y` - `min_y`) / 2
    pub padding_y: usize,
    /// Id of the atlas, if there are multiple atlases.
    pub atlas_id: usize,
}

/// Contains sizing information of a glyph.
pub struct GlyphSize {
    pub(crate) em_size: f32,
    pub(crate) height: f32,
    pub(crate) width: f32,
    pub(crate) closest_non_intesecting_dist: f32,
}

impl GlyphSize {
    /// Width of the glyph, in em.
    pub fn width_em(&self) -> f32 {
        self.width / self.em_size
    }

    /// Height of the glyph, in em.
    pub fn height_em(&self) -> f32 {
        self.height / self.em_size
    }

    /// Length in font unit corresponding to 1em.
    pub fn font_unit_length_per_em(&self) -> f32 {
        self.em_size
    }

    /// Closest distance between two segments of the glyph that don't intersect, in em.
    ///
    /// You may decide to allocate a larger region to a glyph if this distance is small,
    /// since a smaller distance indicates finer details.
    pub fn closest_non_intesecting_dist_em(&self) -> f32 {
        self.closest_non_intesecting_dist / self.em_size
    }
}

/// Manager of texture atlases.
pub trait TextureWriter {
    /// Allocate a rectangular region in the atlas for a single glyph.
    ///
    /// The returned glyph rect describes the region within the atlas at which the glyph should be
    /// drawn to.
    ///
    /// Note that there are no mechanism for distinguishing glyphs that are already written into
    /// the atlas in this trait. The caller to [`super::MsdfGenerator`] is responsible for checking
    /// if a glyph is already in the atlas themselves.
    ///
    /// The implementor of this trait can choose to evict unused glyph, or using multiple atlas on
    /// their own.
    ///
    /// # Parameters:
    /// - `size`: Contains sizing information of the glyph to allocate for.
    ///
    /// # Returns:
    /// - A [`GlyphRect`] representing the allocated region of the atlas.
    fn allocate_glyph(&mut self, size: GlyphSize) -> GlyphRect;

    /// Upload raw pixel data to an allocated region of the texture atlas.
    ///
    /// # Parameters:
    /// - `data`: Tightly packed, row-major byte slice of pixel data.
    ///   Indexed by (x + y * width) * color_channel_num, where color_channel_num is 3 for MSDF
    ///   and 4 for MTSDF.
    /// - `rect`: The allocated region of the atlas to write to.
    fn write_to_texture(&mut self, data: &[u8], rect: GlyphRect);
}
