struct VertexInput {
    @location(0) uvw: vec3f,
    @location(1) screen_pos: vec2f,
//#ifdef EFFECT_ON
    @location(2) effect_index: u32,
//#endif
}

//#ifdef EFFECT_ON
struct Effect {
//#endif
//#ifdef COLOR
    color: vec4f,
//#endif
//#ifdef STROKE_OUT
    stroke_out_width: f32,
    stroke_out_color: vec4f,
//#endif
//#ifdef STROKE_IN
    stroke_in_width: f32,
    stroke_in_color: vec4f,
//#endif
//#ifdef GLOW_OUT
    glow_out_width: f32,
    glow_out_spread: f32,
    glow_out_color: vec4f,
//#endif
//#ifdef GLOW_IN
    glow_in_width: f32,
    glow_in_spread: f32,
    glow_in_color: vec4f,
//#endif
//#ifdef SHADOW
    shadow_width: f32,
    shadow_spread: f32,
    shadow_dir: vec2f,
    shadow_color: vec4f,
//#endif
//#ifdef EFFECT_ON
}
//#endif

struct VertexOutput {
    @builtin(position) clip_position: vec4f,
    @location(0) uvw: vec3f,
//#ifdef EFFECT_ON
    @location(1) @interpolation(flat) effect_index: u32,
//#endif
}

struct Uniforms {
    /// Viewport dimensions in pixels, used to convert pixel coords to NDC.
    screen_size: vec2<f32>,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;
//#ifdef EFFECT_ON
// TODO: Add a storage buffer of Effect
//#endif

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let ndc = (in.screen_pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
    out.effect_index = in.effect_index;
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4<f32> {
    let layer = i32(in.uvw.z);
    let sample = textureSample(atlas, atlas_sampler, in.uvw.xy, layer);

    let dist = median(sample.r, sample.g, sample.b);

    let dx = dpdx(dist);
    let dy = dpdy(dist);
    let width = 0.7 * length(vec2<f32>(dx, dy));

    // TODO: implement the effects

    let alpha = clamp((dist - 0.5) / max(width, 0.0001) + 0.5, 0.0, 1.0);
    return vec4<f32>(1.0, 1.0, 1.0, alpha);
}

fn median(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}
