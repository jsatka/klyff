use crate::{
    Features,
    types::{VertexData, VertexDataRasterized, VertexDataWithStorage, VertexDataWithStorageAndGradient},
};

#[non_exhaustive]
pub struct MsdfPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub storage_buffer_layout: Option<&'a wgpu::BindGroupLayout>,
    pub surface_format: wgpu::TextureFormat,
}

#[non_exhaustive]
pub struct RasterizedPipelineInput<'a> {
    pub atlas_bind_group_layout: &'a wgpu::BindGroupLayout,
    pub surface_format: wgpu::TextureFormat,
}

const ATTRIBUTES: [wgpu::VertexAttribute; 5] = [
    // uwv
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x3,
        offset: 0,
        shader_location: 0,
    },
    // scren_pos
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
    // effect_index
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Uint32,
        offset: 24,
        shader_location: 3,
    },
    // gradient_pos
    wgpu::VertexAttribute {
        format: wgpu::VertexFormat::Float32x2,
        offset: 28,
        shader_location: 4,
    },
];

/// Which render sub-pass a pipeline variant is compiled for.
///
/// Used by `preprocess()` to gate shader sections with `//#ifdef <PASS>` tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PassMode {
    /// Single-pass rendering with all effects (default / backwards-compatible path).
    Full,
    /// Multi-pass: writes stencil=1 inside glyph bodies, no color output.
    StencilSetup,
    /// Multi-pass: fill + inner stroke + inner glow.
    Fill,
    /// Multi-pass: outer stroke only.
    StrokeOut,
    /// Multi-pass: outer glow + shadow.
    OuterEffects,
}

/// Returns the vertex stride and attribute slice for the given feature set.
fn vertex_layout_for(features: Features) -> (u64, &'static [wgpu::VertexAttribute]) {
    if features.gradient_enabled() {
        (
            std::mem::size_of::<VertexDataWithStorageAndGradient>() as u64,
            &ATTRIBUTES,
        )
    } else if !features.is_empty() {
        (
            std::mem::size_of::<VertexDataWithStorage>() as u64,
            &ATTRIBUTES[0..4],
        )
    } else {
        (std::mem::size_of::<VertexData>() as u64, &ATTRIBUTES[0..3])
    }
}

/// Creates the MSDF vector-glyph render pipeline (single-pass, backwards-compatible).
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
    let shader_code = preprocess(include_str!("msdf.wgsl"), features, PassMode::Full);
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
        vertex_layout_for(features),
        wgpu::ColorWrites::ALL,
        None,
    )
}

/// Multi-pass: pass 1 — writes stencil=1 for glyph-interior fragments, no color output.
///
/// Caller must set stencil reference to 1 and use `LoadOp::Clear(0)` on the stencil attachment.
pub(crate) fn msdf_stencil_setup_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader_code = preprocess(include_str!("msdf.wgsl"), features, PassMode::StencilSetup);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wgsl MSDF stencil-setup shader"),
        source: wgpu::ShaderSource::Wgsl(shader_code.into()),
    });
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        input.storage_buffer_layout,
        shader,
        vertex_layout_for(features),
        wgpu::ColorWrites::empty(),
        Some(make_stencil_state(
            wgpu::CompareFunction::Always,
            wgpu::StencilOperation::Replace,
        )),
    )
}

/// Multi-pass: pass 2 — fill + inner stroke + inner glow. Stencil: Always/Keep.
pub(crate) fn msdf_fill_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader_code = preprocess(include_str!("msdf.wgsl"), features, PassMode::Fill);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wgsl MSDF fill shader"),
        source: wgpu::ShaderSource::Wgsl(shader_code.into()),
    });
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        input.storage_buffer_layout,
        shader,
        vertex_layout_for(features),
        wgpu::ColorWrites::ALL,
        Some(make_stencil_state(
            wgpu::CompareFunction::Always,
            wgpu::StencilOperation::Keep,
        )),
    )
}

/// Multi-pass: pass 3 — outer stroke only. Stencil: Equal(0)/IncrementClamp.
///
/// Only compiled when `STROKE_OUT` is enabled in `features`.
pub(crate) fn msdf_stroke_out_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader_code = preprocess(include_str!("msdf.wgsl"), features, PassMode::StrokeOut);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wgsl MSDF stroke-out shader"),
        source: wgpu::ShaderSource::Wgsl(shader_code.into()),
    });
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        input.storage_buffer_layout,
        shader,
        vertex_layout_for(features),
        wgpu::ColorWrites::ALL,
        Some(make_stencil_state(
            wgpu::CompareFunction::Equal,
            wgpu::StencilOperation::IncrementClamp,
        )),
    )
}

/// Multi-pass: pass 4 — outer glow + shadow. Stencil: Equal(0)/Keep.
///
/// Only compiled when `GLOW_OUT` or `SHADOW` is enabled in `features`.
pub(crate) fn msdf_outer_effects_pipeline(
    device: &wgpu::Device,
    input: MsdfPipelineInput<'_>,
    features: Features,
) -> wgpu::RenderPipeline {
    let shader_code = preprocess(include_str!("msdf.wgsl"), features, PassMode::OuterEffects);
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("wgsl MSDF outer-effects shader"),
        source: wgpu::ShaderSource::Wgsl(shader_code.into()),
    });
    create_pipeline(
        device,
        input.surface_format,
        input.atlas_bind_group_layout,
        input.storage_buffer_layout,
        shader,
        vertex_layout_for(features),
        wgpu::ColorWrites::ALL,
        Some(make_stencil_state(
            wgpu::CompareFunction::Equal,
            wgpu::StencilOperation::Keep,
        )),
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
        (
            std::mem::size_of::<VertexDataRasterized>() as u64,
            &ATTRIBUTES[0..2],
        ),
        wgpu::ColorWrites::ALL,
        None,
    )
}

fn make_stencil_state(
    compare: wgpu::CompareFunction,
    pass_op: wgpu::StencilOperation,
) -> wgpu::DepthStencilState {
    wgpu::DepthStencilState {
        format: wgpu::TextureFormat::Stencil8,
        depth_write_enabled: false,
        depth_compare: wgpu::CompareFunction::Always,
        stencil: wgpu::StencilState {
            front: wgpu::StencilFaceState {
                compare,
                fail_op: wgpu::StencilOperation::Keep,
                depth_fail_op: wgpu::StencilOperation::Keep,
                pass_op,
            },
            back: wgpu::StencilFaceState::IGNORE,
            read_mask: 0xFF,
            write_mask: 0xFF,
        },
        bias: wgpu::DepthBiasState::default(),
    }
}

fn create_pipeline(
    device: &wgpu::Device,
    surface_format: wgpu::TextureFormat,
    atlas_bind_group_layout: &wgpu::BindGroupLayout,
    storage_buffer_layout: Option<&wgpu::BindGroupLayout>,
    shader: wgpu::ShaderModule,
    (vertex_stride, vertex_attributes): (u64, &[wgpu::VertexAttribute]),
    color_write_mask: wgpu::ColorWrites,
    depth_stencil: Option<wgpu::DepthStencilState>,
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

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("klyff text pipeline"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[wgpu::VertexBufferLayout {
                array_stride: vertex_stride,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: vertex_attributes,
            }],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(wgpu::ColorTargetState {
                format: surface_format,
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
        depth_stencil,
        multisample: wgpu::MultisampleState::default(),
        multiview: None,
        cache: None,
    })
}

/// Preprocesses `source` by stripping `//#ifdef` … `//#endif` blocks whose
/// condition evaluates to false for the given `features` and `pass`.
///
/// Uses a depth counter to correctly handle nested gates.
pub fn preprocess(source: &str, features: Features, pass: PassMode) -> String {
    let mut output = String::with_capacity(source.len());
    let mut skip_depth: u32 = 0;

    for line in source.lines() {
        let trimmed = line.trim();

        if let Some(rest) = trimmed.strip_prefix("//#ifdef ") {
            let cond_false = match rest.trim() {
                // Feature gates
                "ANY" => features.is_empty(),
                "COLOR" => !features.intersects(Features::COLOR | Features::GRADIENT),
                "GRADIENT" => !features.contains(Features::GRADIENT),
                "ANY_GRADIENT" => !features.gradient_enabled(),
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
                // Pass-mode gates — block is included only in the matching pass
                "STENCIL_PASS" => pass != PassMode::StencilSetup,
                "FILL_PASS" => pass != PassMode::Fill,
                "STROKE_OUT_PASS" => pass != PassMode::StrokeOut,
                "OUTER_PASS" => pass != PassMode::OuterEffects,
                "FULL_PASS" => pass != PassMode::Full,
                unknown => panic!("Unknown feature gate in wgsl code {unknown}"),
            };
            if skip_depth > 0 || cond_false {
                skip_depth += 1;
            }
        } else if trimmed == "//#endif" {
            if skip_depth > 0 {
                skip_depth -= 1;
            }
        } else if skip_depth == 0 {
            output.push_str(line);
            output.push('\n');
        }
    }

    output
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

    fn storage_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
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
    }

    fn compile_msdf(device: &wgpu::Device, features: Features) {
        let atlas_layout = TextureAtlas::bind_group_layout(device);
        let storage_layout = features
            .needs_storage()
            .then(|| storage_bind_group_layout(device));
        msdf_pipeline(
            device,
            MsdfPipelineInput {
                atlas_bind_group_layout: &atlas_layout,
                storage_buffer_layout: storage_layout.as_ref(),
                surface_format: wgpu::TextureFormat::Bgra8UnormSrgb,
            },
            features,
        );
    }

    fn compile_stencil_pipelines(device: &wgpu::Device, features: Features) {
        let atlas_layout = TextureAtlas::bind_group_layout(device);
        let storage_layout = features
            .needs_storage()
            .then(|| storage_bind_group_layout(device));
        let inp = || MsdfPipelineInput {
            atlas_bind_group_layout: &atlas_layout,
            storage_buffer_layout: storage_layout.as_ref(),
            surface_format: wgpu::TextureFormat::Bgra8UnormSrgb,
        };
        msdf_stencil_setup_pipeline(device, inp(), features);
        msdf_fill_pipeline(device, inp(), features);
        if features.intersects(Features::STROKE_OUT) {
            msdf_stroke_out_pipeline(device, inp(), features);
        }
        if features.intersects(Features::GLOW_OUT | Features::SHADOW) {
            msdf_outer_effects_pipeline(device, inp(), features);
        }
    }

    macro_rules! msdf_test {
        ($name:ident, $features:expr) => {
            #[test]
            fn $name() {
                let Some((device, _)) = pollster::block_on(request_device()) else {
                    return;
                };
                compile_msdf(&device, $features);
            }
        };
    }

    macro_rules! stencil_test {
        ($name:ident, $features:expr) => {
            #[test]
            fn $name() {
                let Some((device, _)) = pollster::block_on(request_device()) else {
                    return;
                };
                compile_stencil_pipelines(&device, $features);
            }
        };
    }

    msdf_test!(msdf_empty, Features::empty());
    msdf_test!(msdf_color, Features::COLOR);
    msdf_test!(msdf_gradient, Features::GRADIENT);
    msdf_test!(msdf_stroke_out, Features::STROKE_OUT);
    msdf_test!(msdf_stroke_out_gradient, Features::STROKE_OUT | Features::STROKE_OUT_GRADIENT);
    msdf_test!(msdf_stroke_in, Features::STROKE_IN);
    msdf_test!(msdf_stroke_in_gradient, Features::STROKE_IN | Features::STROKE_IN_GRADIENT);
    msdf_test!(msdf_glow_out, Features::GLOW_OUT);
    msdf_test!(msdf_glow_in, Features::GLOW_IN);
    msdf_test!(msdf_shadow, Features::SHADOW);
    msdf_test!(msdf_all, Features::all());

    stencil_test!(stencil_stroke_out, Features::STROKE_OUT | Features::COLOR);
    stencil_test!(stencil_glow_out, Features::GLOW_OUT | Features::COLOR);
    stencil_test!(stencil_shadow, Features::SHADOW | Features::COLOR);
    stencil_test!(stencil_all, Features::all());

    #[test]
    fn rasterized_pipeline_compiles() {
        let Some((device, _)) = pollster::block_on(request_device()) else {
            return;
        };
        let atlas_layout = TextureAtlas::bind_group_layout(&device);
        rasterized_pipeline(
            &device,
            RasterizedPipelineInput {
                atlas_bind_group_layout: &atlas_layout,
                surface_format: wgpu::TextureFormat::Bgra8UnormSrgb,
            },
        );
    }
}
