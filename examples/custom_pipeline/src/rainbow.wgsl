struct VertexInput {
    // Mesh-encoder buffer (slot 0)
    @location(0) uvw: vec3f,
    @location(1) screen_pos: vec2f,
    @location(2) font_size_px: f32,
    // Extra vertex data buffer (slot 1)
    @location(3) color: vec4f,
}

struct VertexOutput {
    @builtin(position) @invariant clip_position: vec4f,
    @location(0) uvw: vec3f,
    @location(1) @interpolate(flat) font_size_px: f32,
    @location(2) color: vec4f,
}

struct Uniforms {
    screen_size: vec2f,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let ndc = (in.screen_pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4f(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
    out.font_size_px = in.font_size_px;
    out.color = in.color;
    return out;
}

fn median(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

fn sample_atlas(uvw: vec3f) -> vec4f {
    return textureSample(atlas, atlas_sampler, uvw.xy, i32(uvw.z));
}

fn color_to_dist(color: f32, font_size_px: f32) -> f32 {
    return (color - 0.5) * font_size_px;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let dist = color_to_dist(msdf, in.font_size_px);
    let alpha = clamp(dist + 0.5, 0.0, 1.0);
    var col = in.color;
    col.a = col.a * alpha;
    return col;
}
