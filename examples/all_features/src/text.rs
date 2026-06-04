//! Klyff-related code for the all_features example.
//!
//! This module demonstrates the typical pattern for integrating klyff into your game loop:
//! 1. [`KlyffState::setup`] - Initialize klyff resources (renderer, atlas, font system, text)
//! 2. [`KlyffState::update`] - Rebuild text when layout or content changes (e.g., window resize)
//! 3. [`KlyffState::prepare`] & [`KlyffState::render`] - Prepare and render text each frame

use std::time::Instant;

use klyff::{
    Color, EncoderContext, Features, Glow, GlyphColoring, Outline, Rect, Shadow, StyledText,
    StyledTextBuilder, TextRenderer, TextStyle, TextureAtlas, TextureAtlasDescriptor,
    cosmic_text::{Attrs, Family, FontSystem, Metrics},
    fontdb,
};

use crate::custom_glyph::{self, SpriteInstance, SpritePipeline};

/// Holds all klyff-related state: renderer, atlas, font system, and text.
pub struct KlyffState {
    text_renderer: TextRenderer,
    atlas: TextureAtlas,
    font_system: FontSystem,
    text: StyledText,
    custom_glyph_pipeline: SpritePipeline,
    transform_metadata: usize,
    start_time: Instant,
}

impl KlyffState {
    /// Initialize klyff resources. Call this once during app startup.
    ///
    /// - Creates the text renderer with all styling features enabled
    /// - Creates a texture atlas for caching glyphs
    /// - Loads fonts into a font system
    /// - Builds the initial text layout
    pub fn setup(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        surface_format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Self {
        let mut text_renderer = TextRenderer::with_styling(Features::all(), device, surface_format);
        let atlas = TextureAtlas::new(device, TextureAtlasDescriptor::default());

        let (mut font_system, custom_glyph_font) = Self::make_font_system();
        let (text, transform_metadata) =
            Self::build_text(&mut font_system, size.0 as f32, size.1 as f32);
        text_renderer.set_custom_glyph_font(Some(custom_glyph_font));

        let custom_glyph_pipeline = SpritePipeline::new(device, queue, surface_format);

        Self {
            text_renderer,
            atlas,
            font_system,
            text,
            transform_metadata,
            custom_glyph_pipeline,
            start_time: Instant::now(),
        }
    }

    /// Update text layout when the viewport changes. Call this on window resize.
    pub fn update(&mut self, size: (u32, u32)) {
        (self.text, self.transform_metadata) =
            Self::build_text(&mut self.font_system, size.0 as f32, size.1 as f32);
    }

    /// Prepare text for rendering with per-glyph transforms. Call this before the render pass.
    ///
    /// This example uses `prepare_with_glyph_transform` to animate glyph positions and colors.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        viewport_size: (u32, u32),
    ) {
        let elapsed = self.start_time.elapsed().as_secs_f32() / 2.0;
        self.text_renderer.prepare_with_glyph_transform(
            EncoderContext {
                atlas: &mut self.atlas,
                device,
                queue,
                cmd_encoder: encoder,
                font_system: &mut self.font_system,
            },
            viewport_size,
            std::slice::from_ref(&self.text),
            |glyph, positions| {
                if glyph.metadata == self.transform_metadata {
                    let dy = (glyph.glyph_index_in_text as f32 / 5.0 + elapsed).sin() * 7.0;
                    for pos in positions {
                        *pos += glam::vec2(0.0, dy);
                    }
                }
            },
            |glyph, style| {
                if glyph.metadata == self.transform_metadata {
                    let dc =
                        (glyph.glyph_index_in_text as f32 / 10.0 + elapsed).cos() * 180.0 + 180.0;
                    style.color = GlyphColoring::Solid(Color::from_hsva(dc, 0.8, 1.0, 1.0));
                }
            },
        );

        self.custom_glyph_pipeline.prepare(
            queue,
            viewport_size,
            self.text_renderer
                .custom_glyphs()
                .iter()
                .map(|g| SpriteInstance {
                    sprite: match g.id {
                        0 => custom_glyph::Sprite::A,
                        1 => custom_glyph::Sprite::B,
                        2 => custom_glyph::Sprite::X,
                        3 => custom_glyph::Sprite::Y,
                        _ => custom_glyph::Sprite::A,
                    },
                    rect: g.rect,
                }),
        );
    }

    /// Render text. Call this during the render pass.
    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        self.text_renderer.render(pass, &self.atlas);
        self.custom_glyph_pipeline.render(pass);
    }

    fn make_font_system() -> (FontSystem, klyff::CustomGlyphFont) {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
        db.load_font_data(include_bytes!("../../../fonts/Allkin-Regular.ttf").to_vec());
        db.load_font_data(include_bytes!("../../../fonts/NotoColorEmoji.ttf").to_vec());
        let mut sys = FontSystem::new_with_locale_and_db("en-US".to_string(), db);
        let custom_glyph_font = klyff::setup_custom_glyph_font(&mut sys);
        (sys, custom_glyph_font)
    }

    fn build_text(font_system: &mut FontSystem, width: f32, height: f32) -> (StyledText, usize) {
        let region = Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0);
        let default_attrs = Attrs::new().family(Family::Name("Open Sans"));

        let lime = Color::from_hex(0xA5D62D);
        let yellow = Color::from_hex(0xD6C967);
        let rose = Color::from_hex(0xFD6D84);
        let orang = Color::from_hex(0xFF5824);
        let ourple = Color::from_hex(0xA72DD6);
        let gray = Color::from_hex(0x000000);
        let mut builder = StyledTextBuilder::new(region, font_system, Metrics::new(36.0, 50.0));
        builder.push_text(
                "Klyff text rendering\n\nIncludes support for:\n- Colored glyphs such as emojis: 🙂👻🔥\n- Custom glyphs: ",
                &default_attrs,
                TextStyle::default(),
            );
        builder.push_custom_glyph(0, 36.0, 36.0);
        builder.push_custom_glyph(1, 36.0, 36.0);
        builder.push_custom_glyph(2, 36.0, 36.0);
        builder.push_custom_glyph(3, 36.0, 36.0);
        builder.push_text(
            "\n- And text effects: ",
            &default_attrs,
            TextStyle::default(),
        );
        builder.push_text(
            "color",
            &default_attrs,
            TextStyle {
                color: GlyphColoring::Solid(lime),
                ..Default::default()
            },
        );
        builder.push_text(", ", &default_attrs, TextStyle::default());
        builder.push_text(
            "gradient",
            &default_attrs,
            TextStyle {
                color: GlyphColoring::Gradient {
                    primary: yellow,
                    secondary: ourple,
                    direction: glam::Vec2::Y,
                },
                ..Default::default()
            },
        );
        builder.push_text(", ", &default_attrs, TextStyle::default());
        builder.push_text(
            "outline",
            &default_attrs,
            TextStyle {
                stroke_out: Outline {
                    color: GlyphColoring::Solid(rose),
                    width: 3.0,
                    roundness: 0.0,
                },
                ..Default::default()
            },
        );
        builder.push_text(", ", &default_attrs, TextStyle::default());
        builder.push_text(
            "glow",
            &default_attrs,
            TextStyle {
                glow_out: Glow {
                    color: GlyphColoring::Solid(orang),
                    width: 6.0,
                    spread: 0.0,
                    roundness: 1.0,
                },
                ..Default::default()
            },
        );
        builder.push_text(", ", &default_attrs, TextStyle::default());
        builder.push_text(
            "shadow",
            &default_attrs,
            TextStyle {
                shadow: Shadow {
                    color: GlyphColoring::Solid(gray),
                    direction: glam::vec2(3.0, 3.0),
                    additional_width: 2.0,
                    spread: 0.0,
                    roundness: 0.0,
                },
                ..Default::default()
            },
        );
        builder.push_text(", or ", &default_attrs, TextStyle::default());
        builder.push_text(
            "combinations",
            &default_attrs,
            TextStyle {
                color: GlyphColoring::Solid(Color::WHITE),
                stroke_out: Outline {
                    color: GlyphColoring::Gradient {
                        primary: Color::from_rgb(0.9, 0.1, 0.1),
                        secondary: Color::from_rgb(0.0, 1.0, 1.0),
                        direction: glam::vec2(0.0, 1.0),
                    },
                    width: 3.0,
                    roundness: 0.5,
                },
                stroke_in: Outline {
                    color: GlyphColoring::Solid(Color::from_rgb(0.1, 0.05, 0.0)),
                    width: 2.0,
                    roundness: 0.5,
                },
                glow_out: Glow {
                    color: GlyphColoring::Solid(Color::from_rgba(0.0, 0.8, 1.0, 0.6)),
                    width: 3.0,
                    spread: 0.0,
                    roundness: 0.0,
                },
                glow_in: Glow {
                    color: GlyphColoring::Solid(Color::from_rgba(0.0, 0.8, 0.0, 0.6)),
                    width: 3.0,
                    spread: 0.0,
                    roundness: 0.5,
                },
                shadow: Shadow {
                    color: GlyphColoring::Solid(Color::from_rgba(0.0, 0.0, 0.0, 0.5)),
                    direction: glam::vec2(3.0, 3.0),
                    additional_width: 0.0,
                    spread: 0.0,
                    roundness: 0.5,
                },
            },
        );
        builder.push_text(" of them.\n\n", &default_attrs, TextStyle::default());
        let transform_metadata = builder.push_text(
            "You can also transform glyphs individually",
            &default_attrs,
            TextStyle::default(),
        );
        (
            builder.finish(font_system, &default_attrs),
            transform_metadata,
        )
    }
}
