use bytemuck::Zeroable as _;
use wgpu::util::DeviceExt as _;

use crate::{
    CachedGlyph, Color, FontData, GlyphKey, Gradient, Rect, Text, TextureAtlas, pipelines,
    types::{DecodedGlyph, EffectVertex, VertexDataMsdf, VertexDataRasterized},
};

/// Resources borrowed during encoding.
pub struct EncoderContext<'a> {
    pub atlas: &'a mut TextureAtlas,
    pub msdf_generator: &'a mut klyff_msdf::MsdfGenerator,
    pub device: &'a wgpu::Device,
    pub queue: &'a wgpu::Queue,
    pub cmd_encoder: &'a mut wgpu::CommandEncoder,
    pub font_system: &'a mut cosmic_text::FontSystem,
}

const DEFAULT_BUFFER_SIZE: u64 = 1024;

pub struct ScreenSizeUniform {
    uniform_bind_group_layout: wgpu::BindGroupLayout,
    uniform_bind_group: wgpu::BindGroup,
    uniform_buf: wgpu::Buffer,
}

impl ScreenSizeUniform {
    pub fn new(device: &wgpu::Device) -> Self {
        let uniform_bind_group_layout = pipelines::uniform_bind_group_layout(device);
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("klyff uniform buffer"),
            size: 8,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("klyff uniform bind group"),
            layout: &uniform_bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            }],
        });

        Self {
            uniform_bind_group_layout,
            uniform_bind_group,
            uniform_buf,
        }
    }

    /// The uniform bind group layout shared by all klyff pipelines (binds screen size).
    pub fn uniform_bind_group_layout(&self) -> &wgpu::BindGroupLayout {
        &self.uniform_bind_group_layout
    }

    pub fn uniform_bind_group(&self) -> &wgpu::BindGroup {
        &self.uniform_bind_group
    }

    pub fn encode(&self, queue: &wgpu::Queue, surface_width: u32, surface_height: u32) {
        // Shader-side `screen_size` is `vec2f`, not `vec2u` — cast before writing.
        queue.write_buffer(
            &self.uniform_buf,
            0,
            bytemuck::cast_slice(&[surface_width as f32, surface_height as f32]),
        );
    }
}

/// Encodes [`Text`] into mesh geometry.
///
/// This struct emits data into (vertex / index buffers) plus a list of [`DecodedGlyph`]s
/// that [`EffectEncoder`] can iterate over in a second pass.
///
/// A single [`MeshEncoder`] can be reused across every MSDF sub-pass in a frame, which allows
/// rendering multiple draw calls with context switch.
pub struct MeshEncoder {
    // MSDF mesh
    msdf_vertex_write: Vec<u8>,
    msdf_index_write: Vec<u16>,
    msdf_vertex_buf: wgpu::Buffer,
    msdf_index_buf: wgpu::Buffer,
    msdf_index_count: u32,

    // Rasterized mesh
    rasterized_vertex_write: Vec<u8>,
    rasterized_index_write: Vec<u16>,
    rasterized_vertex_buf: wgpu::Buffer,
    rasterized_index_buf: wgpu::Buffer,
    rasterized_index_count: u32,

    // Per-glyph info for effect encoders to iterate.
    decoded_glyphs_msdf: Vec<DecodedGlyph>,
    decoded_glyphs_rasterized: Vec<DecodedGlyph>,
}

impl MeshEncoder {
    pub fn new(device: &wgpu::Device) -> Self {
        let make_buf = |label: &str, usage: wgpu::BufferUsages| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: DEFAULT_BUFFER_SIZE,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        Self {
            msdf_vertex_write: Vec::new(),
            msdf_index_write: Vec::new(),
            msdf_vertex_buf: make_buf("klyff msdf vertex buffer", wgpu::BufferUsages::VERTEX),
            msdf_index_buf: make_buf("klyff msdf index buffer", wgpu::BufferUsages::INDEX),
            msdf_index_count: 0,
            rasterized_vertex_write: Vec::new(),
            rasterized_index_write: Vec::new(),
            rasterized_vertex_buf: make_buf(
                "klyff rasterized vertex buffer",
                wgpu::BufferUsages::VERTEX,
            ),
            rasterized_index_buf: make_buf(
                "klyff rasterized index buffer",
                wgpu::BufferUsages::INDEX,
            ),
            rasterized_index_count: 0,
            decoded_glyphs_msdf: Vec::new(),
            decoded_glyphs_rasterized: Vec::new(),
        }
    }

    /// Decoded glyphs produced during the last call to [`Self::encode`]. The same slice can be
    /// fed to any number of [`EffectEncoder`]s afterwards.
    pub fn decoded_glyphs_msdf(&self) -> &[DecodedGlyph] {
        &self.decoded_glyphs_msdf
    }

    pub fn msdf_index_count(&self) -> u32 {
        self.msdf_index_count
    }

    pub fn msdf_vertex_buffer(&self) -> &wgpu::Buffer {
        &self.msdf_vertex_buf
    }

    pub fn msdf_index_buffer(&self) -> &wgpu::Buffer {
        &self.msdf_index_buf
    }

    pub fn rasterized_index_count(&self) -> u32 {
        self.rasterized_index_count
    }

    pub fn rasterized_vertex_buffer(&self) -> &wgpu::Buffer {
        &self.rasterized_vertex_buf
    }

    pub fn rasterized_index_buffer(&self) -> &wgpu::Buffer {
        &self.rasterized_index_buf
    }

    /// Encode geometry for the supplied texts into GPU buffers. SDF padding is read from
    /// [`Text::custom_padding`] on each text.
    pub fn encode<'txt>(
        &mut self,
        ctx: EncoderContext<'_>,
        texts: impl IntoIterator<Item = &'txt Text>,
    ) {
        ctx.atlas.start_of_frame();
        self.msdf_vertex_write.clear();
        self.msdf_index_write.clear();
        self.rasterized_vertex_write.clear();
        self.rasterized_index_write.clear();
        self.decoded_glyphs_msdf.clear();

        let mut msdf_vertex_idx: u16 = 0;
        let mut rasterized_vertex_idx: u16 = 0;

        for text in texts {
            let padding = text.custom_padding;
            let mut glyph_index = 0;
            for layout_run in text.text_buffer.layout_runs() {
                for glyph in layout_run.glyphs {
                    let Some(font_data) = FontData::from_glyph(ctx.font_system, glyph) else {
                        // todo: do not spam log every frame
                        log::warn!("Font {:?} not found, skipping glyph", glyph.font_id);
                        continue;
                    };
                    let cached_glyph = match ctx.atlas.retrieve_or_generate_glyph(
                        GlyphKey::from_glyph(glyph),
                        &font_data,
                        ctx.msdf_generator,
                        padding,
                        ctx.device,
                        ctx.queue,
                        ctx.cmd_encoder,
                    ) {
                        Ok(g) => g,
                        Err(e) => {
                            // todo: do not spam log every frame
                            log::error!("Error processing glyph: {}", e);
                            continue;
                        }
                    };

                    let (is_msdf, region, bounds_em) = match cached_glyph {
                        CachedGlyph::EmptyGlyph => continue,
                        CachedGlyph::Rasterized { region, bounds_em } => (false, region, bounds_em),
                        CachedGlyph::DistanceField {
                            region, bounds_em, ..
                        } => (true, region, bounds_em),
                    };

                    let glyph_size = bounds_em.max - bounds_em.min;
                    let glyph_w = glyph_size.x * glyph.font_size * text.scale;
                    let glyph_h = glyph_size.y * glyph.font_size * text.scale;
                    let (atlas_width, atlas_height, _) = ctx.atlas.atlas_size();

                    let pen_x = text.region.min.x + (glyph.x + glyph.x_offset) * text.scale;
                    let pen_y = text.region.min.y
                        + (layout_run.line_y + glyph.y + glyph.y_offset) * text.scale;
                    let glyph_x = pen_x + bounds_em.min.x * glyph.font_size * text.scale;
                    let glyph_y = pen_y - bounds_em.max.y * glyph.font_size * text.scale;

                    let (rect, uv) = if is_msdf {
                        let ppem = ctx.atlas.ppem();
                        let expand_x =
                            region.padding_x as f32 / ppem * glyph.font_size * text.scale;
                        let expand_y =
                            region.padding_y as f32 / ppem * glyph.font_size * text.scale;
                        (
                            Rect {
                                min: glam::vec2(glyph_x - expand_x, glyph_y - expand_y),
                                max: glam::vec2(
                                    glyph_x + glyph_w + expand_x,
                                    glyph_y + glyph_h + expand_y,
                                ),
                            },
                            Rect {
                                min: glam::vec2(
                                    region.min_x as f32 / atlas_width as f32,
                                    region.min_y as f32 / atlas_height as f32,
                                ),
                                max: glam::vec2(
                                    (region.min_x + region.width) as f32 / atlas_width as f32,
                                    (region.min_y + region.height) as f32 / atlas_height as f32,
                                ),
                            },
                        )
                    } else {
                        (
                            Rect {
                                min: glam::vec2(glyph_x, glyph_y),
                                max: glam::vec2(glyph_x + glyph_w, glyph_y + glyph_h),
                            },
                            Rect {
                                min: glam::vec2(
                                    region.inner_x() as f32 / atlas_width as f32,
                                    region.inner_y() as f32 / atlas_height as f32,
                                ),
                                max: glam::vec2(
                                    (region.inner_x() + region.inner_width()) as f32
                                        / atlas_width as f32,
                                    (region.inner_y() + region.inner_height()) as f32
                                        / atlas_height as f32,
                                ),
                            },
                        )
                    };

                    let em_size = glyph.font_size * text.scale;
                    let uvws = [
                        glam::vec3(uv.min.x, uv.min.y, region.layer as f32),
                        glam::vec3(uv.min.x, uv.max.y, region.layer as f32),
                        glam::vec3(uv.max.x, uv.min.y, region.layer as f32),
                        glam::vec3(uv.max.x, uv.max.y, region.layer as f32),
                    ];
                    let positions = [
                        glam::vec2(rect.min.x, rect.min.y),
                        glam::vec2(rect.min.x, rect.max.y),
                        glam::vec2(rect.max.x, rect.min.y),
                        glam::vec2(rect.max.x, rect.max.y),
                    ];

                    let decoded_glyph = DecodedGlyph {
                        glyph_rect: rect,
                        text_id: text.id,
                        glyph_index_in_text: glyph_index,
                        total_glyphs_in_text: 0,
                        text_rect: text.region,
                        em_size,
                    };
                    if is_msdf {
                        for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                            let vertex = VertexDataMsdf {
                                uvw,
                                screen_pos,
                                em_size,
                            };
                            self.msdf_vertex_write.extend(bytemuck::bytes_of(&vertex));
                        }
                        self.msdf_index_write.extend([
                            msdf_vertex_idx,
                            msdf_vertex_idx + 1,
                            msdf_vertex_idx + 2,
                            msdf_vertex_idx + 2,
                            msdf_vertex_idx + 1,
                            msdf_vertex_idx + 3,
                        ]);
                        msdf_vertex_idx += 4;
                        self.decoded_glyphs_msdf.push(decoded_glyph);
                    } else {
                        for (uvw, screen_pos) in std::iter::zip(uvws, positions) {
                            let vertex = VertexDataRasterized { uvw, screen_pos };
                            self.rasterized_vertex_write
                                .extend(bytemuck::bytes_of(&vertex));
                        }
                        self.rasterized_index_write.extend([
                            rasterized_vertex_idx,
                            rasterized_vertex_idx + 1,
                            rasterized_vertex_idx + 2,
                            rasterized_vertex_idx + 2,
                            rasterized_vertex_idx + 1,
                            rasterized_vertex_idx + 3,
                        ]);
                        rasterized_vertex_idx += 4;
                        self.decoded_glyphs_rasterized.push(decoded_glyph);
                    }

                    glyph_index += 1;
                }
            }
        }

        self.msdf_index_count = self.msdf_index_write.len() as u32;
        if !self.msdf_vertex_write.is_empty() {
            upload_buf(
                ctx.device,
                ctx.queue,
                &mut self.msdf_vertex_buf,
                &self.msdf_vertex_write,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "klyff msdf vertex buffer",
            );
            upload_buf(
                ctx.device,
                ctx.queue,
                &mut self.msdf_index_buf,
                bytemuck::cast_slice(&self.msdf_index_write),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "klyff msdf index buffer",
            );
        }

        self.rasterized_index_count = self.rasterized_index_write.len() as u32;
        if !self.rasterized_vertex_write.is_empty() {
            upload_buf(
                ctx.device,
                ctx.queue,
                &mut self.rasterized_vertex_buf,
                &self.rasterized_vertex_write,
                wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                "klyff rasterized vertex buffer",
            );
            upload_buf(
                ctx.device,
                ctx.queue,
                &mut self.rasterized_index_buf,
                bytemuck::cast_slice(&self.rasterized_index_write),
                wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                "klyff rasterized index buffer",
            );
        }
    }
}

/// Style data describing how a single glyph should be rendered in a single pass. Multiple glyphs
/// with the same [`GlyphEffect`] share an entry in the storage buffer.
#[derive(Clone, Copy, PartialEq)]
pub struct GlyphEffect {
    /// SDF distance range over which the pass renders. Outside this range, alpha is zero.
    pub render_dist_range: (f32, f32),
    /// SDF distance range over which alpha reaches 1.0. Used for glows / shadows that have a
    /// solid-inside portion.
    pub max_alpha_dist_range: (f32, f32),
    pub color: Color,
    pub gradient: Option<Gradient>,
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
        let (gc, gd) = match e.gradient {
            Some(g) => (g.second_color.0.to_array(), g.direction.to_array()),
            None => ([0.0; 4], [0.0; 2]),
        };
        Self {
            color: e.color.0.to_array(),
            gradient_color: gc,
            gradient_direction: gd,
            render_dist_range: [e.render_dist_range.0, e.render_dist_range.1],
            max_alpha_dist_range: [e.max_alpha_dist_range.0, e.max_alpha_dist_range.1],
            offset: e.offset.to_array(),
            roundness: e.roundness,
        }
    }
}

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
        let bind_group_layout = pipelines::storage_bind_group_layout(device);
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

    /// Encode effect data for every MSDF glyph. Each item pairs the decoded glyph with its
    /// pre-computed [`GlyphEffect`] and the screen-space gradient region used to normalise
    /// gradient UV coordinates.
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

/// Uploads `data` into `buffer`, growing the buffer (and returning `true`) if needed.
fn upload_buf(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &mut wgpu::Buffer,
    data: &[u8],
    usage: wgpu::BufferUsages,
    label: &str,
) -> bool {
    if data.is_empty() {
        return false;
    }
    let padded_len = data
        .len()
        .next_multiple_of(wgpu::COPY_BUFFER_ALIGNMENT as usize);

    if buffer.size() >= padded_len as u64 {
        queue.write_buffer(buffer, 0, data);
        return false;
    }

    *buffer = if padded_len == data.len() {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: data,
            usage,
        })
    } else {
        let mut padded = data.to_vec();
        padded.resize(padded_len, 0u8);
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: &padded,
            usage,
        })
    };
    true
}
