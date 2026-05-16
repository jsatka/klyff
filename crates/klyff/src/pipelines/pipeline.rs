use crate::pipelines::encoder::ScreenSizeUniform;
use crate::types::{EffectVertex, VertexDataMsdf, VertexDataRasterized};

use crate::{MeshEncoder, TextureAtlas, pipelines::EffectEncoder};

#[non_exhaustive]
pub struct MsdfPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub uniform_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub storage_buffer_layout: &'a wgpu::BindGroupLayout,
    pub surface_format: wgpu::TextureFormat,
    pub stencil_format: wgpu::TextureFormat,
}

#[non_exhaustive]
pub struct RasterizedPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub uniform_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub surface_format: wgpu::TextureFormat,
}

const MSDF_MESH_ATTRIBUTES: [wgpu::VertexAttribute; 3] = [
    // uvw
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    // screen_pos
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 12,
        shader_location: 1,
    },
    // em_size
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32,
        offset: 20,
        shader_location: 2,
    },
];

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

const RASTERIZED_ATTRIBUTES: [wgpu::VertexAttribute; 2] = [
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 12,
        shader_location: 1,
    },
];

pub(crate) fn uniform_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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
    })
}

pub(crate) fn storage_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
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

/// Built-in MSDF pipeline variants. Used by [`MsdfTextPipeline::built_in`] to select the stencil
/// state, colour-write mask, and fragment entry point for the pipeline.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuiltinMsdfPipelineType {
    /// Single-pass rendering, no stencil setup needed.
    SinglePass,
    /// Multi-pass: writes `1` to stencil inside glyph bodies, no colour output.
    StencilSetup,
    /// Multi-pass: fill + inner effects. Passes where `stencil < 1`.
    Fill,
    /// Multi-pass: outer stroke. Passes where `stencil == 0` (outside glyph), increments stencil.
    StrokeOut,
    /// Multi-pass: outer glow. Passes where `stencil == 1` (after StrokeOut may have
    /// incremented), does not modify stencil.
    OuterGlow,
    /// Multi-pass: drop shadow. Same stencil gating as `OuterGlow`.
    Shadow,
}

/// Renders MSDF glyphs encoded by [`MeshEncoder`] + [`EffectEncoder`].
pub struct MsdfTextPipeline {
    pipeline: wgpu::RenderPipeline,
}

impl MsdfTextPipeline {
    /// Builds a ready-to-use pipeline for a built-in pass variant.
    pub fn built_in(
        device: &wgpu::Device,
        input: MsdfPipelineInput<'_>,
        ty: BuiltinMsdfPipelineType,
    ) -> Self {
        fn depth_stencil(
            format: wgpu::TextureFormat,
            stencil_cmp: wgpu::CompareFunction,
            stencil_op: wgpu::StencilOperation,
        ) -> wgpu::DepthStencilState {
            let has_depth = format.has_depth_aspect();
            wgpu::DepthStencilState {
                format,
                depth_write_enabled: has_depth,
                depth_compare: if has_depth {
                    wgpu::CompareFunction::Always
                } else {
                    wgpu::CompareFunction::Always
                },
                stencil: wgpu::StencilState {
                    front: wgpu::StencilFaceState {
                        compare: stencil_cmp,
                        fail_op: wgpu::StencilOperation::Keep,
                        depth_fail_op: wgpu::StencilOperation::Keep,
                        pass_op: stencil_op,
                    },
                    back: wgpu::StencilFaceState {
                        compare: wgpu::CompareFunction::Never,
                        fail_op: wgpu::StencilOperation::Keep,
                        depth_fail_op: wgpu::StencilOperation::Keep,
                        pass_op: wgpu::StencilOperation::Keep,
                    },
                    read_mask: 0xFF,
                    write_mask: 0xFF,
                },
                bias: wgpu::DepthBiasState::default(),
            }
        }
        let fmt = input.stencil_format;
        let depth_stencil_state = match ty {
            BuiltinMsdfPipelineType::SinglePass => None,
            BuiltinMsdfPipelineType::StencilSetup => Some(depth_stencil(
                fmt,
                wgpu::CompareFunction::Always,
                wgpu::StencilOperation::Replace,
            )),
            BuiltinMsdfPipelineType::Fill => Some(depth_stencil(
                fmt,
                wgpu::CompareFunction::Less,
                wgpu::StencilOperation::Keep,
            )),
            BuiltinMsdfPipelineType::StrokeOut => Some(depth_stencil(
                fmt,
                wgpu::CompareFunction::Equal,
                wgpu::StencilOperation::IncrementClamp,
            )),
            BuiltinMsdfPipelineType::OuterGlow | BuiltinMsdfPipelineType::Shadow => {
                Some(depth_stencil(
                    fmt,
                    wgpu::CompareFunction::Equal,
                    wgpu::StencilOperation::Keep,
                ))
            }
        };

        let color_write_mask = match ty {
            BuiltinMsdfPipelineType::StencilSetup => wgpu::ColorWrites::empty(),
            _ => wgpu::ColorWrites::ALL,
        };

        let shader = device.create_shader_module(wgpu::include_wgsl!("msdf.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("klyff text pipeline layout"),
            bind_group_layouts: &[
                input.atlas_bind_group_layout,
                input.uniform_bind_group_layout,
                input.storage_buffer_layout,
            ],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("klyff msdf pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<VertexDataMsdf>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &MSDF_MESH_ATTRIBUTES,
                    },
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<EffectVertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &MSDF_EFFECT_ATTRIBUTES,
                    },
                ],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(match ty {
                    BuiltinMsdfPipelineType::SinglePass => "fs_main",
                    BuiltinMsdfPipelineType::StencilSetup => "fs_stencil_pass",
                    BuiltinMsdfPipelineType::Fill => "fs_discarding",
                    BuiltinMsdfPipelineType::StrokeOut => "fs_discarding",
                    BuiltinMsdfPipelineType::OuterGlow => "fs_main",
                    BuiltinMsdfPipelineType::Shadow => "fs_main",
                }),
                targets: &[Some(wgpu::ColorTargetState {
                    format: input.surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: color_write_mask,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: depth_stencil_state,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Self { pipeline }
    }

    /// Wraps a user-supplied pipeline. The caller is responsible for matching the bind-group
    /// layout and vertex buffer layout expected by `msdf.wgsl`.
    pub fn with_custom_pipeline(pipeline: wgpu::RenderPipeline) -> Self {
        Self { pipeline }
    }

    /// Records the draw calls to render the glyphs encoded in `mesh` + `effect` into `pass`.
    pub fn render<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        atlas: &'a TextureAtlas,
        uniform: &'a ScreenSizeUniform,
        mesh: &'a MeshEncoder,
        effect: &'a EffectEncoder,
    ) {
        if mesh.msdf_index_count() == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, atlas.bind_group(), &[]);
        pass.set_bind_group(1, uniform.uniform_bind_group(), &[]);
        pass.set_bind_group(2, effect.bind_group(), &[]);
        pass.set_vertex_buffer(0, mesh.msdf_vertex_buffer().slice(..));
        pass.set_vertex_buffer(1, effect.index_of_glyph_buffer().slice(..));
        pass.set_index_buffer(
            mesh.msdf_index_buffer().slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.draw_indexed(0..mesh.msdf_index_count(), 0, 0..1);
    }
}

/// Renders rasterized (colour-bitmap) glyphs encoded by [`MeshEncoder`].
pub struct RasterizedTextPipeline(wgpu::RenderPipeline);

impl RasterizedTextPipeline {
    pub fn new(device: &wgpu::Device, input: RasterizedPipelineInput<'_>) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("rasterized.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("klyff text pipeline layout for rasterized glyphs"),
            bind_group_layouts: &[
                input.atlas_bind_group_layout,
                input.uniform_bind_group_layout,
            ],
            push_constant_ranges: &[],
        });

        Self(
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("klyff text pipeline for rasterized glyphs"),
                layout: Some(&pipeline_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_main"),
                    buffers: &[wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<VertexDataRasterized>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &RASTERIZED_ATTRIBUTES,
                    }],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: input.surface_format,
                        blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleList,
                    strip_index_format: None,
                    front_face: wgpu::FrontFace::Ccw,
                    cull_mode: None,
                    unclipped_depth: false,
                    polygon_mode: wgpu::PolygonMode::Fill,
                    conservative: false,
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview: None,
                cache: None,
            }),
        )
    }

    pub fn with_custom_pipeline(pipeline: wgpu::RenderPipeline) -> Self {
        Self(pipeline)
    }

    pub fn render<'a>(
        &'a self,
        pass: &mut wgpu::RenderPass<'a>,
        atlas: &'a TextureAtlas,
        uniform: &'a ScreenSizeUniform,
        mesh: &'a MeshEncoder,
    ) {
        if mesh.rasterized_index_count() == 0 {
            return;
        }
        pass.set_pipeline(&self.0);
        pass.set_bind_group(0, atlas.bind_group(), &[]);
        pass.set_bind_group(1, uniform.uniform_bind_group(), &[]);
        pass.set_vertex_buffer(0, mesh.rasterized_vertex_buffer().slice(..));
        pass.set_index_buffer(
            mesh.rasterized_index_buffer().slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.draw_indexed(0..mesh.rasterized_index_count(), 0, 0..1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::TextureAtlas;

    async fn request_device() -> Option<(wgpu::Device, wgpu::Queue)> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await
            .ok()?;
        adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .ok()
    }

    #[test]
    fn msdf_pipeline_compiles() {
        let Some((device, _)) = pollster::block_on(request_device()) else {
            return;
        };
        let atlas_layout = TextureAtlas::bind_group_layout(&device);
        let uniform_layout = uniform_bind_group_layout(&device);
        let storage_layout = storage_bind_group_layout(&device);

        for pipeline_type in [
            BuiltinMsdfPipelineType::Fill,
            BuiltinMsdfPipelineType::Shadow,
            BuiltinMsdfPipelineType::StrokeOut,
            BuiltinMsdfPipelineType::SinglePass,
            BuiltinMsdfPipelineType::StencilSetup,
            BuiltinMsdfPipelineType::OuterGlow,
        ] {
            MsdfTextPipeline::built_in(
                &device,
                MsdfPipelineInput {
                    atlas_bind_group_layout: &atlas_layout,
                    uniform_bind_group_layout: &uniform_layout,
                    surface_format: wgpu::TextureFormat::Bgra8UnormSrgb,
                    storage_buffer_layout: &storage_layout,
                    stencil_format: wgpu::TextureFormat::Depth24PlusStencil8,
                },
                pipeline_type,
            );
        }
    }

    #[test]
    fn rasterized_pipeline_compiles() {
        let Some((device, _)) = pollster::block_on(request_device()) else {
            return;
        };
        let atlas_layout = TextureAtlas::bind_group_layout(&device);
        let uniform_layout = uniform_bind_group_layout(&device);
        RasterizedTextPipeline::new(
            &device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_layout,
                uniform_bind_group_layout: &uniform_layout,
                surface_format: wgpu::TextureFormat::Bgra8UnormSrgb,
            },
        );
    }
}
