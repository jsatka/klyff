// MTSDF glyph shader.
// Bind groups:
//   0: atlas texture array + sampler  (TextureAtlas::bind_group_layout)
//   1: uniform buffer (screen_size)
//   2: effect storage buffer           (only present when ANY)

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
    // Direction of shadow as 2d vector, with its magnitide being offset length.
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

fn sample(
    atlas: texture_2d_array<f32>,
    atlas_sampler: sampler,
    uvw: vec3f,
) -> vec4f {
    let uv = uvw.xy;
    let layer = i32(uvw.z);
    return textureSample(atlas, atlas_sampler, uv, layer);
}

fn color_to_dist(color: f32, em_size: f32) -> f32 {
    return (color - 0.5) * (em_size * 0.25);
}

fn dist_smooth_to_cov(dist: f32, size: f32, spread: f32) -> f32 {
    let choke_dist = 0.0;
    let t = 1.0 - clamp((dist - choke_dist) / max(size - choke_dist, 0.001), 0.0, 1.0);
    return t;
}

fn dist_to_cov(dist: f32, em_size: f32) -> f32 {
    let w = clamp(dist / (em_size * 0.006), -1.0, 1.0);
    return (w + 1.0) / 2.0;
}

// Convert from sampled color (0-1) to anti aliased coverage (0-1).
fn coverage(color: f32, em_size: f32) -> f32 {
    let dist = color_to_dist(color, em_size);
    let w = clamp(dist / (em_size * 0.006), -1.0, 1.0);
    return (w + 1.0) / 2.0;
}

fn gradient(base: vec4f, over: vec4f, dir: vec2f, gradient_pos: vec2f) -> vec4f {
    let intensity = dot(gradient_pos, dir);
    return base + (over - base) * intensity;
}

fn blend_premult(dst: vec4f, src: vec4f) -> vec4f {
    let rgb = src.rgb * src.a + dst.rgb * (1 - src.a);
    let a = src.a + dst.a * (1 - src.a);
    return vec4(rgb, a);
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let s = sample(atlas, atlas_sampler, in.uvw);

    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);

    // ---- Stencil-setup pass: mark glyph interior, discard exterior ----
//#ifdef STENCIL_PASS
    if true_sdf < 0.5 { discard; }
    return vec4f(0.0);
//#endif

//#ifdef ANY
    let effect = effects[in.effect_index];
//#endif

    // ---- Fill pass: inner stroke + fill + inner glow ----
//#ifdef FILL_PASS
    var fill_color = vec4f(1.0);

//#ifdef COLOR
    fill_color = effect.color;
//#endif
//#ifdef GRADIENT
    fill_color = gradient(effect.color, effect.gradient_color, effect.gradient_direction, in.gradient_pos);
//#endif

    var out = vec4f(0.0);
    var composite_mask = 0.0;
    var expand_in_dist = 0.0;

//#ifdef STROKE_IN
    {
        let stroke_cov = (1 - dist_to_cov(true_dist - effect.stroke_in_size, in.em_size)) * coverage(msdf, in.em_size);
        var stroke_in_col = effect.stroke_in_color;
        expand_in_dist += effect.stroke_in_size;
//#endif
//#ifdef STROKE_IN_GRADIENT
        stroke_in_col = gradient(stroke_in_col, effect.stroke_in_gradient_color, effect.stroke_in_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_IN
        let str_composite_mask = stroke_cov * (1.0 - composite_mask);
        composite_mask = min(composite_mask + str_composite_mask, 1.0);
        stroke_in_col.a = stroke_in_col.a * str_composite_mask;
        out = blend_premult(out, stroke_in_col);
    }
//#endif

    {
        let fill_composite_mask = coverage(msdf, in.em_size) * (1.0 - composite_mask);
        composite_mask = min(composite_mask + fill_composite_mask, 1.0);
        fill_color.a = fill_color.a * fill_composite_mask;
        out = blend_premult(out, fill_color);
    }

//#ifdef GLOW_IN
    {
        let glow_mask = dist_to_cov(true_dist - expand_in_dist, in.em_size);
        let glow_cov = dist_smooth_to_cov(true_dist - expand_in_dist - effect.glow_in_size, effect.glow_in_size, effect.glow_in_spread);
        var glow_col = effect.glow_in_color;
        glow_col.a = glow_col.a * glow_cov * glow_mask;
        out = blend_premult(out, glow_col);
    }
//#endif

    let fill_final = blend_premult(vec4f(0.0), out);
    return vec4f(fill_final.rgb / max(fill_final.a, 0.001), fill_final.a);
//#endif

    // ---- Stroke-out pass: outer stroke only ----
    // Stencil Equal(0) prevents drawing over filled glyph bodies.
//#ifdef STROKE_OUT_PASS
//#ifdef STROKE_OUT
    {
        let stroke_cov = dist_to_cov(true_dist + effect.stroke_out_size, in.em_size);
        var stroke_out_col = effect.stroke_out_color;
//#endif
//#ifdef STROKE_OUT_GRADIENT
        stroke_out_col = gradient(stroke_out_col, effect.stroke_out_gradient_color, effect.stroke_out_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_OUT
        stroke_out_col.a = stroke_out_col.a * stroke_cov;
        // This discard is necessary for stroke out step to avoid writing to stencil where the output is transparent
        if stroke_cov < 0.5 { discard; }
        let sop_out = blend_premult(vec4f(0.0), stroke_out_col);
        return vec4f(sop_out.rgb / max(sop_out.a, 0.001), sop_out.a);
    }
//#endif
//#endif

    // ---- Outer-effects pass: glow_out + shadow ----
    // Stencil Equal(0) prevents drawing over filled glyph bodies and stroke.
    // If stroke_out is also enabled, seed expand_out_dist from its size (no stroke rendered here).
//#ifdef OUTER_PASS
    var out_op = vec4f(0.0);
    var shadow_out_op = vec4f(0.0);
    var expand_out_dist_op = 0.0;

//#ifdef STROKE_OUT
    expand_out_dist_op = effect.stroke_out_size;
//#endif

//#ifdef GLOW_OUT
    {
        let glow_mask = 1.0 - dist_to_cov(true_dist + expand_out_dist_op, in.em_size);
        let glow_cov = 1.0 - dist_smooth_to_cov(true_dist + expand_out_dist_op + effect.glow_out_size, effect.glow_out_size, effect.glow_out_spread);
        var glow_col = effect.glow_out_color;
        glow_col.a = glow_col.a * glow_cov * glow_mask;
        out_op = blend_premult(out_op, glow_col);
    }
//#endif

//#ifdef SHADOW
    {
        let uv_dx = vec2f(dpdx(in.uvw.x), dpdx(in.uvw.y));
        let uv_dy = vec2f(dpdy(in.uvw.x), dpdy(in.uvw.y));
        let shadow_uv_offset = uv_dx * effect.shadow_direction.x + uv_dy * effect.shadow_direction.y;
        let sh = sample(atlas, atlas_sampler, vec3f(in.uvw.xy - shadow_uv_offset, in.uvw.z));
        let shadow_dist = color_to_dist(sh.a, in.em_size);
        let sh_cov = dist_smooth_to_cov(-shadow_dist - expand_out_dist_op, effect.shadow_size, effect.shadow_spread);
        let sa = sh_cov * effect.shadow_color.a;
        shadow_out_op = vec4f(effect.shadow_color.rgb * sa, sa);
    }
//#endif

    let op_final = blend_premult(shadow_out_op, out_op);
    return vec4f(op_final.rgb / max(op_final.a, 0.001), op_final.a);
//#endif

    // ---- Full pass: all effects in a single draw (default / single-pass path) ----
//#ifdef FULL_PASS
    var fill_color = vec4f(1.0);

//#ifdef COLOR
    fill_color = effect.color;
//#endif
//#ifdef GRADIENT
    fill_color = gradient(effect.color, effect.gradient_color, effect.gradient_direction, in.gradient_pos);
//#endif

    var out = vec4f(0.0);
    var shadow_out = vec4f(0.0);
    var composite_mask = 0.0;
    var expand_out_dist = 0.0;
    var expand_in_dist = 0.0;

//#ifdef STROKE_IN
    {
        let stroke_cov = (1 - dist_to_cov(true_dist - effect.stroke_in_size, in.em_size)) * coverage(msdf, in.em_size);
        var stroke_in_col = effect.stroke_in_color;
        expand_in_dist += effect.stroke_in_size;
//#endif
//#ifdef STROKE_IN_GRADIENT
        stroke_in_col = gradient(stroke_in_col, effect.stroke_in_gradient_color, effect.stroke_in_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_IN
        let str_composite_mask = stroke_cov * (1.0 - composite_mask);
        composite_mask = min(composite_mask + str_composite_mask, 1.0);
        stroke_in_col.a = stroke_in_col.a * str_composite_mask;
        out = blend_premult(out, stroke_in_col);
    }
//#endif

    var xd = 0.0;
    {
        let fill_composite_mask = coverage(msdf, in.em_size) * (1.0 - composite_mask);
        composite_mask = min(composite_mask + fill_composite_mask, 1.0);
        fill_color.a = fill_color.a * fill_composite_mask;
        out = blend_premult(out, fill_color);
        xd = fill_composite_mask;
    }

//#ifdef STROKE_OUT
    {
        let stroke_cov = dist_to_cov(true_dist + effect.stroke_out_size, in.em_size);
        var stroke_out_col = effect.stroke_out_color;
        expand_out_dist += effect.stroke_out_size;
//#endif
//#ifdef STROKE_OUT_GRADIENT
        stroke_out_col = gradient(stroke_out_col, effect.stroke_out_gradient_color, effect.stroke_out_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_OUT
        let str_composite_mask = stroke_cov * (1.0 - composite_mask);
        composite_mask = min(composite_mask + str_composite_mask, 1.0);
        stroke_out_col.a = stroke_out_col.a * str_composite_mask;
        out = blend_premult(out, stroke_out_col);
    }
//#endif

//#ifdef GLOW_IN
    {
        let glow_mask = dist_to_cov(true_dist - expand_in_dist, in.em_size);
        let glow_cov = dist_smooth_to_cov(true_dist - expand_in_dist - effect.glow_in_size, effect.glow_in_size, effect.glow_in_spread);
        var glow_col = effect.glow_in_color;
        glow_col.a = glow_col.a * glow_cov * glow_mask;
        out = blend_premult(out, glow_col);
    }
//#endif

//#ifdef GLOW_OUT
    {
        let glow_mask = 1.0 - dist_to_cov(true_dist + expand_out_dist, in.em_size);
        let glow_cov = 1.0 - dist_smooth_to_cov(true_dist + expand_out_dist + effect.glow_out_size, effect.glow_out_size, effect.glow_out_spread);
        var glow_col = effect.glow_out_color;
        glow_col.a = glow_col.a * glow_cov * glow_mask;
        out = blend_premult(out, glow_col);
    }
//#endif

//#ifdef SHADOW
    {
        let uv_dx = vec2f(dpdx(in.uvw.x), dpdx(in.uvw.y));
        let uv_dy = vec2f(dpdy(in.uvw.x), dpdy(in.uvw.y));
        let shadow_uv_offset = uv_dx * effect.shadow_direction.x + uv_dy * effect.shadow_direction.y;
        let sh = sample(atlas, atlas_sampler, vec3f(in.uvw.xy - shadow_uv_offset, in.uvw.z));
        let shadow_dist = color_to_dist(sh.a, in.em_size);
        let sh_cov = dist_smooth_to_cov(-shadow_dist - expand_out_dist, effect.shadow_size, effect.shadow_spread);
        let sa = sh_cov * effect.shadow_color.a;
        shadow_out = vec4f(effect.shadow_color.rgb * sa, sa);
    }
//#endif

    let final_out = blend_premult(shadow_out, out);
    return vec4f(final_out.rgb / max(final_out.a, 0.001), final_out.a);
//#endif

    // Unreachable fallback — one of the pass blocks above always returns.
    return vec4f(0.0);
}
