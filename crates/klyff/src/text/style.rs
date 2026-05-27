use crate::Color;

/// Styling of texts.
///
/// Note that styles that are not enabled in [`crate::Features`] are ignored.
#[derive(Clone, Copy, PartialEq)]
pub struct TextStyle {
    /// The text body's color.
    pub color: GlyphColoring,
    /// The outer stroke.
    pub stroke_out: Outline,
    /// The inner stroke.
    pub stroke_in: Outline,
    /// The outer glow. Rendered outside the outer stroke.
    pub glow_out: Glow,
    /// The outer glow. Rendered inside the inner stroke.
    pub glow_in: Glow,
    /// The text's shadow. Does not consider additional thickness from outer stroke or outer glow.
    pub shadow: Shadow,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: GlyphColoring::default(),
            stroke_out: Outline::default(),
            stroke_in: Outline::default(),
            glow_out: Glow::default(),
            glow_in: Glow::default(),
            shadow: Shadow::default(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum GlyphColoring {
    Solid(Color),
    Gradient {
        primary: Color,
        secondary: Color,
        direction: glam::Vec2,
    },
}
impl Default for GlyphColoring {
    fn default() -> Self {
        GlyphColoring::Solid(Color::WHITE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Outline {
    /// The outline's color.
    pub color: GlyphColoring,
    /// The width of the outline, in pixels.
    pub width: f32,
    /// Roundness of the shape when extruded.
    ///
    /// Implemented as blend factor between pseudo-sdf and true sdf. At 0, the pseudo-sdf is used
    /// which preserves corner, at 1 the true sdf is used which is has rounder color. Only
    /// points outside of the glyph body is relevant, since inside the glyph body, the true sdf
    /// pseudo-sdf is identical.
    pub roundness: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glow {
    /// The glow's color.
    pub color: GlyphColoring,
    /// The width of the glow, in pixels.
    pub width: f32,
    /// The spread of the glow, from 0.0 to 1.0.
    ///
    /// This divides the glow into two, at the width*spread point, the inner region is drawn with
    /// full alpha, and the outer region is drawn with alpha fading to 0.
    pub spread: f32,
    /// Roundness of the shape when extruded.
    ///
    /// Implemented as blend factor between pseudo-sdf and true sdf. At 0, the pseudo-sdf is used
    /// which preserves corner, at 1 the true sdf is used which is has rounder color. Only
    /// points outside of the glyph body is relevant, since inside the glyph body, the true sdf
    /// pseudo-sdf is identical.
    pub roundness: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shadow {
    /// The shadow's color.
    pub color: GlyphColoring,
    /// The direction of the shadow.
    pub direction: glam::Vec2,
    /// Expand the shadow by additional amount in pixels, compared to the main glyph body.
    pub additional_width: f32,
    /// The spread of the shadow, from 0.0 to 1.0, in the expanded region.
    ///
    /// This divides the glow into two, at the width*spread point, the inner region is drawn with
    /// full alpha, and the outer region is drawn with alpha fading to 0.
    pub spread: f32,
    /// Roundness of the shape when extruded.
    ///
    /// Implemented as blend factor between pseudo-sdf and true sdf. At 0, the pseudo-sdf is used
    /// which preserves corner, at 1 the true sdf is used which is has rounder color. Only
    /// points outside of the glyph body is relevant, since inside the glyph body, the true sdf
    /// pseudo-sdf is identical.
    pub roundness: f32,
}
