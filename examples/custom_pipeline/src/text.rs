//! Klyff-related code for the custom_pipeline example.
//!
//! This module demonstrates the typical pattern for using custom shader with klyff's text rendering.
//! 1. [`KlyffState::setup`] - Initialize klyff resources (pipeline, buffers, atlas, font system, text)
//! 2. [`KlyffState::update`] - Rebuild text
//! 3. [`KlyffState::render`] - Render text each frame
//!
//! This setup uses the [`klyff::MeshEncoder`] from klyff, but does not use [`klyff::MaterialEncoder`].
//! Instead it manually implements the same pattern of a new vertex buffer that's parallel to
//! [`klyff::MeshEncoder`]'s vertex buffer.

use klyff::{
    EncoderContext, MeshEncoder, RasterizedTextPipeline, Rect, ScreenSizeUniform, TextureAtlas,
    TextureAtlasDescriptor,
    cosmic_text::{Attrs, Family, FontSystem, Metrics},
    fontdb,
};
use klyff_msdf::MsdfGenerator;
use wgpu::RenderPipeline;

/// Holds all klyff-related state: renderer, atlas, font system, and text.
pub struct KlyffState {
    // Your custom pipeline.
    pipeline: RenderPipeline,

    // Rendering & text resources.
    msdf_generator: MsdfGenerator,
    screen_size_uniform: ScreenSizeUniform,
    atlas: TextureAtlas,
    font_system: FontSystem,

    mesh_encoder: MeshEncoder,

    // Store your texts in whatever data you prefer. Convert them to [`klyff::Text`] when
    // encoding.
    text: MyText,

    extra_vertex_buffer: wgpu::Buffer,
    extra_vertex_write: Vec<ExtraVertexData>,

    // If you have no special requirements then you can use the rasterized pipeline as is.
    // Otherwise if you need custom shader for rasterized glyphs, then the same pattern as
    // MSDF applies.
    rasterized_pipeline: klyff::RasterizedTextPipeline,
}

impl KlyffState {
    /// Initialize klyff resources. Call this once during app startup.
    ///
    /// - Creates the wgpu pipeline and resources
    /// - Creates a texture atlas for caching glyphs
    /// - Loads fonts into a font system
    /// - Builds the initial text layout
    pub fn setup(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        size: (u32, u32),
    ) -> Self {
        let atlas = TextureAtlas::new(device, TextureAtlasDescriptor::default());

        let mut font_system = Self::make_font_system();
        let text = Self::build_text(&mut font_system, size.0 as f32, size.1 as f32);

        let screen_size_uniform = ScreenSizeUniform::new(device);
        let mesh_encoder = MeshEncoder::new(device);

        let extra_vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Extra data per vertex"),
            size: 128 * std::mem::size_of::<ExtraVertexData>() as u64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });

        let pipeline = Self::create_pipeline(device, surface_format);
        let rasterized_pipeline = RasterizedTextPipeline::new(device, surface_format);

        Self {
            pipeline,
            screen_size_uniform,
            mesh_encoder,
            atlas,
            font_system,
            text,
            msdf_generator: MsdfGenerator::new(),

            extra_vertex_buffer,
            extra_vertex_write: vec![],
            rasterized_pipeline,
        }
    }

    /// Update text layout when the viewport changes. Call this on window resize.
    pub fn update(&mut self, size: (u32, u32)) {
        self.text = Self::build_text(&mut self.font_system, size.0 as f32, size.1 as f32);
    }

    /// Prepare text for rendering. Call this before the render pass.
    ///
    /// Rasterizes any new glyphs and uploads them to the atlas.
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        viewport_size: (u32, u32),
    ) {
        self.screen_size_uniform
            .encode(queue, viewport_size.0, viewport_size.1);
        self.mesh_encoder.encode(
            EncoderContext {
                atlas: &mut self.atlas,
                device,
                queue,
                cmd_encoder: encoder,
                font_system: &mut self.font_system,
            },
            &mut self.msdf_generator,
            [self.text.as_text(0)],
            |_, _| {},
        );

        // prepare the extra vertex data
        self.extra_vertex_write.clear();
        self.extra_vertex_write
            .extend(
                self.mesh_encoder
                    .decoded_glyphs_msdf()
                    .iter()
                    .flat_map(|glyph| {
                        let t = glyph.glyph_index_in_text as f32
                            / glyph.total_glyphs_in_text.max(1) as f32;
                        std::iter::repeat_n(
                            ExtraVertexData {
                                color: klyff::Color::from_hsv(t * 360.0, 1.0, 1.0),
                            },
                            4,
                        )
                    }),
            );
        queue.write_buffer(
            &self.extra_vertex_buffer,
            0,
            bytemuck::cast_slice(&self.extra_vertex_write),
        );
    }

    /// Render text. Call this during the render pass.
    pub fn render<'pass>(&'pass self, pass: &mut wgpu::RenderPass<'pass>) {
        if self.mesh_encoder.msdf_index_count() == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, self.atlas.bind_group(), &[]);
        pass.set_bind_group(1, self.screen_size_uniform.uniform_bind_group(), &[]);
        pass.set_vertex_buffer(0, self.mesh_encoder.msdf_vertex_buffer().slice(..));
        pass.set_vertex_buffer(1, self.extra_vertex_buffer.slice(..));
        pass.set_index_buffer(
            self.mesh_encoder.msdf_index_buffer().slice(..),
            wgpu::IndexFormat::Uint16,
        );
        pass.draw_indexed(0..self.mesh_encoder.msdf_index_count(), 0, 0..1);

        self.rasterized_pipeline.render(
            pass,
            &self.atlas,
            &self.screen_size_uniform,
            &self.mesh_encoder,
        );
    }

    fn make_font_system() -> FontSystem {
        let mut db = fontdb::Database::new();
        db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
        FontSystem::new_with_locale_and_db("en-US".to_string(), db)
    }

    fn create_pipeline(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
    ) -> RenderPipeline {
        let shader = device.create_shader_module(wgpu::include_wgsl!("rainbow.wgsl"));

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rainbow text pipeline layout"),
            bind_group_layouts: &[
                &TextureAtlas::bind_group_layout(device),
                &ScreenSizeUniform::bind_group_layout(device),
            ],
            push_constant_ranges: &[],
        });

        const EXTRA_VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 1] = [wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x4,
            offset: 0,
            shader_location: 3,
        }];

        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rainbow text pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[
                    MeshEncoder::msdf_vertex_buffer_layout(),
                    wgpu::VertexBufferLayout {
                        array_stride: std::mem::size_of::<ExtraVertexData>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &EXTRA_VERTEX_ATTRIBUTES,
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

    fn build_text(font_system: &mut FontSystem, width: f32, height: f32) -> MyText {
        let attrs = Attrs::new().family(Family::Name("Open Sans"));
        let region = Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0);
        let mut buffer = cosmic_text::Buffer::new(font_system, Metrics::new(48.0, 60.0));
        buffer.set_text(
            font_system,
            "Rendered with custom shader",
            &attrs,
            cosmic_text::Shaping::Advanced,
            None,
        );

        MyText { buffer, region }
    }
}

pub struct MyText {
    buffer: cosmic_text::Buffer,
    region: Rect,
}

impl MyText {
    pub fn as_text<'a>(&'a self, id: u64) -> klyff::Text<'a> {
        klyff::Text {
            id,
            text_buffer: &self.buffer,
            region: self.region,
            scale: 1.0,
            custom_padding: None,
        }
    }
}

#[derive(Debug, Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
#[repr(C)]
struct ExtraVertexData {
    color: klyff::Color,
}
