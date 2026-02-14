mod bvh;
mod grid;
mod math_curve;
mod math_segment;
mod msdf;
mod segment;
mod skrifa;

pub use math_segment::Aabb;
pub use segment::{SegmentCollectionResult, SegmentCollector};

use bvh::BvhNode;
use math_segment::Segment;

/// MSDF texture generator.
///
/// To avoid reallocation, create one instance and reuse for all glyphs' texture generation.
#[derive(Default)]
pub struct MsdfGenerator {
    cached_segment_vec: Vec<Segment>,
    cached_nodes: Vec<BvhNode>,
}

impl MsdfGenerator {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            cached_segment_vec: vec![],
            cached_nodes: vec![],
        }
    }

    /// Generate MSDF for a glyph.
    ///
    /// # Parameters
    /// - `provider`: An implementer of [`FontProvider`] that provides the glyph's outline data.
    /// - `id`: Identifier of the glyph.
    /// - `draw_settings`: Settings to pass to `provider`.
    /// - `writer`: Implementer of [`TextureWriterMsdf`] that will receive the generated MSDF
    ///   data to write to a texture.
    ///
    /// # Errors:
    /// This method errors when the outline can not be generated, either because the glyph is not
    /// found in the font, or it does not have an outline and can not be rendered with MSDF. You
    /// can choose to rasterize glyphs without outlines instead.
    pub fn generate_msdf<Provider: FontProvider>(
        &mut self,
        provider: &mut Provider,
        id: Provider::GlyphId,
        draw_settings: Provider::DrawSettings,
        writer: &mut impl TextureWriterMsdf,
    ) -> Result<(), ReadGlyphOutlineError<Provider::ReadFontError>> {
        self.cached_segment_vec.clear();

        let em_size = provider.length_per_em(id.clone(), &draw_settings);
        let pixel_per_em = writer.pixels_per_em();

        let mut collector =
            SegmentCollector::new(&mut self.cached_segment_vec, em_size / pixel_per_em);
        provider.collect_outline(id, &draw_settings, &mut collector)?;
        let Some(bound) = collector.finish().bound else {
            return Err(ReadGlyphOutlineError::EmptyOutline);
        };

        let px_per_font_unit = pixel_per_em / em_size;
        let bound_size = bound.max - bound.min;
        let pixel_width = (bound_size.x * px_per_font_unit).round() as usize;
        let pixel_height = (bound_size.y * px_per_font_unit).round() as usize;
        let rect = writer.allocate_glyph(pixel_width, pixel_height);

        self.cached_nodes.clear();
        self.cached_nodes.reserve(self.cached_segment_vec.len() * 2);
        bvh::build_bvh(&mut self.cached_segment_vec, &mut self.cached_nodes);
        for x in 0..rect.size_x {
            let xt = (x as f32 + 0.5) / rect.size_x as f32;
            let xbound = bound.min.x + bound_size.x * xt;
            for y in 0..rect.size_y {
                let yt = (y as f32 + 0.5) / rect.size_y as f32;
                let ybound = bound.min.y + bound_size.y * yt;
                let pos = glam::vec2(xbound, ybound);
                let color =
                    msdf::msdf_bvh(pos, &self.cached_segment_vec, &self.cached_nodes, em_size);
                writer.write_to_pixel(x, y, color);
            }
        }

        Ok(())
    }

    /// Generate MTSDF for a glyph.
    ///
    /// # Parameters
    /// - `provider`: An implementer of [`FontProvider`] that provides the glyph's outline data.
    /// - `id`: Identifier of the glyph.
    /// - `draw_settings`: Settings to pass to `provider`.
    /// - `writer`: Implementer of [`TextureWriterMtsdf`] that will receive the generated MTSDF
    ///   data to write to a texture.
    ///
    /// # Errors:
    /// This method errors when the outline can not be generated, either because the glyph is not
    /// found in the font, or it does not have an outline and can not be rendered with MTSDF. You
    /// can choose to rasterize glyphs without outlines instead.
    pub fn generate_mtsdf<Provider: FontProvider>(
        &mut self,
        provider: &mut Provider,
        id: Provider::GlyphId,
        draw_settings: Provider::DrawSettings,
        writer: &mut impl TextureWriterMtsdf,
    ) -> Result<(), ReadGlyphOutlineError<Provider::ReadFontError>> {
        self.cached_segment_vec.clear();

        let em_size = provider.length_per_em(id.clone(), &draw_settings);
        let pixel_per_em = writer.pixels_per_em();

        let mut collector =
            SegmentCollector::new(&mut self.cached_segment_vec, em_size / pixel_per_em);
        provider.collect_outline(id, &draw_settings, &mut collector)?;
        let Some(bound) = collector.finish().bound else {
            return Err(ReadGlyphOutlineError::EmptyOutline);
        };

        let px_per_font_unit = pixel_per_em / em_size;
        let bound_size = bound.max - bound.min;
        let pixel_width = (bound_size.x * px_per_font_unit).round() as usize;
        let pixel_height = (bound_size.y * px_per_font_unit).round() as usize;
        let rect = writer.allocate_glyph(pixel_width, pixel_height);

        for x in rect.padding_x..(rect.size_x - rect.padding_x) {
            let xt = (x as f32 + 0.5) / rect.size_x as f32;
            let xbound = bound.min.x + bound_size.x * xt;
            for y in rect.padding_y..(rect.size_y - rect.padding_y) {
                let yt = (y as f32 + 0.5) / rect.size_y as f32;
                let ybound = bound.min.y + bound_size.y * yt;
                let pos = glam::vec2(xbound, ybound);
                let color =
                    msdf::mtsdf_bvh(pos, &self.cached_segment_vec, &self.cached_nodes, em_size);
                writer.write_to_pixel(x, y, color);
            }
        }

        Ok(())
    }
}

/// Rect in texture space.
pub struct GlyphRect {
    pub size_x: usize,
    pub size_y: usize,
    pub padding_x: usize,
    pub padding_y: usize,
}

/// Result of glyph outline collection from font data.
pub struct GlyphOutlineInfo<'a> {
    collector: SegmentCollector<'a>,
    em_size: f32,
}
impl<'a> GlyphOutlineInfo<'a> {
    /// Create the instance.
    ///
    /// # Parameters
    /// - `collector`: The segment collector instance.
    /// - `em_size`: The size in font unit that corresponds to 1 em.
    pub fn new(collector: SegmentCollector<'a>, em_size: f32) -> Self {
        Self { collector, em_size }
    }
}

pub trait FontProvider {
    type GlyphId: Clone;
    type DrawSettings;
    type ReadFontError;

    /// Get the length in font unit corresponding to 1 em width.
    ///
    /// # Parameters
    /// - `id`: Identifier of the glyph, may be used if this provider provides more than one font.
    fn length_per_em(&mut self, id: Self::GlyphId, settings: &Self::DrawSettings) -> f32;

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
        &mut self,
        id: Self::GlyphId,
        settings: &Self::DrawSettings,
        collector: &mut SegmentCollector<'collect>,
    ) -> Result<(), ReadGlyphOutlineError<Self::ReadFontError>>;
}

pub enum ReadGlyphOutlineError<Inner> {
    NotFound,
    EmptyOutline,
    ShouldRasterize,
    Other(Inner),
}

pub trait TextureWriterMsdf {
    fn pixels_per_em(&self) -> f32;

    /// Allocate a region in the texture for the glyph.
    fn allocate_glyph(&mut self, width: usize, height: usize) -> GlyphRect;

    /// Write color data to a pixel of the texture.
    fn write_to_pixel(&mut self, x: usize, y: usize, color: [u8; 3]);
}

pub trait TextureWriterMtsdf {
    fn pixels_per_em(&self) -> f32;

    /// Allocate a region in the texture for the glyph.
    fn allocate_glyph(&mut self, width: usize, height: usize) -> GlyphRect;

    /// Write color data to a pixel of the texture.
    fn write_to_pixel(&mut self, x: usize, y: usize, color: [u8; 4]);
}
