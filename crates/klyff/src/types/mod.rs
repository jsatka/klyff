mod style;
pub use style::{Glow, Outline, Shadow};

pub struct Text {
    pub text: cosmic_text::Buffer,
    pub region: Rect,
    pub style: TextStyle,
}

pub struct TextStyle {
    font: FontId,
    color: Color,
    outline: Outline,
    glow: Glow,
    shadow: Shadow,
    per_glyph_effect: GlyphMap,
}

pub struct Glyph {
    rect: Rect,
    uv: Rect,
    layer: u32,
    color: Color,
    outline: Outline,
    glow: Glow,
    shadow: Shadow,
}

pub type GlyphMap = Box<dyn FnOnce(Glyph) -> Glyph>;

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    min: glam::Vec2,
    max: glam::Vec2,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color(glam::Vec4);

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct FontId {}

impl Text {
    pub fn glyphs_iter(&self) -> impl Iterator<Item = Glyph> {
        std::iter::empty()
    }
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexData {
    uvw: glam::Vec3,
    pos: glam::Vec2,
}

#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub struct VertexDataWithStorage {
    uvw: glam::Vec3,
    pos: glam::Vec2,
    storage_index: u32,
}
