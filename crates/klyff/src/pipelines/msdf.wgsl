struct VertexInput {
    // UV position in atlas and W for layer.
    @location(0) uvw: vec3f,
    // Position in screen space
    @location(1) screen_pos: vec2f,
    // Size of 1em in screen space
    @location(2) em_size: f32,
//#ifdef ANY
    // Index into storage buffer of Effect.
    @location(3) effect_index: u32,
//#endif
//#ifdef ANY_GRADIENT
    // 2D position for gradient calc.
    @location(4) gradient_pos: vec2f,
//#endif
}

// Effect struct, only declared when at least one feature is active.
// Fields are ordered vec4f-before-scalars within each block to minimise
// implicit padding in WGSL's struct layout rules.
//#ifdef ANY
struct Effect {
//#endif
//#ifdef COLOR
    color: vec4f,
//#endif
//#ifdef GRADIENT
    gradient_color: vec4f,
    // Direction of gradient as a normalized 2d vector.
    gradient_direction: vec2f,
//#endif
//#ifdef STROKE_OUT
    stroke_out_color: vec4f,
    stroke_out_size: f32,
//#endif
//#ifdef STROKE_OUT_GRADIENT
    stroke_out_gradient_color: vec4f,
    // Direction of gradient as a normalized 2d vector.
    stroke_out_gradient_direction: vec2f,
//#endif
//#ifdef STROKE_IN
    stroke_in_color: vec4f,
    stroke_in_size: f32,
//#endif
//#ifdef STROKE_IN_GRADIENT
    stroke_in_gradient_color: vec4f,
    // Direction of gradient as a normalized 2d vector.
    stroke_in_gradient_direction: vec2f,
//#endif
//#ifdef GLOW_OUT
    glow_out_color: vec4f,
    glow_out_size: f32,
    glow_out_spread: f32,
//#endif
//#ifdef GLOW_IN
    glow_in_color: vec4f,
    glow_in_size: f32,
    glow_in_spread: f32,
//#endif
//#ifdef SHADOW
    shadow_color: vec4f,
    // Direction of shadow as 2d vector, with its magnitude being offset length.
    shadow_direction: vec2f,
    shadow_size: f32,
    shadow_spread: f32,
//#endif
//#ifdef ANY
}
//#endif

struct VertexOutput {
    @builtin(position) clip_position: vec4f,
    @location(0) uvw: vec3f,
    // Size of 1 em in screen space.
    @location(1) @interpolate(flat) em_size: f32,
//#ifdef ANY
    @location(2) @interpolate(flat) effect_index: u32,
//#endif
//#ifdef ANY_GRADIENT
    @location(3) gradient_pos: vec2f,
//#endif
}

struct Uniforms {
    screen_size: vec2f,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;
//#ifdef ANY
@group(2) @binding(0) var<storage, read> effects: array<Effect>;
//#endif

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let ndc = (in.screen_pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4f(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
    out.em_size = in.em_size;
//#ifdef ANY
    out.effect_index = in.effect_index;
//#endif
//#ifdef ANY_GRADIENT
    out.gradient_pos = in.gradient_pos;
//#endif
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

// Convert sdf distance (0-1) to anti-aliased coverage (0-1).
fn dist_to_cov(dist: f32, em_size: f32) -> f32 {
    let w = clamp(dist / (em_size * 0.006), -1.0, 1.0);
    return (w + 1.0) / 2.0;
}

// Convert from sampled color (0-1) to anti-aliased coverage (0-1).
fn coverage(color: f32, em_size: f32) -> f32 {
    return dist_to_cov(color_to_dist(color, em_size), em_size);
}

// Smooth distance-to-coverage with a solid-inside portion.
// `spread` (0..1) is the fraction of `size` that stays fully opaque before
// the linear falloff begins.
fn dist_smooth_to_cov(dist: f32, size: f32, spread: f32) -> f32 {
    let solid = size * spread;
    return 1.0 - clamp((dist - solid) / max(size - solid, 0.001), 0.0, 1.0);
}

fn gradient(base: vec4f, over: vec4f, dir: vec2f, gradient_pos: vec2f) -> vec4f {
    let intensity = dot(gradient_pos, dir);
    return base + (over - base) * intensity;
}

fn blend_premult(dst: vec4f, src: vec4f) -> vec4f {
    let rgb = src.rgb * src.a + dst.rgb * (1.0 - src.a);
    let a = src.a + dst.a * (1.0 - src.a);
    return vec4f(rgb, a);
}

// Premultiplied to straight alpha.
fn finalize(out: vec4f) -> vec4f {
    return vec4f(out.rgb / max(out.a, 0.001), out.a);
}

// -----------
// Rendering

//#ifdef ANY
struct EffectStep {
    out: vec4f,
    composite_mask: f32,
    expand_in_dist: f32,
    expand_out_dist: f32,
}

fn initial_step() -> EffectStep {
    return EffectStep(vec4f(0.0), 0.0, 0.0, 0.0);
}
//#endif

//#ifdef STROKE_IN
fn apply_stroke_in(
    state: EffectStep,
    msdf: f32,
    true_dist: f32,
    em_size: f32,
    effect: Effect,
    gradient_pos: vec2f,
) -> EffectStep {
    let stroke_cov = (1.0 - dist_to_cov(true_dist - effect.stroke_in_size, em_size)) * coverage(msdf, em_size);
    var col = effect.stroke_in_color;
//#ifdef STROKE_IN_GRADIENT
    col = gradient(col, effect.stroke_in_gradient_color, effect.stroke_in_gradient_direction, gradient_pos);
//#endif
    let m = stroke_cov * (1.0 - state.composite_mask);
    col.a = col.a * m;
    var next = state;
    next.out = blend_premult(state.out, col);
    next.composite_mask = min(state.composite_mask + m, 1.0);
    next.expand_in_dist = state.expand_in_dist + effect.stroke_in_size;
    return next;
}
//#endif

//#ifdef ANY
fn apply_fill(
    state: EffectStep,
    msdf: f32,
    em_size: f32,
    effect: Effect,
    gradient_pos: vec2f,
) -> EffectStep {
    var fill_color = vec4f(1.0);
//#ifdef COLOR
    fill_color = effect.color;
//#endif
//#ifdef GRADIENT
    fill_color = gradient(effect.color, effect.gradient_color, effect.gradient_direction, gradient_pos);
//#endif
    let m = coverage(msdf, em_size) * (1.0 - state.composite_mask);
    fill_color.a = fill_color.a * m;
    var next = state;
    next.out = blend_premult(state.out, fill_color);
    next.composite_mask = min(state.composite_mask + m, 1.0);
    return next;
}
//#endif

//#ifdef STROKE_OUT
fn apply_stroke_out(
    state: EffectStep,
    true_dist: f32,
    em_size: f32,
    effect: Effect,
    gradient_pos: vec2f,
) -> EffectStep {
    let stroke_cov = dist_to_cov(true_dist + effect.stroke_out_size, em_size);
    var col = effect.stroke_out_color;
//#ifdef STROKE_OUT_GRADIENT
    col = gradient(col, effect.stroke_out_gradient_color, effect.stroke_out_gradient_direction, gradient_pos);
//#endif
    let m = stroke_cov * (1.0 - state.composite_mask);
    col.a = col.a * m;
    var next = state;
    next.out = blend_premult(state.out, col);
    next.composite_mask = min(state.composite_mask + m, 1.0);
    next.expand_out_dist = state.expand_out_dist + effect.stroke_out_size;
    return next;
}
//#endif

//#ifdef GLOW_IN
fn apply_glow_in(
    state: EffectStep,
    true_dist: f32,
    em_size: f32,
    effect: Effect,
) -> EffectStep {
    let glow_mask = dist_to_cov(true_dist - state.expand_in_dist, em_size);
    let glow_cov = dist_smooth_to_cov(
        true_dist - state.expand_in_dist - effect.glow_in_size,
        effect.glow_in_size,
        effect.glow_in_spread,
    );
    var col = effect.glow_in_color;
    col.a = col.a * glow_cov * glow_mask;
    var next = state;
    next.out = blend_premult(state.out, col);
    return next;
}
//#endif

//#ifdef GLOW_OUT
fn apply_glow_out(
    state: EffectStep,
    true_dist: f32,
    em_size: f32,
    effect: Effect,
) -> EffectStep {
    let glow_mask = 1.0 - dist_to_cov(true_dist + state.expand_out_dist, em_size);
    let glow_cov = 1.0 - dist_smooth_to_cov(
        true_dist + state.expand_out_dist + effect.glow_out_size,
        effect.glow_out_size,
        effect.glow_out_spread,
    );
    var col = effect.glow_out_color;
    col.a = col.a * glow_cov * glow_mask;
    var next = state;
    next.out = blend_premult(state.out, col);
    return next;
}
//#endif

//#ifdef SHADOW
fn compute_shadow(
    uvw: vec3f,
    em_size: f32,
    expand_out_dist: f32,
    effect: Effect,
) -> vec4f {
    let uv_dx = vec2f(dpdx(uvw.x), dpdx(uvw.y));
    let uv_dy = vec2f(dpdy(uvw.x), dpdy(uvw.y));
    let shadow_uv_offset = uv_dx * effect.shadow_direction.x + uv_dy * effect.shadow_direction.y;
    let sh = sample_atlas(vec3f(uvw.xy - shadow_uv_offset, uvw.z));
    let shadow_dist = color_to_dist(sh.a, em_size);
    let sh_cov = dist_smooth_to_cov(-shadow_dist - expand_out_dist, effect.shadow_size, effect.shadow_spread);
    let sa = sh_cov * effect.shadow_color.a;
    return vec4f(effect.shadow_color.rgb * sa, sa);
}
//#endif

// ---- Fragment entries ----
@fragment
fn fs_stencil_pass(in: VertexOutput) -> @location(0) vec4f {
    // Stencil-setup pass: mark glyph interior, discard exterior.
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);
    if true_sdf < 0.5 { discard; }
    return vec4f(0.0);
}

@fragment
fn fs_fill_pass(in: VertexOutput) -> @location(0) vec4f {
    // Glyph fill pass: draw glyph body and inner effects.
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);

//#ifdef ANY
    let effect = effects[in.effect_index];
//#endif
    var gradient_pos = vec2f(0.0);
//#ifdef ANY_GRADIENT
    gradient_pos = in.gradient_pos;
//#endif
    var state = initial_step();

//#ifdef STROKE_IN
    state = apply_stroke_in(state, msdf, true_dist, in.em_size, effect, gradient_pos);
//#endif
    state = apply_fill(state, msdf, in.em_size, effect, gradient_pos);
//#ifdef GLOW_IN
    state = apply_glow_in(state, true_dist, in.em_size, effect);
//#endif
    return finalize(state.out);
}

@fragment
fn fs_stroke_out_pass(in: VertexOutput) -> @location(0) vec4f {
    // Stroke out pass: draw glyph's outer stroke to expand the stencil mask.
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);

//#ifdef ANY
    let effect = effects[in.effect_index];
//#endif
    var gradient_pos = vec2f(0.0);
//#ifdef ANY_GRADIENT
    gradient_pos = in.gradient_pos;
//#endif
    var state = initial_step();

//#ifdef STROKE_OUT
    state = apply_stroke_out(state, true_dist, in.em_size, effect, gradient_pos);
    if state.composite_mask < 0.5 { discard; }
    return finalize(state.out);
//#endif
}

@fragment
fn fs_outer_pass(in: VertexOutput) -> @location(0) vec4f {
    // Outer effect pass: Draw transparent effects.
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);

//#ifdef ANY
    let effect = effects[in.effect_index];
//#endif
    var gradient_pos = vec2f(0.0);
//#ifdef ANY_GRADIENT
    gradient_pos = in.gradient_pos;
//#endif
    var state = initial_step();

//#ifdef STROKE_OUT
    state.expand_out_dist = effect.stroke_out_size;
//#endif
//#ifdef GLOW_OUT
    state = apply_glow_out(state, true_dist, in.em_size, effect);
//#endif
    var shadow_out_op = vec4f(0.0);
//#ifdef SHADOW
    shadow_out_op = compute_shadow(in.uvw, in.em_size, state.expand_out_dist, effect);
//#endif
    return finalize(blend_premult(shadow_out_op, state.out));
}

@fragment
fn fs_full(in: VertexOutput) -> @location(0) vec4f {
    let s = sample_atlas(in.uvw);
    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);
    let out = vec4f(1.0, 1.0, 1.0, coverage(msdf, in.em_size));

//#ifdef ANY
    let effect = effects[in.effect_index];
    var gradient_pos = vec2f(0.0);
//#ifdef ANY_GRADIENT
    gradient_pos = in.gradient_pos;
//#endif
    var state = initial_step();

//#ifdef STROKE_IN
    state = apply_stroke_in(state, msdf, true_dist, in.em_size, effect, gradient_pos);
//#endif
    state = apply_fill(state, msdf, in.em_size, effect, gradient_pos);
//#ifdef STROKE_OUT
    state = apply_stroke_out(state, true_dist, in.em_size, effect, gradient_pos);
//#endif
//#ifdef GLOW_IN
    state = apply_glow_in(state, true_dist, in.em_size, effect);
//#endif
//#ifdef GLOW_OUT
    state = apply_glow_out(state, true_dist, in.em_size, effect);
//#endif

    var shadow_out = vec4f(0.0);
//#ifdef SHADOW
    shadow_out = compute_shadow(in.uvw, in.em_size, state.expand_out_dist, effect);
//#endif
    out = finalize(blend_premult(shadow_out, state.out));
//#endif

    return out;
}
