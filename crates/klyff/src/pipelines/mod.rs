use crate::{Features, VertexData};

pub struct MsdfPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub storage_buffer_layout: Option<&'a wgpu::BindGroupLayout>,
    pub surface_format: wgpu::TextureFormat,
    pub(crate) _private_marker: (),
}

pub struct RasterizedPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub surface_format: wgpu::TextureFormat,
    pub(crate) _private_marker: (),
}

/// Creates the MSDF vector-glyph render pipeline.
///
/// Bind group layout indices:
/// - 0: atlas texture array + sampler (see [`crate::TextureAtlas::bind_group_layout`])
/// - 1: uniform buffer (viewport size)
/// - 2: effect storage buffer (only present when `storage_buffer_layout` is `Some`)
pub(crate) fn msdf_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        "fs_msdf",
        input.storage_buffer_layout,
        features,
    )
}

/// Creates the rasterized colour-bitmap glyph render pipeline.
///
/// Bind group layout indices:
/// - 0: atlas texture array + sampler (see [`crate::TextureAtlas::bind_group_layout`])
/// - 1: uniform buffer (viewport size)
pub(crate) fn rasterized_pipeline(
    device: &wgpu::Device,
    input: RasterizedPipelineInput<'_>,
) -> wgpu::RenderPipeline {
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        "fs_rasterized",
        None,
        Features::empty(),
    )
}

fn create_pipeline(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    atlas_bind_group_layout: &wgpu::BindGroupLayout,
    fragment_entry: &str,
    storage_buffer_layout: Option<&wgpu::BindGroupLayout>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
    // customize the shader.wgsl
    // do we use wesl for this?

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

    let mut bind_group_layouts: Vec<&wgpu::BindGroupLayout> =
        vec![atlas_bind_group_layout, &uniform_bind_group_layout];
    if let Some(storage) = storage_buffer_layout {
        bind_group_layouts.push(storage);
    }

    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("klyff text pipeline layout"),
        bind_group_layouts: &bind_group_layouts,
        push_constant_ranges: &[],
    });

    // Vertex layout matches `VertexData { uvw: Vec3, pos: Vec2 }`.
    // When a storage buffer is present the pipeline expects `VertexDataWithStorage`,
    // which appends a `storage_index: u32` at location 2.
    let base_attributes = [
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
    let storage_attributes = [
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
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Uint32,
            offset: 20,
            shader_location: 2,
        },
    ];

    let (array_stride, attributes): (u64, &[_]) = if storage_buffer_layout.is_some() {
        (
            std::mem::size_of::<crate::VertexDataWithStorage>() as u64,
            &storage_attributes,
        )
    } else {
        (std::mem::size_of::<VertexData>() as u64, &base_attributes)
    };

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("klyff text pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes,
            }],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(fragment_entry),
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
    })
}
