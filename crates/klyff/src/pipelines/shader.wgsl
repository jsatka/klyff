// Klyff text rendering shader.
//
// Vertex inputs match the layout of `VertexData` (uvw at location 0, pos at location 1).
// Bind group 0 is the atlas texture array + sampler (see `TextureAtlas::bind_group_layout`).
// Bind group 1 holds a per-frame uniform buffer containing the viewport size.

struct VertexInput {
    /// UVW coordinates: xy are atlas UVs, z is the atlas layer index.
    @location(0) uvw: vec3<f32>,
    /// Glyph quad vertex position in pixel space.
    @location(1) pos: vec2<f32>,
}

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) uvw: vec3<f32>,
}

struct Uniforms {
    /// Viewport dimensions in pixels, used to convert pixel coords to NDC.
    screen_size: vec2<f32>,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    // Convert pixel-space position to normalised device coordinates.
    // Y is flipped because wgpu's NDC has +Y pointing up, pixels have +Y pointing down.
    let ndc = (in.pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
    return out;
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Median of three values – the core operation in MSDF rendering.
fn median(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

// ---------------------------------------------------------------------------
// Fragment shaders
// ---------------------------------------------------------------------------

/// MSDF (multi-channel signed distance field) glyph renderer.
///
/// Reads the signed distance from the RGB channels of the atlas sample,
/// computes a screen-space anti-aliased coverage value, and outputs white
/// text with that alpha. Colour tinting is expected to be applied via a
/// storage buffer or push constant in a future pass.
@fragment
fn fs_msdf(in: VertexOutput) -> @location(0) vec4<f32> {
    let layer = i32(in.uvw.z);
    let sample = textureSample(atlas, atlas_sampler, in.uvw.xy, layer);

    // Extract the median signed distance from the three SDF channels.
    let dist = median(sample.r, sample.g, sample.b);

    // Estimate the screen-space gradient width for anti-aliasing.
    let dx = dpdx(dist);
    let dy = dpdy(dist);
    let width = 0.7 * length(vec2<f32>(dx, dy));

    let alpha = clamp((dist - 0.5) / max(width, 0.0001) + 0.5, 0.0, 1.0);
    return vec4<f32>(1.0, 1.0, 1.0, alpha);
}

/// Rasterized colour-bitmap glyph renderer (emoji / colour fonts).
///
/// Samples the atlas directly and forwards the pre-multiplied RGBA value.
@fragment
fn fs_rasterized(in: VertexOutput) -> @location(0) vec4<f32> {
    let layer = i32(in.uvw.z);
    return textureSample(atlas, atlas_sampler, in.uvw.xy, layer);
}
