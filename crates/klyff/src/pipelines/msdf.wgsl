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
    render_dist_range: vec2f,
    max_alpha_dist_range: vec2f,
    offset: vec2f,
    roundness: f32,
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

// Convert sampled color (0-1) to sdf distance.
fn color_to_dist(color: f32, em_size: f32) -> f32 {
    return (color - 0.5) * (em_size * 0.25);
}

// Alpha for a fragment at signed screen-space distance `dist`.
//
//   render_dist_range [rlo, rhi]:
//     The effect is non-zero only within this range.
//
//   max_alpha_dist_range [mlo, mhi]:
//     Within [mlo, mhi] the alpha reaches its maximum value (1.0).
//     Between rlo→mlo and mhi→rhi the alpha fades linearly to zero.
//
fn msdf_coverage(dist: f32, effect: Effect, em_size: f32) -> f32 {
    let rlo = effect.render_dist_range.x;
    let rhi = effect.render_dist_range.y;
    let mlo = effect.max_alpha_dist_range.x;
    let mhi = effect.max_alpha_dist_range.y;

    // Each edge: linear ramp between the render boundary and the max-alpha boundary.
    // When rlo==mlo or mhi==rhi there is no ramp; 1e-6 avoids division by zero while
    // keeping the result a step function at that boundary.
    let lower = clamp((dist - rlo) / max(mlo - rlo, 1e-6), 0.0, 1.0);
    let upper = clamp((rhi - dist) / max(rhi - mhi, 1e-6), 0.0, 1.0);
    return min(lower, upper);
}

fn effect_color(effect: Effect, gradient_pos: vec2f) -> vec4f {
    let intensity = dot(gradient_pos, effect.gradient_direction);
    return effect.color + (effect.gradient_color - effect.color) * intensity;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let effect = effects[in.effect_index];

    let s = sample_atlas(in.uvw);
    let msdf = mix(median(s.r, s.g, s.b), s.a, effect.roundness);
    let dist = color_to_dist(msdf, in.em_size);
    let alpha = msdf_coverage(dist, effect, in.em_size);
    var col = effect_color(effect, in.gradient_pos);
    col.a = col.a * alpha;
    return col;
}

@fragment
fn fs_discarding(in: VertexOutput) -> @location(0) vec4f {
    let effect = effects[in.effect_index];

    let s = sample_atlas(in.uvw);
    let msdf = mix(median(s.r, s.g, s.b), s.a, effect.roundness);
    let dist = color_to_dist(msdf, in.em_size);
    let alpha = msdf_coverage(dist, effect, in.em_size);
    if alpha <= 0.0 { discard; }
    var col = effect_color(effect, in.gradient_pos);
    col.a = col.a * alpha;
    return col;
}

@fragment
fn fs_stencil_pass(in: VertexOutput) -> @location(0) vec4f {
    let effect = effects[in.effect_index];
    let s = sample_atlas(in.uvw);
    let msdf = mix(median(s.r, s.g, s.b), s.a, effect.roundness);
    let dist = color_to_dist(msdf, in.em_size);
    let alpha = msdf_coverage(dist, effect, in.em_size);
    if alpha <= 0.0 { discard; }
    return vec4f(0.0);
}
