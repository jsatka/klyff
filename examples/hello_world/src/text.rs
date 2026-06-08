//! Klyff-related code for the hello_world example.
//!
//! This module demonstrates the typical pattern for integrating klyff into your game loop:
//! 1. [`KlyffState::setup`] - Initialize klyff resources (renderer, atlas, font system, text)
//! 2. [`KlyffState::update`] - Rebuild text when layout or content changes (e.g., window resize)
//! 3. [`KlyffState::render`] & [`KlyffState::render`] - Prepare and render text each frame

use klyff::{
    EncoderContext, Rect, StyledText, StyledTextBuilder, TextRenderer, TextStyle, TextureAtlas,
    TextureAtlasDescriptor,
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
    /// - Creates the text renderer for the given surface format
    /// - Creates a texture atlas for caching glyphs
    /// - Loads fonts into a font system
    /// - Builds the initial text layout
    pub fn setup(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Self {
        let text_renderer = TextRenderer::new(device, surface_format);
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

    /// Prepare text for rendering. Call this before the render pass.
    ///
    /// Rasterizes any new glyphs and uploads them to the atlas.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        viewport_size: (u32, u32),
    ) {
        self.text_renderer.prepare(
            EncoderContext {
                atlas: &mut self.atlas,
                device,
                queue,
                cmd_encoder: encoder,
                font_system: &mut self.font_system,
            },
            viewport_size,
            std::slice::from_ref(&self.text),
        );
    }

    /// Render text. Call this during the render pass.
    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        self.text_renderer.render(pass, &self.atlas);
    }

    fn make_font_system() -> FontSystem {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
        FontSystem::new_with_locale_and_db("en-US".to_string(), db)
    }

    fn build_text(font_system: &mut FontSystem, width: f32, height: f32) -> StyledText {
        let default_attrs = Attrs::new().family(Family::Name("Open Sans"));
        let mut text = StyledTextBuilder::new(
            Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0),
            font_system,
            Metrics::new(48.0, 60.0),
        );
        text.push_text("Hello, world!", &default_attrs, TextStyle::default());
        text.finish(font_system, &default_attrs)
    }
}
