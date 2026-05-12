// Dummy MSDF shader: minimal implementation that compiles against the new unified
// Effect struct and new vertex layout. All six effect-math paths (fill / stroke_in /
// stroke_out / glow_in / glow_out / shadow) will be rewritten on top of this skeleton
// as a follow-up; for now every fragment entry samples the atlas and applies the
// effect colour, so pipelines can be exercised end-to-end.

struct VertexInput {
    // Mesh-encoder buffer (slot 0)
    @location(0) uvw: vec3f,
    @location(1) screen_pos: vec2f,
    @location(2) em_size: f32,
    // Effect-encoder buffer (slot 1)
    @location(3) effect_index: u32,
    @location(4) gradient_pos: vec2f,
}

struct VertexOutput {
    @builtin(position) @invariant clip_position: vec4f,
    @location(0) uvw: vec3f,
    @location(1) @interpolate(flat) em_size: f32,
    @location(2) @interpolate(flat) effect_index: u32,
    @location(3) gradient_pos: vec2f,
}

struct Effect {
    color: vec4f,
    gradient_color: vec4f,
    gradient_direction: vec2f,
    _pad0: vec2f,
    render_dist_range: vec2f,
    max_alpha_dist_range: vec2f,
    offset: vec2f,
    _pad1: vec2f,
}

struct Uniforms {
    screen_size: vec2f,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;
@group(2) @binding(0) var<storage, read> effects: array<Effect>;

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let effect = effects[in.effect_index];
    let pos = in.screen_pos + effect.offset;
    let ndc = (pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4f(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
    out.em_size = in.em_size;
    out.effect_index = in.effect_index;
    out.gradient_pos = in.gradient_pos;
    return out;
}

fn median(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

fn sample_atlas(uvw: vec3f) -> vec4f {
    return textureSample(atlas, atlas_sampler, uvw.xy, i32(uvw.z));
}

fn effect_color(effect: Effect, gradient_pos: vec2f) -> vec4f {
    let intensity = dot(gradient_pos, effect.gradient_direction);
    return effect.color + (effect.gradient_color - effect.color) * intensity;
}

fn msdf_coverage(msdf: f32, em_size: f32) -> f32 {
    let dist = (msdf - 0.5) * (em_size * 0.25);
    let w = clamp(dist / (em_size * 0.006), -1.0, 1.0);
    return (w + 1.0) / 2.0;
}

fn fs_common(in: VertexOutput) -> vec4f {
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let effect = effects[in.effect_index];
    var col = effect_color(effect, in.gradient_pos);
    col.a = col.a * msdf_coverage(msdf, in.em_size);
    return col;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f { return fs_common(in); }

@fragment
fn fs_full(in: VertexOutput) -> @location(0) vec4f { return fs_common(in); }

@fragment
fn fs_fill_pass(in: VertexOutput) -> @location(0) vec4f { return fs_common(in); }

@fragment
fn fs_stroke_out_pass(in: VertexOutput) -> @location(0) vec4f { return fs_common(in); }

@fragment
fn fs_outer_pass(in: VertexOutput) -> @location(0) vec4f { return fs_common(in); }

@fragment
fn fs_stencil_pass(in: VertexOutput) -> @location(0) vec4f {
    let s = sample_atlas(in.uvw);
    if s.a < 0.5 { discard; }
    return vec4f(0.0);
}
