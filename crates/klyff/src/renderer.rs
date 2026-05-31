use crate::{
    CustomGlyph, CustomGlyphFont, DecodedGlyph, EncoderContext, Features, GlyphMaterial,
    MaterialEncoder, MeshEncoder, MsdfTextPipeline, RasterizedTextPipeline, Rect,
    ScreenSizeUniform, StyledText, TextStyle, TextureAtlas,
};

/// A single MSDF sub-pass — the material encoder that feeds the shared pipeline.
struct MsdfPass {
    encoder: MaterialEncoder,
    material_builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphMaterial,
}

struct MsdfMultiPass {
    fill: MsdfPass,
    stroke_in: Option<MsdfPass>,
    glow_in: Option<MsdfPass>,
    stroke_out: Option<MsdfPass>,
    glow_out: Option<MsdfPass>,
    shadow: Option<MsdfPass>,
}

/// Passes for rendering MSDF path, either single pass or layered multi pass.
enum MsdfPasses {
    Single(MsdfPass),
    Multi(Box<MsdfMultiPass>),
}

/// Text renderer with MSDF.
///
/// Convenient wrapper for rendering [`StyledText`]. Allows drawing glyphs with outline, glow and
/// shadow.
///
/// For more control, or if you want to draw with custom shader, consider using the lower-level API
/// ([`MeshEncoder`], [`MaterialEncoder`], [`MsdfTextPipeline`], [`RasterizedTextPipeline`]).
pub struct TextRenderer {
    #[allow(dead_code)]
    enabled_features: Features,
    msdf_generator: klyff_msdf::MsdfGenerator,
    mesh_encoder: MeshEncoder,
    msdf_passes: Box<MsdfPasses>,
    msdf_pipeline: MsdfTextPipeline,
    rasterized_pipeline: RasterizedTextPipeline,
    screen_size_uniform: ScreenSizeUniform,
}

impl TextRenderer {
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        let rasterized_pipeline = RasterizedTextPipeline::new(device, surface_format);
        let msdf_pipeline = MsdfTextPipeline::new(device, surface_format);
        Self::with_custom_pipeline(device, msdf_pipeline, rasterized_pipeline)
    }

    pub fn with_custom_pipeline(
        device: &wgpu::Device,
        msdf_pipeline: MsdfTextPipeline,
        rasterized_pipeline: RasterizedTextPipeline,
    ) -> Self {
        let mesh_encoder = MeshEncoder::new(device);
        Self {
            enabled_features: Features::empty(),
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_passes: Box::new(MsdfPasses::Single(MsdfPass {
                encoder: MaterialEncoder::new(device),
                material_builder: material_fill,
            })),
            msdf_pipeline,
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
        }
    }

    /// Creates a renderer that draws styled text.
    ///
    /// Glyph styling only works for glyphs with single-color outlined glyphs. Bitmap glyphs,
    /// colored glyphs and such are rasterized and can not be drawn with styling.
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
        let msdf_pipeline = MsdfTextPipeline::new(device, surface_format);

        let make_pass =
            |builder: fn(&TextStyle, &DecodedGlyph, Rect) -> GlyphMaterial| -> MsdfPass {
                MsdfPass {
                    encoder: MaterialEncoder::new(device),
                    material_builder: builder,
                }
            };

        let multi = MsdfPasses::Multi(Box::new(MsdfMultiPass {
            fill: make_pass(material_fill),
            stroke_in: features
                .contains(Features::STROKE_IN)
                .then(|| make_pass(material_stroke_in)),
            glow_in: features
                .contains(Features::GLOW_IN)
                .then(|| make_pass(material_glow_in)),
            stroke_out: features
                .contains(Features::STROKE_OUT)
                .then(|| make_pass(material_stroke_out)),
            glow_out: features
                .contains(Features::GLOW_OUT)
                .then(|| make_pass(material_glow_out)),
            shadow: features
                .contains(Features::SHADOW)
                .then(|| make_pass(material_shadow)),
        }));

        Self {
            enabled_features: features,
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            mesh_encoder,
            msdf_passes: Box::new(multi),
            msdf_pipeline,
            rasterized_pipeline,
            screen_size_uniform: ScreenSizeUniform::new(device),
        }
    }

    pub fn msdf_generator(&mut self) -> &mut klyff_msdf::MsdfGenerator {
        &mut self.msdf_generator
    }

    /// Prepare the renderer for rendering a set of text instances. Call once per frame.
    pub fn prepare(
        &mut self,
        ctx: EncoderContext<'_>,
        surface_size: (u32, u32),
        styled_texts: &[StyledText],
    ) {
        self.prepare_with_glyph_transform(ctx, surface_size, styled_texts, |_, _| {}, |_, _| {});
    }

    /// Same as [`Self::prepare`] but allows modifying on a per-glyph granurality.
    pub fn prepare_with_glyph_transform(
        &mut self,
        context: EncoderContext<'_>,
        surface_size: (u32, u32),
        styled_texts: &[StyledText],
        per_glyph_transform: impl FnMut(&DecodedGlyph, &mut [glam::Vec2; 4]),
        mut per_glyph_styling: impl FnMut(&DecodedGlyph, &mut TextStyle),
    ) {
        profiling::scope!("TextRenderer::prepare_with_glyph_transform");
        let ctx = EncoderContext {
            atlas: &mut *context.atlas,
            device: context.device,
            queue: context.queue,
            cmd_encoder: context.cmd_encoder,
            font_system: context.font_system,
        };
        self.mesh_encoder.encode(
            ctx,
            &mut self.msdf_generator,
            styled_texts
                .iter()
                .enumerate()
                .map(|(i, st)| st.as_text(i as u64)),
            per_glyph_transform,
        );
        self.screen_size_uniform
            .encode(context.queue, surface_size.0, surface_size.1);

        let fallback_style = TextStyle::default();
        let mesh_encoder = &self.mesh_encoder;

        Self::passes_mut(&mut self.msdf_passes, |pass| {
            profiling::scope!("TextRenderer::msdf_pass");
            let ctx = EncoderContext {
                atlas: &mut *context.atlas,
                device: context.device,
                queue: context.queue,
                cmd_encoder: context.cmd_encoder,
                font_system: context.font_system,
            };
            let builder = pass.material_builder;
            pass.encoder.encode(ctx, mesh_encoder, |glyph| {
                let st = styled_texts.get(glyph.text_id as usize);
                let mut style = st
                    .map(|st| *st.style_at(glyph.metadata))
                    .unwrap_or(fallback_style);
                per_glyph_styling(&glyph, &mut style);
                let gradient_region = st
                    .and_then(|st| st.gradient_region)
                    .unwrap_or(glyph.text_rect_tight);
                builder(&style, &glyph, gradient_region)
            });
        });
    }

    /// Register the font whose glyphs should be treated as custom glyphs.
    ///
    /// Pass the handle returned by [`crate::setup_custom_glyph_font`]. After registering, custom
    /// glyphs inserted via [`crate::StyledTextBuilder::push_custom_glyph`] are detected during
    /// [`Self::prepare`] and surfaced by [`Self::custom_glyphs`]. Pass `None` to disable detection.
    pub fn set_custom_glyph_font(&mut self, font: Option<CustomGlyphFont>) {
        self.mesh_encoder.set_custom_glyph_font(font);
    }

    /// Custom glyphs detected during the last call to [`Self::prepare`].
    ///
    /// Empty unless a custom-glyph font was registered with [`Self::set_custom_glyph_font`]. klyff
    /// does not render these; use their positions to draw application-specific content.
    pub fn custom_glyphs(&self) -> &[CustomGlyph] {
        self.mesh_encoder.custom_glyphs()
    }

    /// Submit draw calls for the prepared frame into a [`wgpu::RenderPass<'a>].
    pub fn render<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>, atlas: &'a TextureAtlas) {
        profiling::scope!("TextRenderer::render");
        self.rasterized_pipeline
            .render(pass, atlas, &self.screen_size_uniform, &self.mesh_encoder);

        match self.msdf_passes.as_ref() {
            MsdfPasses::Single(p) => {
                self.msdf_pipeline.render(
                    pass,
                    atlas,
                    &self.screen_size_uniform,
                    &self.mesh_encoder,
                    &p.encoder,
                );
            }
            MsdfPasses::Multi(multi_pass) => {
                let MsdfMultiPass {
                    fill,
                    stroke_in,
                    glow_in,
                    stroke_out,
                    glow_out,
                    shadow,
                } = multi_pass.as_ref();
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
                    self.msdf_pipeline.render(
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
            MsdfPasses::Multi(multi_pass) => {
                let MsdfMultiPass {
                    fill,
                    stroke_in,
                    glow_in,
                    stroke_out,
                    glow_out,
                    shadow,
                } = multi_pass.as_mut();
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

// Fill pass: glyph body with AA edge.
fn material_fill(style: &TextStyle, glyph: &DecodedGlyph, gradient_region: Rect) -> GlyphMaterial {
    let em = glyph.em_size.max(1.0);
    GlyphMaterial {
        render_dist_range: (-AA, em),
        max_alpha_dist_range: (0.0, em),
        color: style.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: 0.0,
    }
}

fn aa_max_alpha_range(from: f32, to: f32) -> (f32, f32) {
    if to - from > AA * 2.0 {
        (from + AA, to - AA)
    } else {
        (from + (to - from) * 0.25, from + (to - from) * 0.75)
    }
}

fn material_stroke_in(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphMaterial {
    let w = style.stroke_in.width;
    GlyphMaterial {
        render_dist_range: (-AA, w - AA),
        max_alpha_dist_range: aa_max_alpha_range(-AA, w - AA),
        color: style.stroke_in.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.stroke_in.roundness,
    }
}

fn material_stroke_out(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphMaterial {
    let w = style.stroke_out.width;
    GlyphMaterial {
        render_dist_range: (-w, 0.0),
        max_alpha_dist_range: aa_max_alpha_range(-w, 0.0),
        color: style.stroke_out.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.stroke_out.roundness,
    }
}

fn material_glow_in(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphMaterial {
    let s = style.glow_in.width;
    let p = style.glow_in.spread;
    // Start the glow at the inner stroke's inner edge (shift inward by stroke_in.width)
    // so the glow doesn't render underneath the inner stroke.
    let shift = style.stroke_in.width;
    GlyphMaterial {
        render_dist_range: (-AA + shift - AA, s + shift - AA),
        max_alpha_dist_range: (shift, (s * p).min((s - AA).max(0.0)) + shift),
        color: style.glow_in.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_in.roundness,
    }
}

fn material_glow_out(
    style: &TextStyle,
    _glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphMaterial {
    let s = style.glow_out.width;
    let p = style.glow_out.spread;
    // Start the glow at the outer stroke's outer edge (shift outward by stroke_out.width)
    // so the glow doesn't render underneath the outer stroke.
    let shift = -style.stroke_out.width;
    GlyphMaterial {
        render_dist_range: (-s + shift + AA, shift + AA),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)) + shift, shift),
        color: style.glow_out.color,
        offset: glam::Vec2::ZERO,
        gradient_region,
        roundness: style.glow_out.roundness,
    }
}

fn material_shadow(
    style: &TextStyle,
    glyph: &DecodedGlyph,
    gradient_region: Rect,
) -> GlyphMaterial {
    let s = style.shadow.additional_width;
    let p = style.shadow.spread;
    // Extend max-alpha all the way through the glyph interior so the shadow is a
    // solid silhouette, not a hollow ring around the offset glyph edge.
    let em = glyph.em_size.max(1.0);
    GlyphMaterial {
        render_dist_range: (-s, em),
        max_alpha_dist_range: ((-s * p).max((-s + AA).min(0.0)), em),
        color: style.shadow.color,
        offset: style.shadow.direction,
        gradient_region,
        roundness: style.shadow.roundness,
    }
}
