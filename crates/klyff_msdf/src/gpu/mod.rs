//! GPU-accelerated glyph generation utilities.

#![cfg(feature = "wgpu")]
use bytemuck::{Pod, Zeroable};

use crate::MtsdfEncoding;
use crate::generator::GlyphOutline;
use crate::math_segment::Segment;
use crate::segment_soa::SegmentSoa;

/// Axis-aligned region of an atlas texture to render a glyph into.
///
/// Coordinates are in pixels, on a specific texture array layer. For a plain
/// 2D (non-array) texture, `layer` must be 0.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AtlasRegion {
    pub layer: u32,
    pub min_x: u32,
    pub min_y: u32,
    pub width: u32,
    pub height: u32,
    pub padding_x: u32,
    pub padding_y: u32,
}

/// Hard per-glyph limits for untrusted or unexpectedly complex font outlines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GenerationLimits {
    pub max_segments_per_glyph: u32,
    pub max_texels_per_glyph: u64,
    pub max_texel_segment_work: u64,
}

impl Default for GenerationLimits {
    fn default() -> Self {
        Self {
            max_segments_per_glyph: 1_024,
            max_texels_per_glyph: 262_144,
            max_texel_segment_work: 16_000_000,
        }
    }
}

/// Estimated brute-force generation work for one glyph.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GlyphWorkEstimate {
    pub segments: u32,
    pub texels: u64,
    pub texel_segment_work: u64,
}

/// Work recorded by a successful [`MtsdfGpuWriter::write_glyphs`] call.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct GenerationBatchStats {
    pub glyphs: u32,
    pub segments: u64,
    pub texels: u64,
    pub texel_segment_work: u64,
    pub layers: u32,
}

/// Deterministic validation failures detected before GPU commands are recorded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GpuWriterError {
    InvalidRegion(&'static str),
    InsufficientPadding {
        padding_x: u32,
        padding_y: u32,
        required: u32,
    },
    TooManySegments {
        actual: u32,
        limit: u32,
    },
    TooManyTexels {
        actual: u64,
        limit: u64,
    },
    TooMuchWork {
        actual: u64,
        limit: u64,
    },
    BatchOverflow,
    UnsupportedTexture,
    AtlasLayerOutOfBounds {
        layer: u32,
        layers: u32,
    },
    AtlasRegionOutOfBounds,
}

impl std::fmt::Display for GpuWriterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidRegion(reason) => write!(f, "invalid atlas region: {reason}"),
            Self::InsufficientPadding {
                padding_x,
                padding_y,
                required,
            } => write!(
                f,
                "atlas padding ({padding_x}, {padding_y}) is smaller than range {required}"
            ),
            Self::TooManySegments { actual, limit } => {
                write!(f, "glyph has {actual} segments; limit is {limit}")
            }
            Self::TooManyTexels { actual, limit } => {
                write!(f, "glyph covers {actual} texels; limit is {limit}")
            }
            Self::TooMuchWork { actual, limit } => {
                write!(
                    f,
                    "glyph requires {actual} texel-segment operations; limit is {limit}"
                )
            }
            Self::BatchOverflow => write!(f, "queued batch exceeds addressable buffer limits"),
            Self::UnsupportedTexture => write!(
                f,
                "target must be a render-attachable 2D Rgba8Unorm texture"
            ),
            Self::AtlasLayerOutOfBounds { layer, layers } => {
                write!(
                    f,
                    "atlas layer {layer} is outside texture with {layers} layers"
                )
            }
            Self::AtlasRegionOutOfBounds => write!(f, "atlas region exceeds texture bounds"),
        }
    }
}

impl std::error::Error for GpuWriterError {}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct SegmentGpu {
    from: [f32; 2],
    to: [f32; 2],
    mid: [f32; 2],
    tangent: [f32; 2],
    tangent_unit: [f32; 2],
    inv_tangent_len_sq: f32,
    color_mask: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Vertex {
    clip_pos: [f32; 2],
    bound_pos: [f32; 2],
    seg_from: u32,
    seg_to: u32,
    distance_scale: f32,
}

#[derive(Default)]
struct LayerBatch {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

/// Helper for generating MTSDF directly into a texture atlas on the GPU.
///
/// Create this once and stores across the app lifetime.
///
/// The shader always emits full MTSDF, however you can still write MSDF if the target
/// texture only has RGB channel. Typically RGBA texture is more common however, and as such
/// there is no reason not to store the full MTSDF.
pub struct MtsdfGpuWriter {
    pipeline: wgpu::RenderPipeline,
    bgl: wgpu::BindGroupLayout,

    segments: Vec<SegmentGpu>,
    layers: Vec<LayerBatch>,

    limits: GenerationLimits,
    queued_stats: GenerationBatchStats,
}

impl MtsdfGpuWriter {
    pub fn new(device: &wgpu::Device) -> Self {
        Self::with_limits(device, GenerationLimits::default())
    }

    pub fn with_limits(device: &wgpu::Device, limits: GenerationLimits) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("klyff_msdf gpu shader"),
            source: wgpu::ShaderSource::Wgsl(std::borrow::Cow::Borrowed(include_str!(
                "msdf_gen.wgsl"
            ))),
        });

        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("klyff_msdf gpu bgl"),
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
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("klyff_msdf gpu pipeline layout"),
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });

        let vertex_layout = wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Vertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &wgpu::vertex_attr_array![
                0 => Float32x2, // clip_pos
                1 => Float32x2, // bound_pos
                2 => Uint32,    // seg_from
                3 => Uint32,    // seg_to
                4 => Float32,   // signed-distance encoding scale
            ],
        };

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("klyff_msdf gpu pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[vertex_layout],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                cull_mode: None,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        Self {
            pipeline,
            bgl,
            segments: Vec::new(),
            layers: Vec::new(),
            limits,
            queued_stats: GenerationBatchStats::default(),
        }
    }

    /// Returns the hard limits applied by this writer.
    pub fn limits(&self) -> GenerationLimits {
        self.limits
    }

    /// Validates and estimates a glyph without changing the queued batch.
    pub fn estimate_glyph(
        &self,
        outline: &GlyphOutline<'_>,
        region: AtlasRegion,
        encoding: MtsdfEncoding,
    ) -> Result<GlyphWorkEstimate, GpuWriterError> {
        validate_region(region, encoding)?;

        let segments = u32::try_from(outline.generator.cached_segment_vec.len())
            .map_err(|_| GpuWriterError::BatchOverflow)?;
        if segments > self.limits.max_segments_per_glyph {
            return Err(GpuWriterError::TooManySegments {
                actual: segments,
                limit: self.limits.max_segments_per_glyph,
            });
        }

        let texels = u64::from(region.width)
            .checked_mul(u64::from(region.height))
            .ok_or(GpuWriterError::BatchOverflow)?;
        if texels > self.limits.max_texels_per_glyph {
            return Err(GpuWriterError::TooManyTexels {
                actual: texels,
                limit: self.limits.max_texels_per_glyph,
            });
        }

        let texel_segment_work = texels
            .checked_mul(u64::from(segments))
            .ok_or(GpuWriterError::BatchOverflow)?;
        if texel_segment_work > self.limits.max_texel_segment_work {
            return Err(GpuWriterError::TooMuchWork {
                actual: texel_segment_work,
                limit: self.limits.max_texel_segment_work,
            });
        }

        let _ = self
            .segments
            .len()
            .checked_add(segments as usize)
            .and_then(|count| u32::try_from(count).ok())
            .ok_or(GpuWriterError::BatchOverflow)?;

        Ok(GlyphWorkEstimate {
            segments,
            texels,
            texel_segment_work,
        })
    }

    /// Queue a glyph to be rasterized into `region` on the next call to [`Self::write_glyphs`].
    pub fn add_glyph(
        &mut self,
        outline: GlyphOutline<'_>,
        region: AtlasRegion,
        encoding: MtsdfEncoding,
    ) -> Result<GlyphWorkEstimate, GpuWriterError> {
        profiling::scope!("GpuMsdfWriter::add_glyph");
        let estimate = match self.estimate_glyph(&outline, region, encoding) {
            Ok(estimate) => estimate,
            Err(error) => {
                self.clear_pending();
                return Err(error);
            }
        };
        let segs = &outline.generator.cached_segment_vec;
        let soa = &outline.generator.cached_soa;
        let units_per_em = outline.units_per_em;
        let bound = outline.bound;

        let seg_from = self.segments.len() as u32;
        push_segments(&mut self.segments, segs, soa);
        let seg_to = self.segments.len() as u32;

        // Per-vertex bound positions at the 4 region corners. These extend
        // beyond `bound` by the padding-in-em on each side; interpolating them
        // across the quad gives exactly the per-pixel `pos` the CPU loop
        // computes from `xt` / `yt`.
        let total_w = region.width as f32;
        let total_h = region.height as f32;
        let inner_w = (region.width - 2 * region.padding_x).max(1) as f32;
        let inner_h = (region.height - 2 * region.padding_y).max(1) as f32;
        let px = region.padding_x as f32;
        let py = region.padding_y as f32;

        let bound_size = bound.max - bound.min;
        let bx = |uv_x: f32| bound.min.x + bound_size.x * (uv_x - px) / inner_w;
        // Y flip: memory row 0 corresponds to `total_h - 1` in CPU `y` indexing,
        // so the top of the framebuffer (uv.y = 0) maps to bound.max.y.
        let by = |uv_y: f32| bound.min.y + bound_size.y * (total_h - uv_y - py) / inner_h;

        // Clip-space corners of the region within its atlas layer.
        // Will be finalised in `write_glyphs` once the atlas size is known,
        // so for now store atlas-pixel coordinates in `clip_pos` and convert
        // at upload time. Use NaN guard to fail loudly if forgotten.
        let pxmin = region.min_x as f32;
        let pymin = region.min_y as f32;
        let pxmax = (region.min_x + region.width) as f32;
        let pymax = (region.min_y + region.height) as f32;

        let mk = |px_atlas: f32, py_atlas: f32, uv_x: f32, uv_y: f32| Vertex {
            clip_pos: [px_atlas, py_atlas],
            bound_pos: [bx(uv_x), by(uv_y)],
            seg_from,
            seg_to,
            distance_scale: encoding.distance_scale_for_font_units(units_per_em),
        };

        let layer = region.layer as usize;
        if self.layers.len() <= layer {
            self.layers.resize_with(layer + 1, LayerBatch::default);
        }
        let batch = &mut self.layers[layer];
        let v0 = batch.vertices.len() as u32;
        batch.vertices.push(mk(pxmin, pymin, 0.0, 0.0));
        batch.vertices.push(mk(pxmax, pymin, total_w, 0.0));
        batch.vertices.push(mk(pxmin, pymax, 0.0, total_h));
        batch.vertices.push(mk(pxmax, pymax, total_w, total_h));
        batch.indices.push(v0);
        batch.indices.push(v0 + 2);
        batch.indices.push(v0 + 1);
        batch.indices.push(v0 + 1);
        batch.indices.push(v0 + 2);
        batch.indices.push(v0 + 3);

        self.queued_stats.glyphs += 1;
        self.queued_stats.segments += u64::from(estimate.segments);
        self.queued_stats.texels += estimate.texels;
        self.queued_stats.texel_segment_work += estimate.texel_segment_work;
        Ok(estimate)
    }

    /// Upload all queued glyphs and run a render pass per touched atlas layer.
    ///
    /// `texture` may be either a `D2` or `D2Array` texture, as long as every
    /// queued [`AtlasRegion::layer`] is less than `texture.depth_or_array_layers()`.
    /// For a plain 2D texture this means all regions must have `layer == 0`.
    pub fn write_glyphs(
        &mut self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        texture: &wgpu::Texture,
    ) -> Result<GenerationBatchStats, GpuWriterError> {
        profiling::scope!("GpuMsdfWriter::write_glyphs");
        if self.layers.iter().all(|l| l.indices.is_empty()) {
            return Ok(GenerationBatchStats::default());
        }

        if texture.dimension() != wgpu::TextureDimension::D2
            || texture.format() != wgpu::TextureFormat::Rgba8Unorm
            || !texture
                .usage()
                .contains(wgpu::TextureUsages::RENDER_ATTACHMENT)
        {
            self.clear_pending();
            return Err(GpuWriterError::UnsupportedTexture);
        }

        let texture_layers = texture.depth_or_array_layers();
        let texture_width = texture.width();
        let texture_height = texture.height();
        for (layer_index, layer) in self.layers.iter().enumerate() {
            if layer.indices.is_empty() {
                continue;
            }
            if layer_index as u32 >= texture_layers {
                self.clear_pending();
                return Err(GpuWriterError::AtlasLayerOutOfBounds {
                    layer: layer_index as u32,
                    layers: texture_layers,
                });
            }
            if layer.vertices.iter().any(|vertex| {
                vertex.clip_pos[0] < 0.0
                    || vertex.clip_pos[1] < 0.0
                    || vertex.clip_pos[0] > texture_width as f32
                    || vertex.clip_pos[1] > texture_height as f32
            }) {
                self.clear_pending();
                return Err(GpuWriterError::AtlasRegionOutOfBounds);
            }
        }

        // Convert atlas-pixel `clip_pos` to NDC now that the atlas size is known.
        let tw = texture_width as f32;
        let th = texture_height as f32;
        for layer in &mut self.layers {
            for v in &mut layer.vertices {
                let px = v.clip_pos[0];
                let py = v.clip_pos[1];
                v.clip_pos = [(px / tw) * 2.0 - 1.0, 1.0 - (py / th) * 2.0];
            }
        }

        // Concatenate vertex/index data, recording per-layer offsets.
        let mut vertices_all: Vec<Vertex> = Vec::new();
        let mut indices_all: Vec<u32> = Vec::new();
        // (layer_index, base_vertex, index_start, index_count)
        let mut layer_draws: Vec<(u32, i32, u32, u32)> = Vec::new();
        for (layer_idx, layer) in self.layers.iter().enumerate() {
            if layer.indices.is_empty() {
                continue;
            }
            let base_vertex = vertices_all.len() as i32;
            let index_start = indices_all.len() as u32;
            vertices_all.extend_from_slice(&layer.vertices);
            indices_all.extend_from_slice(&layer.indices);
            let index_count = layer.indices.len() as u32;
            layer_draws.push((layer_idx as u32, base_vertex, index_start, index_count));
        }

        // Use immutable, per-flush buffers. Reusing a queue-written buffer across multiple
        // flushes recorded into the same command encoder is unsafe: every queue write executes
        // before that command buffer and earlier passes would observe the last batch's bytes.
        let seg_bytes: &[u8] = bytemuck::cast_slice(&self.segments);
        let segment_buf = create_initialized_buffer(
            device,
            "klyff_msdf segment storage",
            wgpu::BufferUsages::STORAGE,
            seg_bytes,
        );

        let v_bytes: &[u8] = bytemuck::cast_slice(&vertices_all);
        let vertex_buf = create_initialized_buffer(
            device,
            "klyff_msdf vertices",
            wgpu::BufferUsages::VERTEX,
            v_bytes,
        );

        let i_bytes: &[u8] = bytemuck::cast_slice(&indices_all);
        let index_buf = create_initialized_buffer(
            device,
            "klyff_msdf indices",
            wgpu::BufferUsages::INDEX,
            i_bytes,
        );

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("klyff_msdf bg"),
            layout: &self.bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: segment_buf.as_entire_binding(),
            }],
        });

        for (layer, base_vertex, index_start, index_count) in layer_draws {
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                label: Some("klyff_msdf atlas layer view"),
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("klyff_msdf write pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bind_group, &[]);
            pass.set_vertex_buffer(0, vertex_buf.slice(..));
            pass.set_index_buffer(index_buf.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(index_start..index_start + index_count, base_vertex, 0..1);
        }

        let mut stats = self.queued_stats;
        stats.layers = u32::try_from(
            self.layers
                .iter()
                .filter(|layer| !layer.indices.is_empty())
                .count(),
        )
        .unwrap_or(u32::MAX);
        self.clear_pending();
        Ok(stats)
    }

    /// Drops all queued CPU-side generation work without recording GPU commands.
    pub fn clear_pending(&mut self) {
        self.segments.clear();
        for layer in &mut self.layers {
            layer.vertices.clear();
            layer.indices.clear();
        }
        self.queued_stats = GenerationBatchStats::default();
    }

    /// Returns aggregate work queued since the last write/reset.
    pub fn pending_stats(&self) -> GenerationBatchStats {
        self.queued_stats
    }
}

const MAX_QUEUED_LAYERS: u32 = 2_048;

fn validate_region(region: AtlasRegion, encoding: MtsdfEncoding) -> Result<(), GpuWriterError> {
    if region.width == 0 || region.height == 0 {
        return Err(GpuWriterError::InvalidRegion(
            "width and height must be non-zero",
        ));
    }
    let padded_width = region
        .padding_x
        .checked_mul(2)
        .ok_or(GpuWriterError::InvalidRegion(
            "horizontal padding overflows",
        ))?;
    let padded_height = region
        .padding_y
        .checked_mul(2)
        .ok_or(GpuWriterError::InvalidRegion("vertical padding overflows"))?;
    if region.width <= padded_width || region.height <= padded_height {
        return Err(GpuWriterError::InvalidRegion(
            "padding leaves no non-empty glyph region",
        ));
    }
    if region.padding_x < encoding.range_texels() || region.padding_y < encoding.range_texels() {
        return Err(GpuWriterError::InsufficientPadding {
            padding_x: region.padding_x,
            padding_y: region.padding_y,
            required: encoding.range_texels(),
        });
    }
    region
        .min_x
        .checked_add(region.width)
        .ok_or(GpuWriterError::InvalidRegion("x extent overflows"))?;
    region
        .min_y
        .checked_add(region.height)
        .ok_or(GpuWriterError::InvalidRegion("y extent overflows"))?;
    if region.layer >= MAX_QUEUED_LAYERS {
        return Err(GpuWriterError::InvalidRegion(
            "layer exceeds the portable 2048-layer limit",
        ));
    }
    Ok(())
}

fn create_initialized_buffer(
    device: &wgpu::Device,
    label: &str,
    usage: wgpu::BufferUsages,
    bytes: &[u8],
) -> wgpu::Buffer {
    let size = (bytes.len() as u64).max(4).next_multiple_of(4);
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some(label),
        size,
        usage,
        mapped_at_creation: true,
    });
    {
        let mut mapped = buffer.slice(..bytes.len() as u64).get_mapped_range_mut();
        mapped.copy_from_slice(bytes);
    }
    buffer.unmap();
    buffer
}

fn push_segments(out: &mut Vec<SegmentGpu>, segs: &[Segment], soa: &SegmentSoa) {
    out.reserve(segs.len());
    for (i, seg) in segs.iter().enumerate() {
        out.push(SegmentGpu {
            from: seg.from.to_array(),
            to: seg.to.to_array(),
            mid: seg.mid.to_array(),
            tangent: soa.tangent[i].to_array(),
            tangent_unit: soa.tangent_unit[i].to_array(),
            inv_tangent_len_sq: soa.inv_tangent_len_sq[i],
            color_mask: soa.color_mask[i] as u32,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_device() -> Option<wgpu::Device> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .ok()?;
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("klyff_msdf test device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .ok()
        .map(|(device, _queue)| device)
    }

    #[test]
    fn shader_compiles() {
        let Some(device) = test_device() else {
            eprintln!("no wgpu adapter available; skipping shader_compiles");
            return;
        };

        let error_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _writer = MtsdfGpuWriter::new(&device);
        let err = pollster::block_on(error_scope.pop());
        assert!(
            err.is_none(),
            "shader/pipeline failed validation: {:?}",
            err
        );
    }

    #[cfg(feature = "skrifa")]
    #[test]
    fn validation_errors_clear_the_pending_batch() {
        use skrifa::{FontRef, MetadataProvider};

        let Some(device) = test_device() else {
            eprintln!("no wgpu adapter available; skipping writer transaction test");
            return;
        };
        let font = FontRef::new(include_bytes!("../../../../fonts/OpenSans-Regular.ttf"))
            .expect("test font");
        let glyph_id = font.charmap().map('8').expect("countdown glyph");
        let encoding = MtsdfEncoding::canonical(4).unwrap();
        let valid_region = AtlasRegion {
            layer: 0,
            min_x: 0,
            min_y: 0,
            width: 80,
            height: 96,
            padding_x: 4,
            padding_y: 4,
        };

        let mut writer = MtsdfGpuWriter::new(&device);
        let mut generator = crate::MsdfGenerator::new();
        let outline = generator
            .read_glyph(&crate::SkrifaOutlineProvider::new(font.clone(), glyph_id))
            .expect("outline");
        let estimate = writer
            .estimate_glyph(&outline, valid_region, encoding)
            .expect("estimate");
        assert!(estimate.segments > 0);
        writer
            .add_glyph(outline, valid_region, encoding)
            .expect("queue glyph");
        assert_eq!(writer.pending_stats().glyphs, 1);

        let outline = generator
            .read_glyph(&crate::SkrifaOutlineProvider::new(font, glyph_id))
            .expect("second outline");
        let invalid_region = AtlasRegion {
            padding_x: 0,
            ..valid_region
        };
        assert!(matches!(
            writer.add_glyph(outline, invalid_region, encoding),
            Err(GpuWriterError::InsufficientPadding { .. })
        ));
        assert_eq!(writer.pending_stats(), GenerationBatchStats::default());
    }

    #[test]
    fn region_validation_rejects_overflow_and_insufficient_padding() {
        let encoding = MtsdfEncoding::canonical(8).unwrap();
        assert!(matches!(
            validate_region(
                AtlasRegion {
                    layer: 0,
                    min_x: 0,
                    min_y: 0,
                    width: 32,
                    height: 32,
                    padding_x: 4,
                    padding_y: 8,
                },
                encoding,
            ),
            Err(GpuWriterError::InsufficientPadding { .. })
        ));
        assert!(matches!(
            validate_region(
                AtlasRegion {
                    layer: 0,
                    min_x: u32::MAX,
                    min_y: 0,
                    width: 32,
                    height: 32,
                    padding_x: 8,
                    padding_y: 8,
                },
                encoding,
            ),
            Err(GpuWriterError::InvalidRegion(_))
        ));
    }
}
