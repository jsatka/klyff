mod bvh;
mod math_curve;
mod math_segment;
mod msdf;
mod polygon_clipping;
mod segment;
mod skrifa;

pub use math_segment::Aabb;
pub use msdf::median;
pub use segment::SegmentCollector;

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
            writer.allocate_glyph(pixel_width, pixel_height)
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
        dbg!(&self.cached_segment_vec);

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
                let color = msdf::msdf_bvh(
                    (i, j),
                    pos,
                    &self.cached_segment_vec,
                    &self.cached_nodes,
                    em_size,
                );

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
            writer.allocate_glyph(pixel_width, pixel_height)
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

    pub fn dbg_contour(&self) -> impl Iterator<Item = (u32, u32, u32, u32, [u8; 3])> {
        self.cached_segment_vec.iter().map(|seg| {
            let c = match seg.color {
                math_segment::SegmentColor::White => [255u8, 255, 255],
                math_segment::SegmentColor::RedGreen => [255, 255, 0],
                math_segment::SegmentColor::GreenBlue => [0, 255, 255],
                math_segment::SegmentColor::BlueRed => [255, 0, 255],
            };

            fn texcoord(x: f32, y: f32, rect: GlyphRect, bound: Aabb) -> (u32, u32) {
                let bound_size = bound.max - bound.min;
                let xt = (x - bound.min.x) / bound_size.x;
                let yt = (y - bound.min.y) / bound_size.y;
                let xtex =
                    (rect.min_x as f32 + xt * (rect.max_x - rect.min_x - 1) as f32).floor() as u32;
                let ytex =
                    (rect.min_y as f32 + yt * (rect.max_y - rect.min_y - 1) as f32).floor() as u32;
                (xtex, ytex)
            }

            let (fromxtex, fromytex) =
                texcoord(seg.from.x, seg.from.y, self.last_rect, self.last_bound);
            let (toxtex, toytex) = texcoord(seg.to.x, seg.to.y, self.last_rect, self.last_bound);
            (fromxtex, fromytex, toxtex, toytex, c)
        })
    }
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

pub trait FontProvider {
    type GlyphId: Clone;
    type DrawSettings;
    type ReadFontError;

    /// Get the length in font unit corresponding to 1 em width.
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

pub enum ReadGlyphOutlineError<Inner> {
    NotFound,
    ShouldRasterize,
    Other(Inner),
}

pub trait TextureWriter {
    fn pixels_per_em(&self) -> f32;

    /// Allocate a region in the texture for the glyph.
    fn allocate_glyph(&mut self, width: usize, height: usize) -> GlyphRect;

    /// Write color data to a pixel of the texture.
    fn write_to_texture(&mut self, data: &[u8], rect: GlyphRect);
}
