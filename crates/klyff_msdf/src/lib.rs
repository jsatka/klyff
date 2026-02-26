mod bvh;
mod math_curve;
mod math_segment;
mod msdf;
mod polygon_clipping;
mod segment;
mod skrifa;
mod traits;

pub use math_segment::Aabb;
pub use msdf::median;
pub use segment::SegmentCollector;
pub use traits::{FontProvider, GlyphRect, GlyphSize, ReadGlyphOutlineError, TextureWriter};

use bvh::BvhNode;
use math_segment::Segment;

#[cfg(feature = "skrifa")]
pub use skrifa::SkrifaFontProvider;

use crate::polygon_clipping::IntersectRemoveState;

/// MSDF texture generator.
///
/// To avoid reallocation, create one instance and reuse for all glyphs' texture generation.
// #[derive(Default)]
pub struct MsdfGenerator {
    cached_segment_vec: Vec<Segment>,
    cached_nodes: Vec<BvhNode>,
    cached_color: Vec<u8>,
    intersect_remove_state: IntersectRemoveState,
    last_rect: GlyphRect,
    last_bound: Aabb,
}

impl MsdfGenerator {
    /// Create a new instance.
    pub fn new() -> Self {
        Self {
            cached_segment_vec: vec![],
            cached_nodes: vec![],
            cached_color: vec![],
            intersect_remove_state: Default::default(),
            last_rect: GlyphRect::default(),
            last_bound: Aabb::new(0., 0., 0., 0.),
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
        provider: &Provider,
        id: Provider::GlyphId,
        draw_settings: Provider::DrawSettings,
        writer: &mut impl TextureWriter,
    ) -> Result<(), ReadGlyphOutlineError<Provider::ReadFontError>> {
        self.cached_segment_vec.clear();

        let em_size = provider.length_per_em(id.clone(), &draw_settings);
        let pixel_per_em = writer.pixels_per_em();

        let mut collector =
            SegmentCollector::new(&mut self.cached_segment_vec, em_size / pixel_per_em);
        let bound = provider.collect_outline(id, &draw_settings, &mut collector)?;
        if self.cached_segment_vec.is_empty() {
            return Ok(());
        }

        let bound_size = bound.max - bound.min;
        let rect = {
            let px_per_font_unit = pixel_per_em / em_size;
            let pixel_width = (bound_size.x * px_per_font_unit).round() as usize;
            let pixel_height = (bound_size.y * px_per_font_unit).round() as usize;
            writer.allocate_glyph(GlyphSize {
                width: pixel_width,
                height: pixel_height,
            })
        };
        self.last_rect = rect;
        self.last_bound = bound;

        self.cached_nodes.clear();
        self.cached_nodes.reserve(self.cached_segment_vec.len() * 2);
        bvh::build_bvh(&mut self.cached_segment_vec, &mut self.cached_nodes);
        polygon_clipping::remove_intersecting_shapes(
            &mut self.cached_segment_vec,
            &mut self.cached_nodes,
            &mut self.intersect_remove_state,
            &mut 0.,
        );

        let rect_size_x = rect.max_x - rect.min_x;
        let rect_size_y = rect.max_y - rect.min_y;
        self.cached_color.resize(rect_size_x * rect_size_y * 3, 0);
        self.cached_color.fill(0);

        for x in rect.min_x..rect.max_x {
            let i = x - rect.min_x;
            let xt = (x as f32 + 0.5 - rect.padding_x as f32)
                / (rect_size_x - rect.padding_x * 2) as f32;
            let xbound = bound.min.x + bound_size.x * xt;
            for y in rect.min_y..rect.max_y {
                let j = (rect.max_y - 1) - y;
                let yt = (y as f32 + 0.5 - rect.padding_x as f32)
                    / (rect_size_y - rect.padding_y * 2) as f32;
                let ybound = bound.min.y + bound_size.y * yt;
                let pos = glam::vec2(xbound, ybound);
                let color =
                    msdf::msdf_bvh(pos, &self.cached_segment_vec, &self.cached_nodes, em_size);

                let offset = (j * rect_size_x + i) * 3;
                self.cached_color[offset] = color[0];
                self.cached_color[offset + 1] = color[1];
                self.cached_color[offset + 2] = color[2];
            }
        }

        msdf::collision_correct(&mut self.cached_color, rect_size_x, rect_size_y, 3);
        writer.write_to_texture(&self.cached_color, rect);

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
        provider: &Provider,
        id: Provider::GlyphId,
        draw_settings: Provider::DrawSettings,
        writer: &mut impl TextureWriter,
    ) -> Result<(), ReadGlyphOutlineError<Provider::ReadFontError>> {
        self.cached_segment_vec.clear();

        let em_size = provider.length_per_em(id.clone(), &draw_settings);
        let pixel_per_em = writer.pixels_per_em();

        let mut collector =
            SegmentCollector::new(&mut self.cached_segment_vec, em_size / pixel_per_em);
        let bound = provider.collect_outline(id, &draw_settings, &mut collector)?;
        if self.cached_segment_vec.is_empty() {
            return Ok(());
        }

        self.cached_nodes.clear();
        self.cached_nodes.reserve(self.cached_segment_vec.len() * 2);
        bvh::build_bvh(&mut self.cached_segment_vec, &mut self.cached_nodes);
        polygon_clipping::remove_intersecting_shapes(
            &mut self.cached_segment_vec,
            &mut self.cached_nodes,
            &mut self.intersect_remove_state,
            &mut 0.,
        );

        let bound_size = bound.max - bound.min;
        let rect = {
            let px_per_font_unit = pixel_per_em / em_size;
            let pixel_width = (bound_size.x * px_per_font_unit).round() as usize;
            let pixel_height = (bound_size.y * px_per_font_unit).round() as usize;
            writer.allocate_glyph(GlyphSize {
                width: pixel_width,
                height: pixel_height,
            })
        };
        self.last_rect = rect;
        self.last_bound = bound;

        let rect_size_x = rect.max_x - rect.min_x;
        let rect_size_y = rect.max_y - rect.min_y;
        self.cached_color.resize(rect_size_x * rect_size_y * 4, 0);
        self.cached_color.fill(0);

        for x in rect.min_x..rect.max_x {
            let i = x - rect.min_x;
            let xt = (x as f32 + 0.5 - rect.padding_x as f32)
                / (rect_size_x - rect.padding_x * 2) as f32;
            let xbound = bound.min.x + bound_size.x * xt;
            for y in rect.min_y..rect.max_y {
                let j = (rect.max_y - 1) - y;
                let yt = (y as f32 + 0.5 - rect.padding_x as f32)
                    / (rect_size_y - rect.padding_y * 2) as f32;
                let ybound = bound.min.y + bound_size.y * yt;
                let pos = glam::vec2(xbound, ybound);
                let color =
                    msdf::mtsdf_bvh(pos, &self.cached_segment_vec, &self.cached_nodes, em_size);

                let offset = (j * rect_size_x + i) * 4;
                self.cached_color[offset] = color[0];
                self.cached_color[offset + 1] = color[1];
                self.cached_color[offset + 2] = color[2];
                self.cached_color[offset + 3] = color[3];
            }
        }

        msdf::collision_correct(&mut self.cached_color, rect_size_x, rect_size_y, 4);
        writer.write_to_texture(&self.cached_color, rect);

        Ok(())
    }
}
