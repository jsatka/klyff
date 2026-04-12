mod style;
pub use style::{Glow, Gradient, Outline, Shadow};

pub struct Text {
    pub text_buffer: cosmic_text::Buffer,
    pub region: Rect,
    pub scale: f32,
    pub style: TextStyle,
    pub per_glyph_effect: Option<GlyphMap>,
    /// Override the atlas padding (in pixels) used when storing distance-field glyphs for this
    /// text.  `None` uses the atlas default.
    ///
    /// Increase this when the text uses large outer effects (thick stroke, wide glow) that need
    /// more room in the atlas beyond the glyph outline.  A glyph already cached with larger
    /// padding can be reused for requests with smaller padding; a request with larger padding
    /// evicts and regenerates the glyph.
    pub atlas_padding: Option<(usize, usize)>,
    /// Screen-space rectangle used to normalise gradient positions.  Vertex positions are mapped
    /// so that the rect's top-left corner is `(0, 0)` and its bottom-right corner is `(1, 1)`.
    ///
    /// When `None`, `region` is used instead.  Set this explicitly when multiple `Text` objects
    /// should share a single gradient that spans all of them.
    pub gradient_region: Option<Rect>,
}

pub struct TextStyle {
    pub color: Color,
    pub gradient: Gradient,
    pub stroke_out: Outline,
    pub stroke_in: Outline,
    pub glow_out: Glow,
    pub glow_in: Glow,
    pub shadow: Shadow,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            gradient: Gradient::default(),
            stroke_out: Outline::default(),
            stroke_in: Outline::default(),
            glow_out: Glow::default(),
            glow_in: Glow::default(),
            shadow: Shadow::default(),
        }
    }
}

pub struct Glyph {
    pub rect: Rect,
    pub uv: Rect,
    pub layer: u32,
    pub style_override: Option<TextStyle>,
}

pub type GlyphMap = Box<dyn Fn(Glyph) -> Glyph>;

#[derive(Debug, Clone, Copy)]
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
pub(crate) struct VertexData {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct VertexDataRasterized {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct VertexDataWithStorage {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
    pub effect_index: u32,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct VertexDataWithStorageAndGradient {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
    pub effect_index: u32,
    pub gradient_pos: glam::Vec2,
}
