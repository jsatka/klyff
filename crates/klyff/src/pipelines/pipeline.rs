use super::effect_encoder::EffectVertex;
use super::mesh_encoder::{VertexDataMsdf, VertexDataRasterized};
use super::screen_size_uniform::ScreenSizeUniform;
use crate::{MeshEncoder, TextureAtlas, pipelines::EffectEncoder};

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

/// Renders MSDF glyphs encoded by [`MeshEncoder`] + [`EffectEncoder`].
pub struct MsdfTextPipeline {
    pipeline: wgpu::RenderPipeline,
}

impl MsdfTextPipeline {
    /// Builds a pipeline with built-in shader.
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        Self::new_and_modify(device, surface_format, |x| x)
    }

    pub fn new_and_modify(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        modifer: impl FnOnce(wgpu::RenderPipelineDescriptor<'_>) -> wgpu::RenderPipelineDescriptor<'_>,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("msdf.wgsl"));
        let atlas_bgl = TextureAtlas::bind_group_layout(device);
        let uniform_bgl = uniform_bind_group_layout(device);
        let storage_bgl = storage_bind_group_layout(device);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("klyff text pipeline layout"),
            bind_group_layouts: &[&atlas_bgl, &uniform_bgl, &storage_bgl],
            push_constant_ranges: &[],
        });

        let desc = wgpu::RenderPipelineDescriptor {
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
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: surface_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::all(),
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
        };

        let desc = modifer(desc);

        Self {
            pipeline: device.create_render_pipeline(&desc),
        }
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
    pub fn new(device: &wgpu::Device, surface_format: wgpu::TextureFormat) -> Self {
        Self::new_and_modify(device, surface_format, |x| x)
    }
    pub fn new_and_modify(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        modify: impl FnOnce(wgpu::RenderPipelineDescriptor) -> wgpu::RenderPipelineDescriptor,
    ) -> Self {
        let shader = device.create_shader_module(wgpu::include_wgsl!("rasterized.wgsl"));
        let atlas_bgl = TextureAtlas::bind_group_layout(device);
        let uniform_bgl = uniform_bind_group_layout(device);

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("klyff text pipeline layout for rasterized glyphs"),
            bind_group_layouts: &[&atlas_bgl, &uniform_bgl],
            push_constant_ranges: &[],
        });

        let desc = wgpu::RenderPipelineDescriptor {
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
                    format: surface_format,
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
        };
        let desc = modify(desc);
        Self(device.create_render_pipeline(&desc))
    }

    /// Records the draw calls to render the glyphs encoded in `mesh`.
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

        MsdfTextPipeline::new(&device, wgpu::TextureFormat::Bgra8UnormSrgb);
    }

    #[test]
    fn rasterized_pipeline_compiles() {
        let Some((device, _)) = pollster::block_on(request_device()) else {
            return;
        };
        RasterizedTextPipeline::new(&device, wgpu::TextureFormat::Bgra8UnormSrgb);
    }
}
