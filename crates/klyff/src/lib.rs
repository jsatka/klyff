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
use wgpu::util::DeviceExt as _;

pub struct TextResources {
    atlas: atlas::TextureAtlas,

    /// Cached layout used to build atlas bind groups; shared by both pipelines.
    atlas_bind_group_layout: wgpu::BindGroupLayout,
    /// Bind group for the current atlas texture. Recreated whenever the atlas grows.
    atlas_bind_group: wgpu::BindGroup,

    /// Uniform buffer holding `[screen_width_f32, screen_height_f32]`.
    uniform_buf: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,

    /// Pipeline for MSDF (vector) glyphs.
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
        let atlas_bind_group = atlas.create_bind_group(device, &atlas_bind_group_layout);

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

        let needs_storage = features.intersects(
            Features::STROKE_OUT
                | Features::STROKE_IN
                | Features::GLOW_OUT
                | Features::GLOW_IN
                | Features::SHADOW,
        );
        let storage_bind_group_layout = needs_storage.then(|| {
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
        let storage_buf = needs_storage.then(|| {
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

        let pipeline = msdf_pipeline(
            device,
            MsdfPipelineInput {
                atlas_bind_group_layout: &atlas_bind_group_layout,
                storage_buffer_layout: storage_bind_group_layout.as_ref(),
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
            atlas_bind_group,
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
        }
    }

    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        cmd_encoder: &mut wgpu::CommandEncoder,
        surface_width: u32,
        surface_height: u32,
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
        let mut vertex_buf_index = 0u16;
        let mut rasterized_vertex_buf_index = 0u16;

        for text in texts {
            let style_key = to_style_key(&text.style, self.enabled_features);
            for layout_run in text.text_buffer.layout_runs() {
                for glyph in layout_run.glyphs {
                    let cached_glyph = match self.atlas.retrieve_or_generate_glyph(
                        GlyphKey {
                            font: FontId {},
                            // font_size is stored as 1/10ths of a pixel so it can be
                            // used directly for rasterization: `key.font_size as f32 / 10`.
                            font_size: (glyph.font_size * 10.0).round() as u32,
                            id: skrifa::GlyphId::from(glyph.glyph_id),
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

                    // Convert atlas-normalized region to screen-space rect.
                    // The atlas stores glyphs at DEFAULT_PPEM pixels/em; scale to font_size.
                    let scale = glyph.font_size / atlas::DEFAULT_PPEM;
                    let glyph_w = region.width_pixel as f32 * scale * text.scale;
                    let glyph_h = region.height_pixel as f32 * scale * text.scale;
                    let glyph_x = text.region.min.x + (glyph.x + glyph.x_offset) * text.scale;

                    // line_y is the baseline; subtract ascent approximated by glyph height.
                    let glyph_y = text.region.min.y
                        + (layout_run.line_y + glyph.y_offset) * text.scale
                        - glyph_h;

                    let mut finished_glyph = Glyph {
                        rect: Rect {
                            min: glam::vec2(glyph_x, glyph_y),
                            max: glam::vec2(glyph_x + glyph_w, glyph_y + glyph_h),
                        },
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

                            self.rasterize_index_buf.extend([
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

        // Upload screen size uniform.
        let screen_size = [surface_width as f32, surface_height as f32];
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::cast_slice(&screen_size));

        // Upload MSDF vertex/index buffers.
        self.msdf_index_count = self.index_buf.len() as u32;
        if !self.vertex_buf.is_empty() {
            upload_or_create(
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
            upload_or_create(
                device,
                queue,
                &mut self.gpu_index_buf,
                index_bytes,
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "klyff msdf index buffer",
            );
        }

        // Upload rasterized vertex/index buffers.
        self.rasterize_index_count = self.rasterize_index_buf.len() as u32;
        if !self.rasterize_vertex_buf.is_empty() {
            upload_or_create(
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
            upload_or_create(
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

        // Recreate atlas bind group in case the atlas texture grew during glyph uploads.
        self.atlas_bind_group = self
            .atlas
            .create_bind_group(device, &self.atlas_bind_group_layout);
    }

    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        // Draw MSDF glyphs.
        if self.msdf_index_count > 0 {
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.atlas_bind_group, &[]);
            pass.set_bind_group(1, &self.uniform_bind_group, &[]);
            if let Some(storage_bg) = &self.storage_bind_group {
                pass.set_bind_group(2, storage_bg, &[]);
            }
            pass.set_vertex_buffer(0, self.gpu_vertex_buf.slice(..));
            pass.set_index_buffer(self.gpu_index_buf.slice(..), wgpu::IndexFormat::Uint16);
            pass.draw_indexed(0..self.msdf_index_count, 0, 0..1);
        }

        // Draw rasterized (colour bitmap) glyphs.
        if self.rasterize_index_count > 0 {
            pass.set_pipeline(&self.rasterize_pipeline);
            pass.set_bind_group(0, &self.atlas_bind_group, &[]);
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

/// Write per-glyph effect data to `write`, matching the WGSL `Effect` struct layout.
///
/// Only fields corresponding to enabled `feat` flags are emitted. Each field is
/// written at its natural WGSL alignment (vec4f → 16, vec2f → 8, f32 → 4).
/// The struct is padded to a multiple of 16 bytes at the end so that an
/// `array<Effect>` in the storage buffer has the correct element stride.
fn write_style_to_buf(style: &TextStyle, feat: Features, write: &mut Vec<u8>) {
    /// Align the buffer to `align` bytes by appending zero padding.
    fn align_to(buf: &mut Vec<u8>, align: usize) {
        let rem = buf.len() % align;
        if rem != 0 {
            buf.extend(std::iter::repeat_n(0u8, align - rem));
        }
    }

    macro_rules! push_f32 {
        ($v:expr) => {{
            align_to(write, 4);
            write.extend($v.to_ne_bytes());
        }};
    }
    macro_rules! push_vec2 {
        ($v:expr) => {{
            align_to(write, 8);
            let v: glam::Vec2 = $v;
            write.extend(v.x.to_ne_bytes());
            write.extend(v.y.to_ne_bytes());
        }};
    }
    macro_rules! push_vec4 {
        ($v:expr) => {{
            align_to(write, 16);
            let v: glam::Vec4 = $v;
            write.extend(v.x.to_ne_bytes());
            write.extend(v.y.to_ne_bytes());
            write.extend(v.z.to_ne_bytes());
            write.extend(v.w.to_ne_bytes());
        }};
    }
    macro_rules! push_color {
        ($c:expr) => {
            push_vec4!(($c).0)
        };
    }

    // Fields match the order in msdf.wgsl's Effect struct, conditioned on the
    // same feature flags used by the preprocessor.

    if feat.intersects(Features::COLOR | Features::GRADIENT) {
        push_color!(style.color);
    }
    if feat.contains(Features::GRADIENT) {
        push_color!(style.gradient.second_color);
        push_vec2!(style.gradient.direction);
    }
    if feat.intersects(Features::STROKE_OUT | Features::STROKE_OUT_GRADIENT) {
        push_color!(style.stroke_out.color);
        push_f32!(style.stroke_out.width);
    }
    if feat.contains(Features::STROKE_OUT_GRADIENT) {
        push_color!(style.stroke_out.gradient.second_color);
        push_vec2!(style.stroke_out.gradient.direction);
    }
    if feat.intersects(Features::STROKE_IN | Features::STROKE_IN_GRADIENT) {
        push_color!(style.stroke_in.color);
        push_f32!(style.stroke_in.width);
    }
    if feat.contains(Features::STROKE_IN_GRADIENT) {
        push_color!(style.stroke_in.gradient.second_color);
        push_vec2!(style.stroke_in.gradient.direction);
    }
    if feat.contains(Features::GLOW_OUT) {
        push_color!(style.glow_out.color);
        push_f32!(style.glow_out.size);
    }
    if feat.contains(Features::GLOW_IN) {
        push_color!(style.glow_in.color);
        push_f32!(style.glow_in.size);
        push_f32!(style.glow_in.spread);
    }
    if feat.contains(Features::SHADOW) {
        push_color!(style.shadow.color);
        push_vec2!(style.shadow.dir);
        push_f32!(style.shadow.size);
        push_f32!(style.shadow.spread);
    }

    // Pad the struct to a multiple of 16 so array<Effect> stride is correct.
    align_to(write, 16);
}

/// Upload `data` into a GPU buffer, reusing `existing` if it is large enough.
/// Returns the buffer that now holds the data (possibly a newly created one).
fn upload_or_create(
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
