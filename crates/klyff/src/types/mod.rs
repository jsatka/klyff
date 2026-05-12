mod style;
mod text;

pub use style::{Glow, Gradient, Outline, Shadow, StyledText, TextStyle};
pub use text::Text;

pub struct Glyph {
    pub rect: Rect,
    pub uv: Rect,
    pub layer: u32,
    pub style_override: Option<TextStyle>,
}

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

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct VertexDataRasterized {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct VertexDataMsdf {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
}

/// Per-vertex attributes emitted by an [`EffectEncoder`]: storage-buffer index of the effect
/// applied to this vertex and the normalised gradient position.
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct EffectVertex {
    pub effect_index: u32,
    pub gradient_pos: glam::Vec2,
}

// fixme: All fields are pub(crate) and must be accessed by getter functions (we don't allow user
// to muate this struct)
/// A glyph that has been placed during [`MeshEncoder::encode`] and is available for
/// [`EffectEncoder`]s to iterate over in a second pass.
#[derive(Clone, Copy)]
pub struct DecodedGlyph {
    pub em_size: f32,
    pub text_id: u64,
    pub glyph_index_in_text: usize,
    pub total_glyphs_in_text: usize,
    pub glyph_rect: Rect,
    pub text_rect: Rect,
}
