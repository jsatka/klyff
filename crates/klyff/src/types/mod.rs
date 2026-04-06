mod style;
pub use style::{Glow, Gradient, Outline, Shadow};

pub use fontdb;

pub struct Text {
    pub text_buffer: cosmic_text::Buffer,
    pub region: Rect,
    pub scale: f32,
    pub style: TextStyle,
    pub per_glyph_effect: Option<GlyphMap>,
}

pub struct TextStyle {
    pub font: FontId,
    pub color: Color,
    pub gradient: Gradient,
    pub stroke_out: Outline,
    pub stroke_in: Outline,
    pub glow_out: Glow,
    pub glow_in: Glow,
    pub shadow: Shadow,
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

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Color(pub glam::Vec4);

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct FontId(pub fontdb::ID);

impl Text {
    pub fn glyphs_iter(&self) -> impl Iterator<Item = Glyph> {
        std::iter::empty()
    }
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexData {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexDataRasterized {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexDataWithStorage {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
    pub effect_index: u32,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexDataWithStorageAndGradient {
    pub uvw: glam::Vec3,
    pub screen_pos: glam::Vec2,
    pub em_size: f32,
    pub effect_index: u32,
    pub gradient_pos: glam::Vec2,
}
