mod custom_glyph;
mod style;
mod styled_text;
mod text;

pub(crate) use custom_glyph::CUSTOM_GLYPH_FAMILY;
pub use custom_glyph::{CUSTOM_GLYPH_CHAR, CustomGlyph, CustomGlyphFont, setup_custom_glyph_font};
pub use style::{Glow, GlyphColoring, Outline, Shadow, TextStyle};
pub use styled_text::{GlyphStyleMap, StyledText, StyledTextBuilder};
pub use text::{DecodedGlyph, Text};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub min: glam::Vec2,
    pub max: glam::Vec2,
}

impl Rect {
    pub fn from_min_max(min: glam::Vec2, max: glam::Vec2) -> Self {
        Self { min, max }
    }

    pub fn from_xywh(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self {
            min: glam::vec2(x, y),
            max: glam::vec2(x + w, y + h),
        }
    }

    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }
}

// TODO: More convenience methods, trait impls
/// RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color(pub glam::Vec4);

impl Color {
    pub const WHITE: Self = Self(glam::Vec4::ONE);
    pub const BLACK: Self = Self(glam::Vec4::new(0.0, 0.0, 0.0, 1.0));
    pub const TRANSPARENT: Self = Self(glam::Vec4::ZERO);

    pub fn from_rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self(glam::vec4(r, g, b, a))
    }

    pub fn from_rgb(r: f32, g: f32, b: f32) -> Self {
        Self(glam::vec4(r, g, b, 1.0))
    }

    /// Create from 8-bit sRGB channels (0–255). Alpha defaults to fully opaque.
    pub fn from_srgb8(r: u8, g: u8, b: u8) -> Self {
        Self::from_rgb(
            (r as f32 / 255.0).powf(2.2),
            (g as f32 / 255.0).powf(2.2),
            (b as f32 / 255.0).powf(2.2),
        )
    }

    /// Create from 8-bit sRGB channels including alpha (0–255).
    pub fn from_srgba8(r: u8, g: u8, b: u8, a: u8) -> Self {
        let mut c = Self::from_srgb8(r, g, b);
        c.0.w = a as f32 / 255.0;
        c
    }

    /// Create from a `0xRRGGBB` hex literal, e.g. `Color::from_hex(0xFF8800)`.
    pub fn from_hex(rgb: u32) -> Self {
        Self::from_srgb8(
            ((rgb >> 16) & 0xFF) as u8,
            ((rgb >> 8) & 0xFF) as u8,
            (rgb & 0xFF) as u8,
        )
    }

    pub fn with_alpha(self, a: f32) -> Self {
        Self(glam::vec4(self.0.x, self.0.y, self.0.z, a))
    }
}
