mod atlas;
mod cache;

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    min: glam::Vec2,
    max: glam::Vec2,
}

pub struct Glyph {
    rect: Rect,
    uv: Rect,
    layer: u32,
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct FontId {}

pub struct Text {
    rect: Rect,
    content: TextContent,
    font: FontId,
}

pub enum TextContent {}

trait EncodeGlyphToVertex {
    fn encode(glyph: Self, writer: impl std::io::Write);
}

struct TextResources {
    // other cosmic text stuff
}

// high level code
// let atlas = klyff::create_atlas();
// let resources = klyff::create_default_resources(atlas);
//
// let mut text_render = klyff_resources.begin_render();
// text_render.add_text(Text::new(rect, "hello").size(10));
// text_render.add_text(Text::new(rect, "xd").size(10));
// text_render.render(&mut render_pass);
