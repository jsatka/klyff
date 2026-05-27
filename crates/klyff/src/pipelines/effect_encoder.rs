use bytemuck::Zeroable as _;

use super::{DEFAULT_BUFFER_SIZE, DecodedGlyph, EncoderContext, MeshEncoder, upload_buf};
use crate::{GlyphColoring, Rect};

/// Per-vertex attributes emitted by an [`EffectEncoder`]: storage-buffer index of the effect
/// applied to this vertex and the normalised gradient position.
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
#[repr(C)]
pub(crate) struct EffectVertex {
    pub effect_index: u32,
    pub gradient_pos: glam::Vec2,
}

/// How to draw a glyph in a pass.
///
/// In a pipeline where multiple layers draw the same glyph but each draws a separate
/// band of SDF distance, [`EffectEncoder`] encodes data to draw one such layer, and this is the
/// struct to describe how to draw each glyph in one layer.
///
/// Data is packed such that multiple glyphs with the same [`GlyphEffect`] share
/// the same memory in GPU.
#[derive(Clone, Copy, PartialEq)]
pub struct GlyphEffect {
    /// SDF distance range over which the pass renders. Outside this range, alpha is zero.
    pub render_dist_range: (f32, f32),
    /// SDF distance range over which alpha reaches 1.0. Used for glows / shadows that have a
    /// solid-inside portion.
    pub max_alpha_dist_range: (f32, f32),
    pub color: GlyphColoring,
    /// Offset amount compared to the base position. Useful for effects like shadows.
    pub offset: glam::Vec2,
    /// Screen-space rectangle used to normalise gradient positions. Vertex positions are mapped
    /// so that vertex at the rect's top-left corner is `(0, 0)` and its bottom-right corner is
    /// `(1, 1)`.
    pub gradient_region: Rect,
    /// Roundness of the shape when extruded.
    ///
    /// Implemented as blend factor between pseudo-sdf and true sdf. At 0, the pseudo-sdf is used
    /// which preserves corner, at 1 the true sdf is used which is has rounder color. Only
    /// points outside of the glyph body is relevant, since inside the glyph body, the true sdf
    /// pseudo-sdf is identical.
    pub roundness: f32,
}

/// GPU-layout of [`GlyphEffect`]. Matches the `Effect` struct in `msdf.wgsl`
#[repr(C)]
#[derive(bytemuck::Pod, bytemuck::Zeroable, Clone, Copy)]
struct GlyphEffectGpu {
    color: [f32; 4],
    gradient_color: [f32; 4],
    gradient_direction: [f32; 2],
    render_dist_range: [f32; 2],
    max_alpha_dist_range: [f32; 2],
    offset: [f32; 2],
    roundness: f32,
    _pad: [f32; 3],
}

impl GlyphEffectGpu {
    fn from_effect(e: &GlyphEffect) -> Self {
        let (color, gradient_color, gradient_direction) = match e.color {
            GlyphColoring::Solid(color) => (color.0.to_array(), color.0.to_array(), [0.0; 2]),
            GlyphColoring::Gradient {
                primary,
                secondary,
                direction,
            } => (
                primary.0.to_array(),
                secondary.0.to_array(),
                direction.to_array(),
            ),
        };
        Self {
            color,
            gradient_color,
            gradient_direction,
            render_dist_range: [e.render_dist_range.0, e.render_dist_range.1],
            max_alpha_dist_range: [e.max_alpha_dist_range.0, e.max_alpha_dist_range.1],
            offset: e.offset.to_array(),
            roundness: e.roundness,
            _pad: [0.0; 3],
        }
    }
}

// TODO: reconsider the naming, effect_index is kindof weird
// TODO: the doc here sucks
/// Encoder for glyph drawing instruction.
///
/// In a pipeline where multiple layers draw the same glyph; and each draws drawing a separate
/// band of SDF distance, [`EffectEncoder`] encodes data to draw one such layer. This is the
/// struct to describe how to draw each glyph in one layer.
///
/// Data is packed such that multiple glyphs with the same [`GlyphEffect`] share
/// the same memory in GPU.
pub struct EffectEncoder {
    content_buffer: wgpu::Buffer,
    content_write: Vec<u8>,
    index_lookup: Vec<GlyphEffect>,

    effect_index_buffer: wgpu::Buffer,
    effect_index_write: Vec<u8>,

    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl EffectEncoder {
    pub fn new(device: &wgpu::Device) -> Self {
        let bind_group_layout = Self::storage_bind_group_layout(device);
        let content_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff glyph effect storage buffer"),
            size: DEFAULT_BUFFER_SIZE,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let effect_index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff effect index of glyph buffer"),
            size: DEFAULT_BUFFER_SIZE,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = make_effect_bind_group(device, &bind_group_layout, &content_buffer);
        Self {
            content_buffer,
            content_write: Vec::new(),
            index_lookup: Vec::new(),
            effect_index_buffer,
            effect_index_write: Vec::new(),
            bind_group_layout,
            bind_group,
        }
    }

    /// Gets the bind group layout for the effect storage buffer's bind group.
    pub fn storage_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("klyff glyph effect storage buffer layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        })
    }

    /// Gets the vertex buffer layout for effect data.
    pub fn effect_index_buffer_layout() -> wgpu::VertexBufferLayout<'static> {
        const MSDF_EFFECT_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
            // effect_index
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Uint32,
                offset: 0,
                shader_location: 3,
            },
            // gradient_pos
            wgpu::VertexAttribute {
                format: wgpu::VertexFormat::Float32x2,
                offset: 4,
                shader_location: 4,
            },
        ];

        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<EffectVertex>() as u64,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &MSDF_EFFECT_ATTRIBUTES,
        }
    }

    pub fn storage_bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    /// Gets the buffer containing each vertex's effect data.
    ///
    /// This buffer contains the index into storage buffer [`Self::storage_bind_group`] and
    /// gradient position for each vertex. You can bind this as a vertex buffer on a different slot
    /// to [`MeshEncoder`]'s vertex buffer to access the full data for each vertex.
    pub fn effect_index_buffer(&self) -> &wgpu::Buffer {
        &self.effect_index_buffer
    }

    /// Encode effect data for every MSDF glyph by pairing each decoded glyph with its [`GlyphEffect`].
    pub fn encode(
        &mut self,
        ctx: EncoderContext<'_>,
        mesh_encoder: &MeshEncoder,
        mut glyph_effect_map: impl FnMut(DecodedGlyph) -> GlyphEffect,
    ) {
        profiling::scope!("EffectEncoder::encode");
        self.content_write.clear();
        self.effect_index_write.clear();
        self.index_lookup.clear();

        for decoded_glyph in mesh_encoder.decoded_glyphs_msdf() {
            let glyph_effect = glyph_effect_map(*decoded_glyph);
            let index = {
                profiling::scope!("EffectEncoder::dedup_lookup");
                match self.index_lookup.iter().position(|e| e == &glyph_effect) {
                    Some(i) => i as u32,
                    None => {
                        let i = self.index_lookup.len() as u32;
                        self.index_lookup.push(glyph_effect);
                        self.content_write.extend(bytemuck::bytes_of(
                            &GlyphEffectGpu::from_effect(&glyph_effect),
                        ));
                        i
                    }
                }
            };
            let rect = decoded_glyph.glyph_rect;
            let region = glyph_effect.gradient_region;
            let size = region.max - region.min;
            for corner in [
                glam::vec2(rect.min.x, rect.min.y),
                glam::vec2(rect.min.x, rect.max.y),
                glam::vec2(rect.max.x, rect.min.y),
                glam::vec2(rect.max.x, rect.max.y),
            ] {
                let gradient_pos = (corner - region.min) / size;
                self.effect_index_write
                    .extend(bytemuck::bytes_of(&EffectVertex {
                        effect_index: index,
                        gradient_pos,
                    }));
            }
        }

        // Storage buffer must be non-empty for the pipeline to bind it. Write a single
        // zeroed effect so the shader can safely index `effects[0]`.
        if self.content_write.is_empty() {
            self.content_write
                .extend(bytemuck::bytes_of(&GlyphEffectGpu::zeroed()));
        }

        profiling::scope!("EffectEncoder::upload");
        let reallocated = upload_buf(
            ctx.device,
            ctx.queue,
            &mut self.content_buffer,
            &self.content_write,
            wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            "klyff glyph effect storage buffer",
        );
        if reallocated {
            self.bind_group =
                make_effect_bind_group(ctx.device, &self.bind_group_layout, &self.content_buffer);
        }

        upload_buf(
            ctx.device,
            ctx.queue,
            &mut self.effect_index_buffer,
            &self.effect_index_write,
            wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            "klyff effect vertex buffer",
        );
    }
}

fn make_effect_bind_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    content_buffer: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("klyff glyph effect bind group"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: content_buffer.as_entire_binding(),
        }],
    })
}
