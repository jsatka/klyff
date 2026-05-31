//! Klyff-related code for the prebaked_atlas example.
//!
//! This module demonstrates the typical pattern for integrating klyff into your game loop:
//! 1. [`KlyffState::setup`] - Initialize klyff resources (renderer, atlas, font system, text)
//! 2. [`KlyffState::update`] - Rebuild text when layout or content changes (e.g., window resize)
//! 3. [`KlyffState::prepare`] & [`KlyffState::render`] - Prepare and render text each frame
//!
//! Note: This example uses a pre-baked atlas, so atlas creation happens externally in main.rs.
//! The [`KlyffState::setup_with_atlas`] method accepts an existing atlas instead of creating one.

use klyff::{
    EncoderContext, Rect, StyledText, StyledTextBuilder, TextRenderer, TextStyle, TextureAtlas,
    cosmic_text::{Attrs, Family, FeatureTag, FontFeatures, FontSystem, Metrics},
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
    /// Initialize klyff resources with a pre-existing atlas, renderer, and font system.
    ///
    /// Unlike the standard `setup`, this accepts components that were created externally for
    /// atlas baking, which is the core pattern demonstrated by this example.
    pub fn setup_with_atlas(
        _device: &wgpu::Device,
        _surface_format: wgpu::TextureFormat,
        size: (u32, u32),
        atlas: TextureAtlas,
        text_renderer: TextRenderer,
        mut font_system: FontSystem,
        used_baked: bool,
        load_millis: f64,
    ) -> Self {
        let text = Self::build_text(
            &mut font_system,
            size.0 as f32,
            size.1 as f32,
            used_baked,
            load_millis,
        );

        Self {
            text_renderer,
            atlas,
            font_system,
            text,
        }
    }

    /// Update text layout when the viewport changes. Call this on window resize.
    pub fn update(&mut self, size: (u32, u32), used_baked: bool, load_millis: f64) {
        self.text = Self::build_text(
            &mut self.font_system,
            size.0 as f32,
            size.1 as f32,
            used_baked,
            load_millis,
        );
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

    pub fn make_font_system() -> FontSystem {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
        FontSystem::new_with_locale_and_db("en-US".to_string(), db)
    }

    fn build_text(
        font_system: &mut FontSystem,
        width: f32,
        height: f32,
        used_baked: bool,
        load_millis: f64,
    ) -> StyledText {
        let status = if used_baked {
            "Loaded the pre-baked atlas from disk.".to_string()
        } else {
            "No baked atlas found - generated and saved it this run.\nRun again to load it from disk."
                .to_string()
        };

        let body = format!(
            "Klyff pre-baked atlas demo\nOpen Sans, full printable ASCII set.\n\n\
            {status}\n\n\
            Atlas ready in {load_millis:.2} ms.\n\n\
            Glyphs that are not baked in the atlas are ignored: こんにちは！",
        );

        let mut features = FontFeatures::new();
        features.disable(FeatureTag::new(b"liga"));
        features.disable(FeatureTag::new(b"clig"));
        features.disable(FeatureTag::new(b"dlig"));

        let attrs = Attrs::new()
            .family(Family::Name("Open Sans"))
            .font_features(features);
        StyledTextBuilder::new(
            Rect::from_xywh(
                40.0,
                40.0,
                (width - 80.0).max(1.0),
                (height - 80.0).max(1.0),
            ),
            font_system,
            Metrics::new(30.0, 40.0),
        )
        .push_text(&body, &attrs, TextStyle::default())
        .finish(font_system, &attrs)
    }
}
