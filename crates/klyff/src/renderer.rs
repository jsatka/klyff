use std::collections::HashMap;

use crate::{
    BuiltinMsdfPipelineType, Color, DecodedGlyph, EffectEncoder, EncoderContext, Features,
    GlyphEffect, MeshEncoder, MsdfPipelineInput, MsdfTextPipeline, RasterizedPipelineInput,
    RasterizedTextPipeline, Rect, StyledText, TextStyle, TextureAtlas,
    pipelines::{ScreenSizeUniform, storage_bind_group_layout, uniform_bind_group_layout},
};

/// A single MSDF sub-pass — a pipeline paired with the effect encoder that feeds it.
struct MsdfPass {
    pipeline: MsdfTextPipeline,
    encoder: EffectEncoder,
    effect_builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphEffect,
}

/// Pipeline for rendering MSDF path, either single pass or layered multi pass to draw each layer.
enum MsdfPipeline {
    Single(MsdfPass),
    Multi {
        stencil_setup: MsdfPass,
        fill: MsdfPass,
        stroke_in: Option<MsdfPass>,
        glow_in: Option<MsdfPass>,
        stroke_out: Option<MsdfPass>,
        glow_out: Option<MsdfPass>,
        shadow: Option<MsdfPass>,
    },
}

/// High-level text renderer with MSDF.
///
/// Convenient wrapper for rendering [`StyledText`]. For more control, use the lower-level API
/// ([`MeshEncoder`], [`EffectEncoder`], [`MsdfTextPipeline`], [`RasterizedTextPipeline`]).
pub struct TextRenderer {
    #[allow(dead_code)]
    enabled_features: Features,
    msdf_generator: klyff_msdf::MsdfGenerator,
    mesh_encoder: MeshEncoder,
    msdf_pipeline: Box<MsdfPipeline>,
    rasterized_pipeline: RasterizedTextPipeline,
    screen_size_uniform: ScreenSizeUniform,
}

impl TextRenderer {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let atlas_bgl = TextureAtlas::bind_group_layout(device);
        let uniform_bgl = uniform_bind_group_layout(device);
        let storage_bgl = storage_bind_group_layout(device);

        let mesh_encoder = MeshEncoder::new(device);
        let rasterized_pipeline = RasterizedTextPipeline::new(
            device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_bgl,
                uniform_bind_group_layout: &uniform_bgl,
                surface_format,
            },
        );

        let pipeline = MsdfTextPipeline::built_in(
            device,
            MsdfPipelineInput {
                atlas_bind_group_layout: &atlas_bgl,
                uniform_bind_group_layout: &uniform_bgl,
                storage_buffer_layout: &storage_bgl,
                surface_format,
                stencil_format: wgpu::TextureFormat::Depth24PlusStencil8,
            },
            BuiltinMsdfPipelineType::SinglePass,
        );

        Self {
            enabled_features: Features::empty(),
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_pipeline: Box::new(MsdfPipeline::Single(MsdfPass {
                pipeline,
                encoder: EffectEncoder::new(device),
                effect_builder: effect_full,
            })),
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
        }
    }

    /// Creates a renderer that uses multiple draw calls and stencil to prevent outer effects
    /// (stroke_out, glow_out, shadow) from bleeding over adjacent glyph bodies. The caller must
    /// pass a compatible stencil attachment in its `RenderPassDescriptor` each frame.
    pub fn with_multipass_styling(
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        stencil_format: wgpu::TextureFormat,
    ) -> Self {
        let atlas_bgl = TextureAtlas::bind_group_layout(device);
        let uniform_bgl = uniform_bind_group_layout(device);
        let storage_bgl = storage_bind_group_layout(device);

        let mesh_encoder = MeshEncoder::new(device);
        let rasterized_pipeline = RasterizedTextPipeline::new(
            device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_bgl,
                uniform_bind_group_layout: &uniform_bgl,
                surface_format,
            },
        );

        let make_pass = |ty: BuiltinMsdfPipelineType,
                         builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphEffect|
         -> MsdfPass {
            MsdfPass {
                pipeline: MsdfTextPipeline::built_in(
                    device,
                    MsdfPipelineInput {
                        atlas_bind_group_layout: &atlas_bgl,
                        uniform_bind_group_layout: &uniform_bgl,
                        storage_buffer_layout: &storage_bgl,
                        surface_format,
                        stencil_format,
                    },
                    ty,
                ),
                encoder: EffectEncoder::new(device),
                effect_builder: builder,
            }
        };

        let multi = MsdfPipeline::Multi {
            stencil_setup: make_pass(BuiltinMsdfPipelineType::StencilSetup, effect_stencil),
            fill: make_pass(BuiltinMsdfPipelineType::Fill, effect_fill),
            stroke_in: features
                .contains(Features::STROKE_IN)
                .then(|| make_pass(BuiltinMsdfPipelineType::Fill, effect_stroke_in)),
            glow_in: features
                .contains(Features::GLOW_IN)
                .then(|| make_pass(BuiltinMsdfPipelineType::Fill, effect_glow_in)),
            stroke_out: features
                .contains(Features::STROKE_OUT)
                .then(|| make_pass(BuiltinMsdfPipelineType::StrokeOut, effect_stroke_out)),
            glow_out: features
                .contains(Features::GLOW_OUT)
                .then(|| make_pass(BuiltinMsdfPipelineType::OuterGlow, effect_glow_out)),
            shadow: features
                .contains(Features::SHADOW)
                .then(|| make_pass(BuiltinMsdfPipelineType::Shadow, effect_shadow)),
        };

        Self {
            enabled_features: features,
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_pipeline: Box::new(multi),
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
        }
    }

    /// Prepare the renderer for rendering. Call once per frame.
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
        let styled: Vec<&StyledText> = styled_texts.into_iter().collect();
        let styles: HashMap<u64, &StyledText> =
            styled.iter().copied().map(|s| (s.text.id, s)).collect();

        {
            let ctx = EncoderContext {
                atlas,
                msdf_generator: &mut self.msdf_generator,
                device,
                queue,
                cmd_encoder,
                font_system,
            };
            self.mesh_encoder
                .encode(ctx, styled.into_iter().map(|x| &x.text));
        }
        self.screen_size_uniform
            .encode(queue, surface_size.0, surface_size.1);

        let fallback_style = TextStyle::default();

        for pass in Self::passes_mut(&mut self.msdf_pipeline) {
            let ctx = EncoderContext {
                atlas,
                msdf_generator: &mut self.msdf_generator,
                device,
                queue,
                cmd_encoder,
                font_system,
            };
            let builder = pass.effect_builder;
            pass.encoder.encode(ctx, &self.mesh_encoder, |glyph| {
                let s = styles.get(&glyph.text_id).copied();
                let style = s.map(|st| &st.style).unwrap_or(&fallback_style);
                let gradient_region = s
                    .and_then(|st| st.gradient_region)
                    .unwrap_or(glyph.text_rect);
                builder(style, &glyph, gradient_region)
            });
        }
    }

    /// Record draw calls for the prepared frame into `pass`.
    pub fn render<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, atlas: &'a TextureAtlas) {
        self.rasterized_pipeline
            .render(pass, atlas, &self.screen_size_uniform, &self.mesh_encoder);

        match self.msdf_pipeline.as_ref() {
            MsdfPipeline::Single(p) => {
                p.pipeline.render(
                    pass,
                    atlas,
                    &self.screen_size_uniform,
                    &self.mesh_encoder,
                    &p.encoder,
                );
            }
            MsdfPipeline::Multi {
                stencil_setup,
                fill,
                stroke_in,
                glow_in,
                stroke_out,
                glow_out,
                shadow,
            } => {
                // Stencil-mask glyph interiors first, then outer-effect passes (they need the
                // mask to gate), then fill + inner effects on top.
                for p in [
                    Some(stencil_setup),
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
                    p.pipeline.render(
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

    fn passes_mut(p: &mut MsdfPipeline) -> Vec<&mut MsdfPass> {
        match p {
            MsdfPipeline::Single(pass) => vec![pass],
            MsdfPipeline::Multi {
                stencil_setup,
                fill,
                stroke_in,
                glow_in,
                stroke_out,
                glow_out,
                shadow,
            } => [
                Some(stencil_setup),
                Some(fill),
                stroke_in.as_mut(),
                glow_in.as_mut(),
                stroke_out.as_mut(),
                glow_out.as_mut(),
                shadow.as_mut(),
            ]
            .into_iter()
            .flatten()
            .collect(),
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
        gradient: (style.gradient.direction != glam::Vec2::ZERO).then_some(style.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

// Stencil-setup pass: mark the glyph interior (dist > 0). Colour is unused.
fn effect_stencil(_style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (0.0, em),
        max_alpha_dist_range: (0.0, em),
        color: Color::TRANSPARENT,
        gradient: None,
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

// Fill pass: glyph body with AA edge, gated by stencil to the interior.
fn effect_fill(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (-AA, em),
        max_alpha_dist_range: (0.0, em),
        color: style.color,
        gradient: (style.gradient.direction != glam::Vec2::ZERO).then_some(style.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

fn effect_stroke_in(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphEffect {
    let w = style.stroke_in.width;
    GlyphEffect {
        render_dist_range: (0.0, w),
        max_alpha_dist_range: (0.0, (w - AA).max(0.0)),
        color: style.stroke_in.color,
        gradient: (style.stroke_in.gradient.direction != glam::Vec2::ZERO)
            .then_some(style.stroke_in.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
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
        gradient: (style.stroke_out.gradient.direction != glam::Vec2::ZERO)
            .then_some(style.stroke_out.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

fn effect_glow_in(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_in.size;
    let p = style.glow_in.spread;
    GlyphEffect {
        render_dist_range: (0.0, s),
        max_alpha_dist_range: (0.0, (s * p).min((s - AA).max(0.0))),
        color: style.glow_in.color,
        gradient: None,
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

fn effect_glow_out(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_out.size;
    let p = style.glow_out.spread;
    GlyphEffect {
        render_dist_range: (-s, 0.0),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)), 0.0),
        color: style.glow_out.color,
        gradient: None,
        offset: glam::Vec2::ZERO,
        gradient_region,
    }
}

fn effect_shadow(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.shadow.size;
    let p = style.shadow.spread;
    GlyphEffect {
        render_dist_range: (-s, 0.0),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)), 0.0),
        color: style.shadow.color,
        gradient: None,
        offset: style.shadow.direction,
        gradient_region,
    }
}
