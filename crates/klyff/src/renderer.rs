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
    styles_scratch: HashMap<u64, (TextStyle, Option<Rect>)>,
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
            styles_scratch: HashMap::new(),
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
            styles_scratch: HashMap::new(),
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

        Self::passes_mut(&mut self.msdf_pipeline, |pass| {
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
                // StencilSetup writes 1 into the glyph interior so subsequent passes can gate on it.
                // reference=1 → Replace stores 1 where glyph body pixels pass the Always test.
                pass.set_stencil_reference(1);
                stencil_setup.pipeline.render(
                    pass,
                    atlas,
                    &self.screen_size_uniform,
                    &self.mesh_encoder,
                    &stencil_setup.encoder,
                );

                // All remaining passes use reference=0.
                // - Outer passes (Equal compare): pass where stencil==0 (outside glyph).
                // - Fill/inner passes (Less compare): pass where 0 < stencil, i.e., stencil==1 (inside glyph).
                pass.set_stencil_reference(0);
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

    fn passes_mut(p: &mut MsdfPipeline, mut f: impl FnMut(&mut MsdfPass)) {
        match p {
            MsdfPipeline::Single(pass) => f(pass),
            MsdfPipeline::Multi {
                stencil_setup,
                fill,
                stroke_in,
                glow_in,
                stroke_out,
                glow_out,
                shadow,
            } => {
                f(stencil_setup);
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
        gradient: (style.gradient.direction != glam::Vec2::ZERO).then_some(style.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: 0.0,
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
        roundness: 0.0,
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
        gradient: (style.stroke_in.gradient.direction != glam::Vec2::ZERO)
            .then_some(style.stroke_in.gradient),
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
        gradient: (style.stroke_out.gradient.direction != glam::Vec2::ZERO)
            .then_some(style.stroke_out.gradient),
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.stroke_out.roundness,
    }
}

fn effect_glow_in(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_in.size;
    let p = style.glow_in.spread;
    // Start the glow at the inner stroke's inner edge (shift inward by stroke_in.width)
    // so the glow doesn't render underneath the inner stroke.
    let shift = style.stroke_in.width;
    GlyphEffect {
        render_dist_range: (-AA + shift, s + shift),
        max_alpha_dist_range: (shift, (s * p).min((s - AA).max(0.0)) + shift),
        color: style.glow_in.color,
        gradient: None,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_in.roundness,
    }
}

fn effect_glow_out(style: &TextStyle, _glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.glow_out.size;
    let p = style.glow_out.spread;
    // Start the glow at the outer stroke's outer edge (shift outward by stroke_out.width)
    // so the glow doesn't render underneath the outer stroke.
    let shift = -style.stroke_out.width;
    GlyphEffect {
        render_dist_range: (-s + shift, shift),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)) + shift, shift),
        color: style.glow_out.color,
        gradient: None,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_out.roundness,
    }
}

fn effect_shadow(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphEffect {
    let s = style.shadow.size;
    let p = style.shadow.spread;
    // Extend max-alpha all the way through the glyph interior so the shadow is a
    // solid silhouette, not a hollow ring around the offset glyph edge.
    let em = glyph.em_size.max(1.0);
    GlyphEffect {
        render_dist_range: (-s, em),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)), em),
        color: style.shadow.color,
        gradient: None,
        offset: style.shadow.direction,
        gradient_region,
        roundness: style.shadow.roundness,
    }
}
