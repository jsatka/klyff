use wgpu::util::DeviceExt as _;

use crate::{
    atlas::{self, CachedGlyph, FontData, GlyphKey, TextureAtlasDescriptor},
    features::{Features, TextStyleKey, to_style_key, write_style_to_buf},
    pipelines::{
        MsdfPipelineInput, RasterizedPipelineInput, msdf_fill_pipeline,
        msdf_outer_effects_pipeline, msdf_pipeline, msdf_stencil_setup_pipeline,
        msdf_stroke_out_pipeline, rasterized_pipeline,
    },
    types::{
        Glyph, Rect, Text, TextStyle, VertexData, VertexDataRasterized, VertexDataWithStorage,
        VertexDataWithStorageAndGradient,
    },
};

pub struct TextRenderer {
    atlas: atlas::TextureAtlas,

    /// Uniform buffer holding `[screen_width_f32, screen_height_f32]`.
    uniform_buf: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,

    /// Pipeline for MSDF (vector) glyphs — single-pass (default).
    pipeline: wgpu::RenderPipeline,
    vertex_buf: Vec<u8>,
    index_buf: Vec<u16>,
    gpu_vertex_buf: wgpu::Buffer,
    gpu_index_buf: wgpu::Buffer,
    msdf_index_count: u32,

    /// Pipeline for rasterized colour-bitmap glyphs.
    rasterize_pipeline: wgpu::RenderPipeline,
    rasterize_vertex_buf: Vec<u8>,
    rasterize_index_buf: Vec<u16>,
    gpu_rasterize_vertex_buf: wgpu::Buffer,
    gpu_rasterize_index_buf: wgpu::Buffer,
    rasterize_index_count: u32,

    /// Storage buffer for per-glyph effect data (outline, glow, shadow).
    /// Allocated only when at least one of those features is enabled.
    storage_buf: Option<EffectStorageBuffer>,
    storage_bind_group_layout: Option<wgpu::BindGroupLayout>,
    storage_bind_group: Option<wgpu::BindGroup>,

    enabled_features: Features,
    msdf_generator: klyff_msdf::MsdfGenerator,

    // ---- Multi-pass stencil rendering (opt-in via `with_stencil_effects`) ----
    use_stencil: bool,
    /// Pass 1: marks glyph-interior pixels in the stencil buffer.
    stencil_setup_pipeline: Option<wgpu::RenderPipeline>,
    /// Pass 2: fill + inner stroke + inner glow.
    fill_pipeline: Option<wgpu::RenderPipeline>,
    /// Pass 3: outer stroke (only when `STROKE_OUT` is enabled).
    stroke_out_pipeline: Option<wgpu::RenderPipeline>,
    /// Pass 4: outer glow + shadow (only when `GLOW_OUT` or `SHADOW` is enabled).
    outer_effects_pipeline: Option<wgpu::RenderPipeline>,
    /// Stencil texture, reallocated when the surface size changes.
    stencil_texture: Option<wgpu::Texture>,
    /// Cached view into `stencil_texture`, stored here to satisfy lifetime requirements
    /// in `stencil_attachment()` without creating a temporary.
    stencil_texture_view: Option<wgpu::TextureView>,
    stencil_texture_size: (u32, u32),
}

struct EffectStorageBuffer {
    buffer: wgpu::Buffer,
    write: Vec<u8>,
    index_lookup: Vec<(TextStyleKey, usize)>,
}

impl TextRenderer {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        Self::with_features(Features::empty(), device, surface_format, atlas_descriptor)
    }

    pub fn with_color(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        Self::with_features(Features::COLOR, device, surface_format, atlas_descriptor)
    }

    pub fn with_features(
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        Self::with_custom_pipeline(
            |device, inp| msdf_pipeline(device, inp, features),
            rasterized_pipeline,
            features,
            device,
            surface_format,
            atlas_descriptor,
        )
    }

    /// Creates a renderer that uses multi-pass stencil rendering to prevent outer effects
    /// (stroke_out, glow_out, shadow) from bleeding over adjacent glyph bodies.
    ///
    /// The caller must pass `renderer.stencil_attachment()` as the `depth_stencil_attachment`
    /// in the `RenderPassDescriptor` each frame. See [`TextRenderer::stencil_attachment`].
    pub fn with_stencil_and_features(
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        let mut renderer = Self::with_features(features, device, surface_format, atlas_descriptor);
        renderer.use_stencil = true;

        let (stencil_setup, fill, stroke_out, outer_effects) = {
            let atlas_layout = crate::TextureAtlas::bind_group_layout(device);
            let storage_layout = renderer.storage_bind_group_layout.as_ref();
            let inp = |label: &'static str| {
                let _ = label;
                MsdfPipelineInput {
                    atlas_bind_group_layout: &atlas_layout,
                    storage_buffer_layout: storage_layout,
                    surface_format,
                }
            };

            let stencil_setup = msdf_stencil_setup_pipeline(device, inp("setup"), features);
            let fill = msdf_fill_pipeline(device, inp("fill"), features);
            let stroke_out = features
                .intersects(Features::STROKE_OUT)
                .then(|| msdf_stroke_out_pipeline(device, inp("stroke_out"), features));
            let outer_effects = features
                .intersects(Features::GLOW_OUT | Features::SHADOW)
                .then(|| msdf_outer_effects_pipeline(device, inp("outer"), features));

            (stencil_setup, fill, stroke_out, outer_effects)
        };

        renderer.stencil_setup_pipeline = Some(stencil_setup);
        renderer.fill_pipeline = Some(fill);
        renderer.stroke_out_pipeline = stroke_out;
        renderer.outer_effects_pipeline = outer_effects;
        renderer
    }

    pub fn with_custom_pipeline(
        msdf_pipeline: impl FnOnce(&wgpu::Device, MsdfPipelineInput) -> wgpu::RenderPipeline,
        rasterized_pipeline: impl FnOnce(&wgpu::Device, RasterizedPipelineInput) -> wgpu::RenderPipeline,
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        let atlas = atlas::TextureAtlas::new(device, atlas_descriptor);

        // Uniform buffer: vec2f screen_size.
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff uniform buffer"),
            size: 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("klyff uniform bind group layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            });
        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("klyff uniform bind group"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        let storage_bind_group_layout = features.needs_storage().then(|| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("klyff glyph effect storage buffer layout"),
                entries: &[wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                }],
            })
        });
        let storage_buf = features.needs_storage().then(|| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("klyff glyph effect storage buffer"),
                size: 1024,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            EffectStorageBuffer {
                buffer,
                write: vec![],
                index_lookup: vec![],
            }
        });
        let gpu_index_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff msdf index buffer"),
            size: 1024,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gpu_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff msdf vertex buffer"),
            size: 1024,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gpu_rasterize_index_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff rasterized index buffer"),
            size: 1024,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let gpu_rasterize_vertex_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff rasterized index buffer"),
            size: 1024,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let atlas_bind_group_layout = crate::TextureAtlas::bind_group_layout(device);
        let pipeline = msdf_pipeline(
            device,
            MsdfPipelineInput {
                atlas_bind_group_layout: &atlas_bind_group_layout,
                storage_buffer_layout: storage_bind_group_layout.as_ref(),
                surface_format,
            },
        );
        let rasterize_pipeline = rasterized_pipeline(
            device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_bind_group_layout,
                surface_format,
            },
        );

        Self {
            atlas,
            uniform_buf,
            uniform_bind_group,
            vertex_buf: Vec::new(),
            index_buf: Vec::new(),
            gpu_vertex_buf,
            gpu_index_buf,
            msdf_index_count: 0,
            pipeline,
            rasterize_vertex_buf: Vec::new(),
            rasterize_index_buf: Vec::new(),
            gpu_rasterize_vertex_buf,
            gpu_rasterize_index_buf,
            rasterize_index_count: 0,
            rasterize_pipeline,
            storage_buf,
            storage_bind_group_layout,
            storage_bind_group: None,
            enabled_features: features,
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
            use_stencil: false,
            stencil_setup_pipeline: None,
            fill_pipeline: None,
            stroke_out_pipeline: None,
            outer_effects_pipeline: None,
            stencil_texture: None,
            stencil_texture_view: None,
            stencil_texture_size: (0, 0),
        }
    }

    /// Returns a depth-stencil attachment descriptor suitable for use in a `RenderPassDescriptor`.
    ///
    /// Returns `None` when the renderer was not created with [`TextRenderer::with_stencil_effects`].
    /// When `Some`, the attachment clears the stencil buffer to 0 at the start of each pass and
    /// discards the result afterwards (no stencil data is preserved between frames).
    ///
    /// Pass the return value directly to `RenderPassDescriptor::depth_stencil_attachment`.
    pub fn stencil_attachment(&self) -> Option<wgpu::RenderPassDepthStencilAttachment<'_>> {
        self.stencil_texture_view
            .as_ref()
            .map(|view| wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: None,
                stencil_ops: Some(wgpu::Operations {
                    load: wgpu::LoadOp::Clear(0),
                    store: wgpu::StoreOp::Discard,
                }),
            })
    }

    pub fn prepare<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cmd_encoder: &mut wgpu::CommandEncoder,
        font_system: &mut cosmic_text::FontSystem,
        surface_size: (u32, u32),
        texts: impl IntoIterator<Item = &'a Text>,
    ) {
        self.atlas.start_of_frame();
        self.vertex_buf.clear();
        self.index_buf.clear();
        self.rasterize_vertex_buf.clear();
        self.rasterize_index_buf.clear();
        if let Some(storage_buf) = &mut self.storage_buf {
            storage_buf.write.clear();
            storage_buf.index_lookup.clear();
        }
        let (surface_width, surface_height) = surface_size;

        // Reallocate the stencil texture when the surface size changes.
        if self.use_stencil {
            let needs_new = self.stencil_texture.is_none()
                || self.stencil_texture_size != (surface_width, surface_height);
            if needs_new {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("klyff stencil texture"),
                    size: wgpu::Extent3d {
                        width: surface_width,
                        height: surface_height,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::Stencil8,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                });
                self.stencil_texture_view = Some(tex.create_view(&Default::default()));
                self.stencil_texture = Some(tex);
                self.stencil_texture_size = (surface_width, surface_height);
            }
        }

        let mut storage_buf_index = 0;
        let mut vertex_buf_index = 0;
        let mut rasterized_vertex_buf_index = 0;

        for text in texts {
            for layout_run in text.text_buffer.layout_runs() {
                for glyph in layout_run.glyphs {
                    let Some(font_data) = FontData::from_glyph(font_system, glyph) else {
                        log::warn!("Font {:?} not found, skipping glyph", glyph.font_id);
                        continue;
                    };
                    let cached_glyph = match self.atlas.retrieve_or_generate_glyph(
                        GlyphKey::from_glyph(&glyph),
                        &font_data,
                        &mut self.msdf_generator,
                        text.atlas_padding,
                        &device,
                        &queue,
                        cmd_encoder,
                    ) {
                        Ok(glyph) => glyph,
                        Err(e) => {
                            //TODO: more sophisticated error handling because this will spam log
                            log::error!("Error processing glyph: {}", e);
                            continue;
                        }
                    };

                    let (msdf_em_size, region, bounds_em) = match cached_glyph {
                        CachedGlyph::EmptyGlyph => continue,
                        CachedGlyph::Rasterized { region, bounds_em } => (None, region, bounds_em),
                        CachedGlyph::DistanceField {
                            region,
                            em_size,
                            bounds_em,
                        } => (Some(em_size), region, bounds_em),
                    };
                    let glyph_size = bounds_em.max - bounds_em.min;
                    let glyph_w = glyph_size.x * glyph.font_size * text.scale;
                    let glyph_h = glyph_size.y * glyph.font_size * text.scale;
                    let (atlas_width, atlas_height, _) = self.atlas.atlas_size();

                    // Convert from font space (Y-up, pen origin) to screen space (Y-down).
                    let pen_x = text.region.min.x + (glyph.x + glyph.x_offset) * text.scale;
                    let pen_y = text.region.min.y
                        + (layout_run.line_y + glyph.y + glyph.y_offset) * text.scale;
                    let glyph_x = pen_x + bounds_em.min.x * glyph.font_size * text.scale;
                    let glyph_y = pen_y - bounds_em.max.y * glyph.font_size * text.scale;

                    // For MSDF glyphs, expand the screen rect and UV to include the atlas
                    // padding so that outer effects (glow, stroke, shadow) have room to render
                    // beyond the tight glyph outline.
                    let (rect, uv) = if msdf_em_size.is_some() {
                        let ppem = self.atlas.ppem();
                        let expand_x =
                            region.padding_x as f32 / ppem * glyph.font_size * text.scale;
                        let expand_y =
                            region.padding_y as f32 / ppem * glyph.font_size * text.scale;
                        (
                            Rect {
                                min: glam::vec2(glyph_x - expand_x, glyph_y - expand_y),
                                max: glam::vec2(
                                    glyph_x + glyph_w + expand_x,
                                    glyph_y + glyph_h + expand_y,
                                ),
                            },
                            Rect {
                                min: glam::vec2(
                                    region.min_x as f32 / atlas_width as f32,
                                    region.min_y as f32 / atlas_height as f32,
                                ),
                                max: glam::vec2(
                                    (region.min_x + region.width) as f32 / atlas_width as f32,
                                    (region.min_y + region.height) as f32 / atlas_height as f32,
                                ),
                            },
                        )
                    } else {
                        (
                            Rect {
                                min: glam::vec2(glyph_x, glyph_y),
                                max: glam::vec2(glyph_x + glyph_w, glyph_y + glyph_h),
                            },
                            Rect {
                                min: glam::vec2(
                                    region.inner_x() as f32 / atlas_width as f32,
                                    region.inner_y() as f32 / atlas_height as f32,
                                ),
                                max: glam::vec2(
                                    (region.inner_x() + region.inner_width()) as f32
                                        / atlas_width as f32,
                                    (region.inner_y() + region.inner_height()) as f32
                                        / atlas_height as f32,
                                ),
                            },
                        )
                    };

                    let mut finished_glyph = Glyph {
                        rect,
                        uv,
                        layer: region.layer,
                        style_override: None,
                    };
                    if let Some(map) = &text.per_glyph_effect {
                        finished_glyph = map(finished_glyph);
                    }

                    let uvws = [
                        glam::vec3(
                            finished_glyph.uv.min.x,
                            finished_glyph.uv.min.y,
                            finished_glyph.layer as f32,
                        ),
                        glam::vec3(
                            finished_glyph.uv.min.x,
                            finished_glyph.uv.max.y,
                            finished_glyph.layer as f32,
                        ),
                        glam::vec3(
                            finished_glyph.uv.max.x,
                            finished_glyph.uv.min.y,
                            finished_glyph.layer as f32,
                        ),
                        glam::vec3(
                            finished_glyph.uv.max.x,
                            finished_glyph.uv.max.y,
                            finished_glyph.layer as f32,
                        ),
                    ];
                    let positions = [
                        glam::vec2(finished_glyph.rect.min.x, finished_glyph.rect.min.y),
                        glam::vec2(finished_glyph.rect.min.x, finished_glyph.rect.max.y),
                        glam::vec2(finished_glyph.rect.max.x, finished_glyph.rect.min.y),
                        glam::vec2(finished_glyph.rect.max.x, finished_glyph.rect.max.y),
                    ];

                    if let Some(_em_size) = msdf_em_size
                        && let Some(storage_buf) = self.storage_buf.as_mut()
                    {
                        // Cap outer effect radii so they never exceed the atlas padding.
                        // Radii larger than the padding would try to render in SDF data
                        // that doesn't exist, producing visual artifacts.
                        let pixels_per_em = glyph.font_size * text.scale;
                        let max_outer_radius =
                            pixels_per_em * region.padding_x as f32 / self.atlas.ppem();

                        let style_override_owned = finished_glyph.style_override.take();
                        let (glyph_style_key, style): (TextStyleKey, &TextStyle) = if let Some(so) =
                            &style_override_owned
                        {
                            (
                                to_style_key(so, self.enabled_features, max_outer_radius),
                                so,
                            )
                        } else {
                            (
                                to_style_key(&text.style, self.enabled_features, max_outer_radius),
                                &text.style,
                            )
                        };

                        let existing_index = storage_buf
                            .index_lookup
                            .iter()
                            .find_map(|(key, index)| (key == &glyph_style_key).then_some(*index));
                        let index = if let Some(index) = existing_index {
                            index
                        } else {
                            write_style_to_buf(
                                style,
                                self.enabled_features,
                                &mut storage_buf.write,
                                max_outer_radius,
                            );
                            storage_buf
                                .index_lookup
                                .push((glyph_style_key, storage_buf_index));
                            storage_buf_index += 1;
                            storage_buf_index - 1
                        };

                        if self.enabled_features.gradient_enabled() {
                            let grad_region = text.gradient_region.unwrap_or(text.region);
                            let grad_size = glam::vec2(grad_region.width(), grad_region.height());
                            for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                                let gradient_pos = (screen_pos - grad_region.min) / grad_size;
                                let vertex = VertexDataWithStorageAndGradient {
                                    uvw,
                                    screen_pos,
                                    effect_index: index as u32,
                                    em_size: pixels_per_em,
                                    gradient_pos,
                                };
                                self.vertex_buf
                                    .extend(bytemuck::cast_slice::<_, u8>(&[vertex]));
                            }
                        } else {
                            for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                                let vertex = VertexDataWithStorage {
                                    uvw,
                                    screen_pos,
                                    effect_index: index as u32,
                                    em_size: pixels_per_em,
                                };
                                self.vertex_buf
                                    .extend(bytemuck::cast_slice::<_, u8>(&[vertex]));
                            }
                        }

                        self.index_buf.extend([
                            vertex_buf_index,
                            vertex_buf_index + 1,
                            vertex_buf_index + 2,
                            vertex_buf_index + 2,
                            vertex_buf_index + 1,
                            vertex_buf_index + 3,
                        ]);
                        vertex_buf_index += 4;
                    } else {
                        if msdf_em_size.is_some() {
                            let pixels_per_em = glyph.font_size * text.scale;
                            for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                                let vertex = VertexData {
                                    uvw,
                                    screen_pos,
                                    em_size: pixels_per_em,
                                };
                                self.vertex_buf
                                    .extend(bytemuck::cast_slice::<_, u8>(&[vertex]));
                            }

                            self.index_buf.extend([
                                vertex_buf_index,
                                vertex_buf_index + 1,
                                vertex_buf_index + 2,
                                vertex_buf_index + 2,
                                vertex_buf_index + 1,
                                vertex_buf_index + 3,
                            ]);
                            vertex_buf_index += 4;
                        } else {
                            for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                                let vertex = VertexDataRasterized { uvw, screen_pos };
                                self.rasterize_vertex_buf
                                    .extend(bytemuck::cast_slice::<_, u8>(&[vertex]));
                            }

                            self.rasterize_index_buf.extend([
                                rasterized_vertex_buf_index,
                                rasterized_vertex_buf_index + 1,
                                rasterized_vertex_buf_index + 2,
                                rasterized_vertex_buf_index + 2,
                                rasterized_vertex_buf_index + 1,
                                rasterized_vertex_buf_index + 3,
                            ]);
                            rasterized_vertex_buf_index += 4;
                        }
                    }
                }
            }
        }

        let screen_size = [surface_width as f32, surface_height as f32];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&screen_size));

        self.msdf_index_count = self.index_buf.len() as u32;
        if !self.vertex_buf.is_empty() {
            upload_buf(
                device,
                queue,
                &mut self.gpu_vertex_buf,
                &self.vertex_buf,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "klyff msdf vertex buffer",
            );
        }
        if !self.index_buf.is_empty() {
            let index_bytes = bytemuck::cast_slice::<u16, u8>(&self.index_buf);
            upload_buf(
                device,
                queue,
                &mut self.gpu_index_buf,
                index_bytes,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "klyff msdf index buffer",
            );
        }

        self.rasterize_index_count = self.rasterize_index_buf.len() as u32;
        if !self.rasterize_vertex_buf.is_empty() {
            upload_buf(
                device,
                queue,
                &mut self.gpu_rasterize_vertex_buf,
                &self.rasterize_vertex_buf,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "klyff rasterized vertex buffer",
            );
        }
        if !self.rasterize_index_buf.is_empty() {
            let index_bytes = bytemuck::cast_slice::<u16, u8>(&self.rasterize_index_buf);
            upload_buf(
                device,
                queue,
                &mut self.gpu_rasterize_index_buf,
                index_bytes,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "klyff rasterized index buffer",
            );
        }

        // Upload storage buffer for effects.
        if let Some(storage) = &mut self.storage_buf {
            if !storage.write.is_empty() {
                if storage.buffer.size() < storage.write.len() as u64 {
                    storage.buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                        label: Some("klyff glyph effect storage buffer"),
                        contents: &storage.write,
                        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                    });
                    // Recreate the bind group since the buffer handle changed.
                    self.storage_bind_group =
                        self.storage_bind_group_layout.as_ref().map(|layout| {
                            device.create_bind_group(&wgpu::BindGroupDescriptor {
                                label: Some("klyff storage bind group"),
                                layout,
                                entries: &[wgpu::BindGroupEntry {
                                    binding: 0,
                                    resource: storage.buffer.as_entire_binding(),
                                }],
                            })
                        });
                } else {
                    queue.write_buffer(&storage.buffer, 0, &storage.write);
                    // Lazily create bind group on first use.
                    if self.storage_bind_group.is_none() {
                        self.storage_bind_group =
                            self.storage_bind_group_layout.as_ref().map(|layout| {
                                device.create_bind_group(&wgpu::BindGroupDescriptor {
                                    label: Some("klyff storage bind group"),
                                    layout,
                                    entries: &[wgpu::BindGroupEntry {
                                        binding: 0,
                                        resource: storage.buffer.as_entire_binding(),
                                    }],
                                })
                            });
                    }
                }
            }
        }
    }

    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        if self.use_stencil && self.msdf_index_count > 0 {
            if let (Some(stencil_setup), Some(fill)) =
                (&self.stencil_setup_pipeline, &self.fill_pipeline)
            {
                // Bind groups and vertex/index buffers are set once and shared across all sub-passes.
                pass.set_bind_group(0, self.atlas.bind_group(), &[]);
                pass.set_bind_group(1, &self.uniform_bind_group, &[]);
                if let Some(storage_bg) = &self.storage_bind_group {
                    pass.set_bind_group(2, storage_bg, &[]);
                }
                pass.set_vertex_buffer(0, self.gpu_vertex_buf.slice(..));
                pass.set_index_buffer(self.gpu_index_buf.slice(..), wgpu::IndexFormat::Uint16);

                // Sub-pass 1: stamp stencil=1 for every glyph-interior pixel.
                pass.set_pipeline(stencil_setup);
                pass.set_stencil_reference(1);
                pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);

                // Sub-pass 2: fill + inner effects (stencil Always/Keep — draws everywhere).
                pass.set_pipeline(fill);
                pass.set_stencil_reference(0);
                pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);

                // Sub-pass 3: outer stroke (stencil Equal(0)/IncrementClamp — skips glyph bodies).
                if let Some(stroke_out) = &self.stroke_out_pipeline {
                    pass.set_pipeline(stroke_out);
                    pass.set_stencil_reference(0);
                    pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);
                }

                // Sub-pass 4: outer glow + shadow (stencil Equal(0)/Keep — skips glyph bodies and stroke).
                if let Some(outer) = &self.outer_effects_pipeline {
                    pass.set_pipeline(outer);
                    pass.set_stencil_reference(0);
                    pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);
                }
            }
        } else if self.msdf_index_count > 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, self.atlas.bind_group(), &[]);
            pass.set_bind_group(1, &self.uniform_bind_group, &[]);
            if let Some(storage_bg) = &self.storage_bind_group {
                pass.set_bind_group(2, storage_bg, &[]);
            }
            pass.set_vertex_buffer(0, self.gpu_vertex_buf.slice(..));
            pass.set_index_buffer(self.gpu_index_buf.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);
        }

        if self.rasterize_index_count > 0 {
            pass.set_pipeline(&self.rasterize_pipeline);
            pass.set_bind_group(0, self.atlas.bind_group(), &[]);
            pass.set_bind_group(1, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.gpu_rasterize_vertex_buf.slice(..));
            pass.set_index_buffer(
                self.gpu_rasterize_index_buf.slice(..),
                wgpu::IndexFormat::Uint16,
            );
            pass.draw_indexed(0..self.rasterize_index_count, 0, 0..1);
        }
    }
}

/// Upload `data` into GPU buffer, creating a new buffer if run out of space.
fn upload_buf(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    data: &[u8],
    usage: wgpu::BufferUsages,
    label: &str,
) {
    // wgpu requires buffer size and write_buffer data length to be a multiple of
    // COPY_BUFFER_ALIGNMENT (4 bytes).
    let padded_len = data
        .len()
        .next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT as usize);

    if buffer.size() >= padded_len as u64 {
        queue.write_buffer(&buffer, 0, data);
    }

    // Allocate a new buffer. Pad with zeros if needed.
    *buffer = if padded_len == data.len() {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: data,
            usage,
        })
    } else {
        let mut padded = data.to_vec();
        padded.resize(padded_len, 0u8);
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &padded,
            usage,
        })
    };
}
