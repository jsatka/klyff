mod atlas;
mod cache;
mod pipelines;
mod types;

pub use atlas::TextureAtlas;
pub use cosmic_text;
pub use types::{
    Color, FontId, Glow, Glyph, Gradient, Outline, Rect, Shadow, Text, TextStyle, VertexData,
    VertexDataWithStorage,
};

use crate::{
    atlas::{GlyphKey, TextureAtlasDescriptor},
    pipelines::{MsdfPipelineInput, RasterizedPipelineInput, msdf_pipeline, rasterized_pipeline},
};

pub struct TextResources {
    atlas: atlas::TextureAtlas,

    /// Cached layout used to build atlas bind groups; shared by both pipelines.
    atlas_bind_group_layout: wgpu::BindGroupLayout,

    /// Pipeline for MSDF (vector) glyphs.
    pipeline: wgpu::RenderPipeline,
    vertex_buf: Vec<u8>,
    index_buf: Vec<u16>,

    /// Pipeline for rasterized colour-bitmap glyphs.
    rasterize_pipeline: wgpu::RenderPipeline,
    rasterize_vertex_buf: Vec<u8>,
    rasterize_index_buf: Vec<u16>,

    /// Storage buffer for per-glyph effect data (outline, glow, shadow).
    /// Allocated only when at least one of those features is enabled.
    storage_buf: Option<EffectStorageBuffer>,
    enabled_features: Features,
    msdf_generator: klyff_msdf::MsdfGenerator,
}
struct EffectStorageBuffer {
    buffer: wgpu::Buffer,
    write: Vec<u8>,
    index_lookup: Vec<(TextStyleKey, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
struct TextStyleKey {
    color: Option<Color>,
    gradient: Option<Gradient>,
    stroke_out: Option<Outline>,
    stroke_in: Option<Outline>,
    glow_out: Option<Glow>,
    glow_in: Option<Glow>,
    shadow: Option<Shadow>,
}

bitflags::bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Features: u32 {
        const COLOR = 1 << 0;
        const GRADIENT = 1 << 1;
        const STROKE_OUT = 1 << 2;
        const STROKE_OUT_GRADIENT = 1 << 3;
        const STROKE_IN = 1 << 4;
        const STROKE_IN_GRADIENT = 1 << 5;
        const GLOW_OUT = 1 << 6;
        const GLOW_IN = 1 << 7;
        const SHADOW = 1 << 8;
    }
}

impl TextResources {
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

    pub fn with_all_features(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        Self::with_features(Features::all(), device, surface_format, atlas_descriptor)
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

    pub fn with_custom_pipeline(
        msdf_pipeline: impl FnOnce(&wgpu::Device, MsdfPipelineInput) -> wgpu::RenderPipeline,
        rasterized_pipeline: impl FnOnce(&wgpu::Device, RasterizedPipelineInput) -> wgpu::RenderPipeline,
        features: Features,
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        atlas_descriptor: TextureAtlasDescriptor,
    ) -> Self {
        let atlas = TextureAtlas::new(device, atlas_descriptor);
        let atlas_bind_group_layout = TextureAtlas::bind_group_layout(device);

        let needs_storage = features.intersects(
            Features::STROKE_OUT
                | Features::STROKE_IN
                | Features::GLOW_OUT
                | Features::GLOW_IN
                | Features::SHADOW,
        );
        let storage_buf = needs_storage.then(|| {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("klyff glyph effect storage buffer"),
                // Placeholder size; will be reallocated as needed in `prepare`.
                size: 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            EffectStorageBuffer {
                buffer,
                write: vec![],
                index_lookup: vec![],
            }
        });
        let storage_buf_bg_layout = needs_storage.then(|| {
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

        let pipeline = msdf_pipeline(
            device,
            MsdfPipelineInput {
                atlas_bind_group_layout: &atlas_bind_group_layout,
                storage_buffer_layout: storage_buf_bg_layout.as_ref(),
                surface_format,
                _private_marker: (),
            },
        );
        let rasterize_pipeline = rasterized_pipeline(
            device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_bind_group_layout,
                surface_format,
                _private_marker: (),
            },
        );

        Self {
            atlas,
            atlas_bind_group_layout,
            vertex_buf: Vec::new(),
            index_buf: Vec::new(),
            pipeline,
            rasterize_vertex_buf: Vec::new(),
            rasterize_index_buf: Vec::new(),
            rasterize_pipeline,
            storage_buf,
            enabled_features: features,
            msdf_generator: klyff_msdf::MsdfGenerator::new(),
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cmd_encoder: &mut wgpu::CommandEncoder,
        texts: impl IntoIterator<Item = Text>,
    ) {
        self.vertex_buf.clear();
        self.index_buf.clear();
        self.rasterize_vertex_buf.clear();
        self.rasterize_index_buf.clear();
        if let Some(storage_buf) = &mut self.storage_buf {
            storage_buf.write.clear();
            storage_buf.index_lookup.clear();
        }

        let mut storage_buf_index = 0;
        let mut vertex_buf_index = 0;
        let mut rasterized_vertex_buf_index = 0;

        for text in texts {
            let style_key = to_style_key(&text.style, self.enabled_features);
            for layout_run in text.text_buffer.layout_runs() {
                for glyph in layout_run.glyphs {
                    let cached_glyph = match self.atlas.retrieve_or_generate_glyph(
                        GlyphKey {
                            font: todo!(),
                            font_size: todo!(),
                            id: todo!(),
                        },
                        todo!("font data"),
                        &mut self.msdf_generator,
                        &device,
                        &queue,
                        &mut cmd_encoder,
                    ) {
                        Ok(glyph) => glyph,
                        Err(e) => {
                            //todo: more sophisticated error handling because this will spam log
                            log::error!("Error processing glyph: {}", e);
                            continue;
                        }
                    };

                    let (is_rasterized, region) = match cached_glyph {
                        atlas::CachedGlyph::EmptyGlyph => continue,
                        atlas::CachedGlyph::Rasterized(region) => (true, region),
                        atlas::CachedGlyph::DistanceField(region) => (false, region),
                    };
                    let mut finished_glyph = Glyph {
                        rect: todo!("rect of the glyph on screen"),
                        uv: Rect {
                            min: glam::vec2(region.min_x, region.min_y),
                            max: glam::vec2(
                                region.min_x + region.width,
                                region.min_y + region.height,
                            ),
                        },
                        layer: region.layer,
                        style_override: None,
                    };
                    if let Some(map) = text.per_glyph_effect {
                        finished_glyph = map(finished_glyph);
                    }

                    let (style_key, style) =
                        if let Some(style_override) = finished_glyph.style_override {
                            (
                                to_style_key(&style_override, self.enabled_features),
                                &style_override,
                            )
                        } else {
                            (style_key, &text.style)
                        };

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

                    if !is_rasterized && let Some(storage_buf) = self.storage_buf.as_mut() {
                        let existing_index = storage_buf
                            .index_lookup
                            .iter()
                            .find_map(|(key, index)| (key == &style_key).then_some(*index));
                        let index = if let Some(index) = existing_index {
                            index
                        } else {
                            write_style_to_buf(
                                &style,
                                self.enabled_features,
                                &mut storage_buf.write,
                            );
                            storage_buf
                                .index_lookup
                                .push((style_key, storage_buf_index));
                            storage_buf_index += 1;
                            storage_buf_index - 1
                        };

                        for (uvw, pos) in std::iter::zip(uvws, positions) {
                            let vertex = VertexDataWithStorage {
                                uvw,
                                pos,
                                storage_index: index as u32,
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
                        if is_rasterized {
                            for (uvw, pos) in std::iter::zip(uvws, positions) {
                                let vertex = VertexData { uvw, pos };
                                self.rasterize_vertex_buf
                                    .extend(bytemuck::cast_slice::<_, u8>(&[vertex]));
                            }

                            self.index_buf.extend([
                                rasterized_vertex_buf_index,
                                rasterized_vertex_buf_index + 1,
                                rasterized_vertex_buf_index + 2,
                                rasterized_vertex_buf_index + 2,
                                rasterized_vertex_buf_index + 1,
                                rasterized_vertex_buf_index + 3,
                            ]);
                            rasterized_vertex_buf_index += 4;
                        } else {
                            for (uvw, pos) in std::iter::zip(uvws, positions) {
                                let vertex = VertexData { uvw, pos };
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
                        }
                    }
                }
            }
        }

        // Copy data to gpu (storage buf, vertex buf, index buf)
        todo!();
    }

    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        // set all the buffers then render
        todo!();
    }
}

fn to_style_key(style: &TextStyle, enb: Features) -> TextStyleKey {
    fn feat<T>(feature: Features, if_contain: Features, then_val: T) -> Option<T> {
        feature.contains(if_contain).then_some(then_val)
    }
    TextStyleKey {
        color: feat(enb, Features::COLOR, style.color),
        gradient: feat(enb, Features::GRADIENT, style.gradient),
        stroke_out: feat(
            enb,
            Features::STROKE_OUT,
            Outline {
                gradient: feat(
                    enb,
                    Features::STROKE_OUT_GRADIENT,
                    style.stroke_out.gradient,
                )
                .unwrap_or_default(),
                ..style.stroke_out
            },
        ),
        stroke_in: feat(
            enb,
            Features::STROKE_IN,
            Outline {
                gradient: feat(enb, Features::STROKE_IN_GRADIENT, style.stroke_in.gradient)
                    .unwrap_or_default(),
                ..style.stroke_in
            },
        ),
        glow_out: feat(enb, Features::GLOW_OUT, style.glow_out),
        glow_in: feat(enb, Features::GLOW_IN, style.glow_in),
        shadow: feat(enb, Features::SHADOW, style.shadow),
    }
}

fn write_style_to_buf(style: &TextStyle, feat: Features, write: &mut Vec<u8>) {
    // Extend the vec with data from style, flattened to bytes to be sent to gpu.
    // Skip writing data that are not enabled in features.
    todo!()
}
