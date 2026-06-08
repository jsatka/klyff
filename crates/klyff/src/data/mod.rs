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
#[derive(Debug, Clone, Copy, PartialEq, Default, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(transparent)]
pub struct Color(pub glam::Vec4);

impl Color {
    pub const WHITE: Self = Self(glam::Vec4::ONE);
    pub const BLACK: Self = Self(glam::Vec4::new(0.0, 0.0, 0.0, 1.0));
    pub const TRANSPARENT: Self = Self(glam::Vec4::ZERO);

    /// Creates from 0-1 linear rgba components.
    pub fn from_rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self(glam::vec4(r, g, b, a).clamp(glam::Vec4::ZERO, glam::Vec4::ONE))
    }

    /// Creates from 0-1 linear rgb components.
    pub fn from_rgb(r: f32, g: f32, b: f32) -> Self {
        Self(glam::vec4(r, g, b, 1.0).clamp(glam::Vec4::ZERO, glam::Vec4::ONE))
    }

    /// Creates from hue, saturation, value and alpha component.
    ///
    ///
    pub fn from_hsva(h: f32, s: f32, v: f32, a: f32) -> Self {
        fn is_between(value: f32, min: f32, max: f32) -> bool {
            min <= value && value < max
        }

        let h = h % 360.0;
        let s = s.clamp(0.0, 1.0);
        let v = v.clamp(0.0, 1.0);
        let a = a.clamp(0.0, 1.0);

        let c = v * s;
        let h = h / 60.0;
        let x = c * (1.0 - ((h % 2.0) - 1.0).abs());
        let m = v - c;

        let (r, g, b): (f32, f32, f32) = if is_between(h, 0.0, 1.0) {
            (c, x, 0.0)
        } else if is_between(h, 1.0, 2.0) {
            (x, c, 0.0)
        } else if is_between(h, 2.0, 3.0) {
            (0.0, c, x)
        } else if is_between(h, 3.0, 4.0) {
            (0.0, x, c)
        } else if is_between(h, 4.0, 5.0) {
            (x, 0.0, c)
        } else {
            (c, 0.0, x)
        };

        Self::from_rgba(r + m, g + m, b + m, a)
    }

    pub fn from_hsv(h: f32, s: f32, v: f32) -> Self {
        Self::from_hsva(h, s, v, 1.0)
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
        let a = a.clamp(0.0, 1.0);
        Self(glam::vec4(self.0.x, self.0.y, self.0.z, a))
    }
}
