mod effect_encoder;
mod mesh_encoder;
mod pipeline;
mod screen_size_uniform;

pub use effect_encoder::{EffectEncoder, GlyphEffect};
pub use mesh_encoder::MeshEncoder;
pub use pipeline::{MsdfTextPipeline, RasterizedTextPipeline};
pub use screen_size_uniform::ScreenSizeUniform;

use wgpu::util::DeviceExt as _;

use crate::{Rect, TextureAtlas};

// fixme: All fields are pub(crate) and must be accessed by getter functions (we don't allow user
// to muate this struct)
/// A glyph that has been placed during [`MeshEncoder::encode`] and is available for
/// [`EffectEncoder`]s to iterate over in a second pass.
#[derive(Clone, Copy)]
pub struct DecodedGlyph {
    pub em_size: f32,
    pub text_id: u64,
    pub glyph_index_in_text: usize,
    pub total_glyphs_in_text: usize,
    pub glyph_rect: Rect,
    pub text_rect: Rect,
}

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
