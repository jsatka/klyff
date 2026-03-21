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
/// - 2: effect storage buffer, present if features isn't empty.
pub(crate) fn msdf_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader_code = preprocess(include_str!("msdf.wgsl"), features);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wgsl MSDF shader"),
        source: wgpu::ShaderSource::Wgsl(shader_code.into()),
    });
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        input.storage_buffer_layout,
        shader,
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
    let shader = device.create_shader_module(wgpu::include_wgsl!("rasterized.wgsl"));
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        None,
        shader,
    )
}

fn create_pipeline(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    atlas_bind_group_layout: &wgpu::BindGroupLayout,
    storage_buffer_layout: Option<&wgpu::BindGroupLayout>,
    shader: wgpu::ShaderModule,
) -> wgpu::RenderPipeline {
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

    // `VertexData { uvw: Vec3, pos: Vec2 }`.
    // Appends a `storage_index: u32` at location 2 if it makes use of effects.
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
    })
}

pub fn preprocess(source: &str, features: Features) -> String {
    let mut output = String::with_capacity(source.len());
    let mut skip = false;

    for line in source.lines() {
        let trimmed = line.trim();

        if let Some(rest) = trimmed.strip_prefix("//#ifdef ") {
            skip = match rest.trim() {
                "ANY" => features.is_empty(),
                "COLOR" => !features.intersects(Features::COLOR | Features::GRADIENT),
                "GRADIENT" => !features.contains(Features::GRADIENT),
                "STROKE_OUT" => {
                    !features.intersects(Features::STROKE_OUT | Features::STROKE_OUT_GRADIENT)
                }
                "STROKE_OUT_GRADIENT" => !features.contains(Features::STROKE_OUT_GRADIENT),
                "STROKE_IN" => {
                    !features.intersects(Features::STROKE_IN | Features::STROKE_IN_GRADIENT)
                }
                "STROKE_IN_GRADIENT" => !features.contains(Features::STROKE_IN_GRADIENT),
                "GLOW_OUT" => !features.contains(Features::GLOW_OUT),
                "GLOW_IN" => !features.contains(Features::GLOW_IN),
                "SHADOW" => !features.contains(Features::SHADOW),
                _ => panic!("Unknown feature gate in wgsl code"),
            };
        } else if trimmed == "//#endif" {
            skip = false;
        } else if !skip {
            output.push_str(line);
            output.push('\n');
        }
    }

    output
}
