use klyff::Rect;
use wgpu::util::DeviceExt;

#[derive(Clone, Copy, Debug)]
pub enum Sprite {
    A,
    B,
    X,
    Y,
}

pub struct SpriteInstance {
    pub sprite: Sprite,
    pub rect: Rect,
}

const MAX_SPRITES: usize = 256;

pub struct SpritePipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    vertex_buffer: wgpu::Buffer,
    vertex_writes: Vec<u8>,
    instance_count: u32,
}

const SPRITE_SHEET_SIZE: f32 = 325.0;
const SPRITE_SIZE: f32 = 161.0;
const PADDING: f32 = 1.0;

impl Sprite {
    fn uv_rect(self) -> [f32; 4] {
        let (col, row) = match self {
            Sprite::A => (0, 0),
            Sprite::B => (1, 0),
            Sprite::X => (0, 1),
            Sprite::Y => (1, 1),
        };
        let x = PADDING + col as f32 * (SPRITE_SIZE + PADDING);
        let y = PADDING + row as f32 * (SPRITE_SIZE + PADDING);
        [
            x / SPRITE_SHEET_SIZE,
            y / SPRITE_SHEET_SIZE,
            (x + SPRITE_SIZE) / SPRITE_SHEET_SIZE,
            (y + SPRITE_SIZE) / SPRITE_SHEET_SIZE,
        ]
    }
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct Vertex {
    pos: [f32; 2],
    uv: [f32; 2],
}

impl SpritePipeline {
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue, format: wgpu::TextureFormat) -> Self {
        let sprite_bytes = include_bytes!("sprites.png");
        let img = image::load_from_memory(sprite_bytes).unwrap().to_rgba8();
        let (width, height) = img.dimensions();

        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some("Custom glyph sprite sheet texture"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            &img,
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Custom glyph bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Custom glyph bind group"),
            layout: &bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        });

        let shader = device.create_shader_module(wgpu::include_wgsl!("custom_glyph.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("sprite_pipeline_layout"),
            bind_group_layouts: &[&bind_group_layout],
            push_constant_ranges: &[],
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Custom glyph render pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<Vertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            offset: 0,
                            shader_location: 0,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                        wgpu::VertexAttribute {
                            offset: 8,
                            shader_location: 1,
                            format: wgpu::VertexFormat::Float32x2,
                        },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Custom glyph vertex buffer"),
            size: (MAX_SPRITES * 6 * std::mem::size_of::<Vertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        Self {
            pipeline,
            bind_group,
            vertex_buffer,
            instance_count: 0,
            vertex_writes: vec![],
        }
    }

    pub fn prepare(
        &mut self,
        queue: &wgpu::Queue,
        viewport_size: (u32, u32),
        instances: impl ExactSizeIterator<Item = SpriteInstance>,
    ) {
        let count = instances.len();
        if count == 0 {
            self.instance_count = 0;
            return;
        }

        self.vertex_writes.clear();
        let (vw, vh) = (viewport_size.0 as f32, viewport_size.1 as f32);

        for inst in instances {
            let [u0, v0, u1, v1] = inst.sprite.uv_rect();
            let x0 = inst.rect.min.x / vw * 2.0 - 1.0;
            let y0 = 1.0 - inst.rect.min.y / vh * 2.0;
            let x1 = inst.rect.max.x / vw * 2.0 - 1.0;
            let y1 = 1.0 - inst.rect.max.y / vh * 2.0;

            self.vertex_writes.extend_from_slice(bytemuck::cast_slice(&[
                Vertex {
                    pos: [x0, y0],
                    uv: [u0, v0],
                },
                Vertex {
                    pos: [x1, y0],
                    uv: [u1, v0],
                },
                Vertex {
                    pos: [x0, y1],
                    uv: [u0, v1],
                },
                Vertex {
                    pos: [x1, y0],
                    uv: [u1, v0],
                },
                Vertex {
                    pos: [x1, y1],
                    uv: [u1, v1],
                },
                Vertex {
                    pos: [x0, y1],
                    uv: [u0, v1],
                },
            ]));
        }

        queue.write_buffer(&self.vertex_buffer, 0, &self.vertex_writes);
        self.instance_count = count as u32;
    }

    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        if self.instance_count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.vertex_buffer.slice(..));
        pass.draw(0..self.instance_count * 6, 0..1);
    }
}
