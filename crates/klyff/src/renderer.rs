use std::collections::HashMap;

use crate::{
    DecodedGlyph, EffectEncoder, EncoderContext, Features, GlyphEffect, MeshEncoder,
    MsdfTextPipeline, RasterizedTextPipeline, Rect, ScreenSizeUniform, StyledText, TextStyle,
    TextureAtlas,
};

/// A single MSDF sub-pass — the effect encoder that feeds the shared pipeline.
struct MsdfPass {
    encoder: EffectEncoder,
    effect_builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphEffect,
}

/// Passes for rendering MSDF path, either single pass or layered multi pass.
enum MsdfPasses {
    Single(MsdfPass),
    Multi {
        fill: MsdfPass,
        stroke_in: Option<MsdfPass>,
        glow_in: Option<MsdfPass>,
        stroke_out: Option<MsdfPass>,
        glow_out: Option<MsdfPass>,
        shadow: Option<MsdfPass>,
    },
}

/// Text renderer with MSDF.
///
/// Convenient wrapper for rendering [`StyledText`]. Allows drawing glyphs with outline, glow and
/// shadow.
///
/// For more control, or if you want to draw with custom shader, consider using the lower-level API
/// ([`MeshEncoder`], [`EffectEncoder`], [`MsdfTextPipeline`], [`RasterizedTextPipeline`]).
pub struct TextRenderer {
    #[allow(dead_code)]
    enabled_features: Features,
    msdf_generator: klyff_msdf::MsdfGenerator,
    mesh_encoder: MeshEncoder,
    msdf_passes: Box<MsdfPasses>,
    msdf_shared_pipeline: MsdfTextPipeline,
    rasterized_pipeline: RasterizedTextPipeline,
    screen_size_uniform: ScreenSizeUniform,
    styles_scratch: HashMap<u64, (TextStyle, Option<Rect>)>,
}

impl TextRenderer {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let mesh_encoder = MeshEncoder::new(device);
        let rasterized_pipeline = RasterizedTextPipeline::new(device, surface_format);

        let msdf_shared_pipeline = MsdfTextPipeline::new(device, surface_format);

        Self {
            enabled_features: Features::empty(),
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_passes: Box::new(MsdfPasses::Single(MsdfPass {
                encoder: EffectEncoder::new(device),
                effect_builder: effect_full,
            })),
            msdf_shared_pipeline,
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
            styles_scratch: HashMap::new(),
        }
    }

    /// Creates a renderer that draws styled text.
    ///
    /// Glyph styling only works for glyphs with single-color outlined glyphs. Bitmap glyphs,
    /// Colored glyphs are rasterized and can not be drawn with styling.
    ///
    /// Each component of the styled text is drawn in one separate draw call, back to front
    /// (shadow -> outer glow -> outer stroke -> body -> inner stroke -> inner glow).
    pub fn with_styling(
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
    ) -> Self {
        let mesh_encoder = MeshEncoder::new(device);
        let rasterized_pipeline = RasterizedTextPipeline::new(device, surface_format);
        let msdf_shared_pipeline = MsdfTextPipeline::new(device, surface_format);

        let make_pass = |builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphEffect| -> MsdfPass {
            MsdfPass {
                encoder: EffectEncoder::new(device),
                effect_builder: builder,
            }
        };

        let multi = MsdfPasses::Multi {
            fill: make_pass(effect_fill),
            stroke_in: features
                .contains(Features::STROKE_IN)
                .then(|| make_pass(effect_stroke_in)),
            glow_in: features
                .contains(Features::GLOW_IN)
                .then(|| make_pass(effect_glow_in)),
            stroke_out: features
                .contains(Features::STROKE_OUT)
                .then(|| make_pass(effect_stroke_out)),
            glow_out: features
                .contains(Features::GLOW_OUT)
                .then(|| make_pass(effect_glow_out)),
            shadow: features
                .contains(Features::SHADOW)
                .then(|| make_pass(effect_shadow)),
        };

        Self {
            enabled_features: features,
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_passes: Box::new(multi),
            msdf_shared_pipeline,
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
            styles_scratch: HashMap::new(),
        }
    }

    /// Prepare the renderer for rendering a set of text instances. Call once per frame.
    pub fn prepare<'a>(
        &mut self,
        atlas: &mut TextureAtlas,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cmd_encoder: &mut wgpu::CommandEncoder,
        font_system: &mut cosmic_text::FontSystem,
        surface_size: (u32, u32),
        styled_texts: impl IntoIterator<Item = &'a StyledText>,
    ) {
        self.styles_scratch.clear();
        let styles_scratch = &mut self.styles_scratch;

        {
            let ctx = EncoderContext {
                atlas,
                msdf_generator: &mut self.msdf_generator,
                device,
                queue,
                cmd_encoder,
                font_system,
            };
            self.mesh_encoder.encode(
                ctx,
                styled_texts.into_iter().map(|x| {
                    styles_scratch
                        .entry(x.text.id)
                        .or_insert((x.style, x.gradient_region));
                    &x.text
                }),
            );
        }
        self.screen_size_uniform
            .encode(queue, surface_size.0, surface_size.1);

        let fallback_style = TextStyle::default();
        let styles_scratch = &self.styles_scratch;
        let mesh_encoder = &self.mesh_encoder;
        let msdf_generator = &mut self.msdf_generator;

        Self::passes_mut(&mut self.msdf_passes, |pass| {
            let ctx = EncoderContext {
                atlas,
                msdf_generator,
                device,
                queue,
                cmd_encoder,
                font_system,
            };
            let builder = pass.effect_builder;
            pass.encoder.encode(ctx, mesh_encoder, |glyph| {
                let s = styles_scratch.get(&glyph.text_id);
                let style = s.map(|s| &s.0).unwrap_or(&fallback_style);
                let gradient_region = s.and_then(|st| st.1).unwrap_or(glyph.text_rect);
                builder(style, &glyph, gradient_region)
            });
        });
    }

    /// Record draw calls for the prepared frame into `pass`.
    pub fn render<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, atlas: &'a TextureAtlas) {
        self.rasterized_pipeline
            .render(pass, atlas, &self.screen_size_uniform, &self.mesh_encoder);

        match self.msdf_passes.as_ref() {
            MsdfPasses::Single(p) => {
                self.msdf_shared_pipeline.render(
                    pass,
                    atlas,
                    &self.screen_size_uniform,
                    &self.mesh_encoder,
                    &p.encoder,
                );
            }
            MsdfPasses::Multi {
                fill,
                stroke_in,
                glow_in,
                stroke_out,
                glow_out,
                shadow,
            } => {
                // Back-to-front draw order so alpha blending composites correctly.
                for p in [
                    shadow.as_ref(),
                    glow_out.as_ref(),
                    stroke_out.as_ref(),
                    Some(fill),
                    glow_in.as_ref(),
                    stroke_in.as_ref(),
                ]
                .into_iter()
                .flatten()
                {
                    self.msdf_shared_pipeline.render(
                        pass,
                        atlas,
                        &self.screen_size_uniform,
                        &self.mesh_encoder,
                        &p.encoder,
                    );
                }
            }
        }
    }

    fn passes_mut(p: &mut MsdfPasses, mut f: impl FnMut(&mut MsdfPass)) {
        match p {
            MsdfPasses::Single(pass) => f(pass),
            MsdfPasses::Multi {
                fill,
                stroke_in,
                glow_in,
                stroke_out,
                glow_out,
                shadow,
            } => {
                f(fill);
                if let Some(p) = stroke_in {
                    f(p);
                }
                if let Some(p) = glow_in {
                    f(p);
                }
                if let Some(p) = stroke_out {
                    f(p);
                }
                if let Some(p) = glow_out {
                    f(p);
                }
                if let Some(p) = shadow {
                    f(p);
                }
            }
        }
    }
}

// Width of the AA transition at a hard edge, in screen-space distance units (pixels).
const AA: f32 = 1.0;

// Single-pass: full glyph body with AA edge at dist=0.
fn effect_full(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (-AA, em),
        max_alpha_dist_range: (0.0, em),
        color: style.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: 0.0,
    }
}

// Fill pass: glyph body with AA edge.
fn effect_fill(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (-AA, em),
        max_alpha_dist_range: (0.0, em),
        color: style.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: 0.0,
    }
}

fn effect_stroke_in(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphEffect {
    let w = style.stroke_in.width;
    GlyphEffect {
        render_dist_range: (-AA, w),
        max_alpha_dist_range: (0.0, (w - AA).max(0.0)),
        color: style.stroke_in.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.stroke_in.roundness,
    }
}

fn effect_stroke_out(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphEffect {
    let w = style.stroke_out.width;
    GlyphEffect {
        render_dist_range: (-w, 0.0),
        max_alpha_dist_range: ((-w + AA).min(0.0), 0.0),
        color: style.stroke_out.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.stroke_out.roundness,
    }
}

fn effect_glow_in(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_in.width;
    let p = style.glow_in.spread;
    // Start the glow at the inner stroke's inner edge (shift inward by stroke_in.width)
    // so the glow doesn't render underneath the inner stroke.
    let shift = style.stroke_in.width;
    GlyphEffect {
        render_dist_range: (-AA + shift, s + shift),
        max_alpha_dist_range: (shift, (s * p).min((s - AA).max(0.0)) + shift),
        color: style.glow_in.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_in.roundness,
    }
}

fn effect_glow_out(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_out.width;
    let p = style.glow_out.spread;
    // Start the glow at the outer stroke's outer edge (shift outward by stroke_out.width)
    // so the glow doesn't render underneath the outer stroke.
    let shift = -style.stroke_out.width;
    GlyphEffect {
        render_dist_range: (-s + shift, shift),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)) + shift, shift),
        color: style.glow_out.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_out.roundness,
    }
}

fn effect_shadow(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.shadow.additional_width;
    let p = style.shadow.spread;
    // Extend max-alpha all the way through the glyph interior so the shadow is a
    // solid silhouette, not a hollow ring around the offset glyph edge.
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (-s, em),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)), em),
        color: style.shadow.color,
        offset: style.shadow.direction,
        gradient_region,
        roundness: style.shadow.roundness,
    }
}
