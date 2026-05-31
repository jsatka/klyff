//! Klyff-related code for the all_features example.
//!
//! This module demonstrates the typical pattern for integrating klyff into your game loop:
//! 1. [`KlyffState::setup`] - Initialize klyff resources (renderer, atlas, font system, text)
//! 2. [`KlyffState::update`] - Rebuild text when layout or content changes (e.g., window resize)
//! 3. [`KlyffState::prepare`] & [`KlyffState::render`] - Prepare and render text each frame

use klyff::{
    Color, EncoderContext, Features, Glow, GlyphColoring, Outline, Rect, Shadow, StyledText,
    StyledTextBuilder, TextRenderer, TextStyle, TextureAtlas, TextureAtlasDescriptor,
    cosmic_text::{Attrs, Family, FontSystem, Metrics},
    fontdb,
};

/// Holds all klyff-related state: renderer, atlas, font system, and text.
pub struct KlyffState {
    pub text_renderer: TextRenderer,
    pub atlas: TextureAtlas,
    pub font_system: FontSystem,
    pub text: StyledText,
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
        surface_format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Self {
        let text_renderer = TextRenderer::with_styling(Features::all(), device, surface_format);
        let atlas = TextureAtlas::new(device, TextureAtlasDescriptor::default());

        let mut font_system = Self::make_font_system();
        let text = Self::build_text(&mut font_system, size.0 as f32, size.1 as f32);

        Self {
            text_renderer,
            atlas,
            font_system,
            text,
        }
    }

    /// Update text layout when the viewport changes. Call this on window resize.
    pub fn update(&mut self, size: (u32, u32)) {
        self.text = Self::build_text(&mut self.font_system, size.0 as f32, size.1 as f32);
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
                let dy = (glyph.glyph_index_in_text as f32 / 5.0).sin() * 100.0;
                for pos in positions {
                    *pos += glam::vec2(0.0, dy);
                }
            },
            |glyph, style| {
                let dc = (glyph.glyph_index_in_text as f32 / 10.0).cos() * 0.5 + 0.5;
                style.color = GlyphColoring::Solid(Color::from_rgba(dc, dc, dc, 1.0));
            },
        );
    }

    /// Render text. Call this during the render pass.
    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        self.text_renderer.render(pass, &self.atlas);
    }

    fn make_font_system() -> FontSystem {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
        db.load_font_data(include_bytes!("../../../fonts/Allkin-Regular.ttf").to_vec());
        db.load_font_data(include_bytes!("../../../fonts/NotoColorEmoji.ttf").to_vec());
        FontSystem::new_with_locale_and_db("en-US".to_string(), db)
    }

    fn build_text(font_system: &mut FontSystem, width: f32, height: f32) -> StyledText {
        let default_attrs = Attrs::new().family(Family::Name("Open Sans"));
        let region = Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0);
        let style = TextStyle {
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
                width: 1.0,
                roundness: 0.5,
            },
            glow_out: Glow {
                color: GlyphColoring::Solid(Color::from_rgba(0.0, 0.8, 1.0, 0.6)),
                width: 3.0,
                spread: 0.0,
                roundness: 0.5,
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
        };
        StyledTextBuilder::new(region, font_system, Metrics::new(72.0, 90.0))
            .push_text("klyff text rendering 💁👌🎍😍 ", &default_attrs, style)
            .finish(font_system, &default_attrs)
    }
}
