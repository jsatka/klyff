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
    pub offset: glam::Vec2,
    pub gradient_region: Rect,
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
        }
    }
}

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

    index_of_glyph_buffer: wgpu::Buffer,
    index_of_glyph_write: Vec<u8>,

    bind_group_layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

impl EffectEncoder {
    pub fn new(device: &wgpu::Device) -> Self {
        let bind_group_layout = super::pipeline::storage_bind_group_layout(device);
        let content_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff glyph effect storage buffer"),
            size: DEFAULT_BUFFER_SIZE,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let index_of_glyph_buffer = device.create_buffer(&wgpu::BufferDescriptor {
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
            index_of_glyph_buffer,
            index_of_glyph_write: Vec::new(),
            bind_group_layout,
            bind_group,
        }
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    pub fn index_of_glyph_buffer(&self) -> &wgpu::Buffer {
        &self.index_of_glyph_buffer
    }

    /// Encode effect data for every MSDF glyph by pairing each decoded glyph with its [`GlyphEffect`].
    pub fn encode(
        &mut self,
        ctx: EncoderContext<'_>,
        mesh_encoder: &MeshEncoder,
        mut glyph_effect_map: impl FnMut(DecodedGlyph) -> GlyphEffect,
    ) {
        self.content_write.clear();
        self.index_of_glyph_write.clear();
        self.index_lookup.clear();

        for decoded_glyph in mesh_encoder.decoded_glyphs_msdf() {
            let glyph_effect = glyph_effect_map(*decoded_glyph);
            let index = match self.index_lookup.iter().position(|e| e == &glyph_effect) {
                Some(i) => i as u32,
                None => {
                    let i = self.index_lookup.len() as u32;
                    self.index_lookup.push(glyph_effect);
                    self.content_write
                        .extend(bytemuck::bytes_of(&GlyphEffectGpu::from_effect(
                            &glyph_effect,
                        )));
                    i
                }
            };

            let rect = decoded_glyph.glyph_rect;
            let region = glyph_effect.gradient_region;
            let rw = region.max.x - region.min.x;
            let rh = region.max.y - region.min.y;
            for corner in [
                glam::vec2(rect.min.x, rect.min.y),
                glam::vec2(rect.min.x, rect.max.y),
                glam::vec2(rect.max.x, rect.min.y),
                glam::vec2(rect.max.x, rect.max.y),
            ] {
                let gradient_pos = glam::vec2(
                    (corner.x - region.min.x) / rw,
                    (corner.y - region.min.y) / rh,
                );
                self.index_of_glyph_write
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
            &mut self.index_of_glyph_buffer,
            &self.index_of_glyph_write,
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
