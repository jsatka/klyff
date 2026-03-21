mod atlas;
mod cache;
mod pipelines;
mod types;

pub use atlas::TextureAtlas;
pub use cosmic_text;
pub use types::{
    Color, FontId, Glow, Glyph, Outline, Rect, Shadow, Text, TextStyle, VertexData,
    VertexDataWithStorage,
};

use crate::{
    atlas::TextureAtlasDescriptor,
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
}
struct EffectStorageBuffer {
    buffer: wgpu::Buffer,
    write: Vec<u8>,
    cursor: usize,
    offset_lookup: Vec<(TextStyleKey, usize)>,
}

#[derive(Debug, Clone, PartialEq)]
struct TextStyleKey {
    color: Option<Color>,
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
                cursor: 0,
                offset_lookup: vec![],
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
        }
    }

    pub fn prepare(&mut self, texts: impl IntoIterator<Item = Text>) {
        let _ = texts;
        todo!()
    }

    pub fn render(&self, pass: &mut wgpu::RenderPass<'_>) {
        let _ = pass;
        todo!()
    }
}
