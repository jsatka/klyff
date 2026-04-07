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
    let choke_dist = spread * size;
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

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let s = sample(atlas, atlas_sampler, in.uvw);

    let msdf = median(s.r, s.g, s.b);
    let true_sdf = s.a;
    let true_dist = color_to_dist(true_sdf, in.em_size);

//#ifdef ANY
    let effect = effects[in.effect_index];
//#endif

    let fill_alpha = coverage(msdf, in.em_size);
    var fill_color = vec4f(1.0);
//#ifdef COLOR
    fill_color = effect.color;
//#endif
//#ifdef GRADIENT
    fill_color = gradient(effect.color, effect.gradient_color, effect.gradient_direction, in.gradient_pos);
//#endif

    // Composite layers back-to-front using premultiplied alpha.
    // over(back, front): out_pre = front_pre + back_pre * (1 - front.a)
    //                    out.a   = front.a   + back.a   * (1 - front.a)
    var out_pre = vec3f(0.0);
    var out_a   = 0.0;

//#ifdef SHADOW
    {
        // Convert shadow_direction from screen pixels to UV space.
        let shadow_dir = effect.shadow_direction;
        let uv_dx = vec2f(dpdx(in.uvw.x), dpdx(in.uvw.y));
        let uv_dy = vec2f(dpdy(in.uvw.x), dpdy(in.uvw.y));
        let shadow_uv_offset = uv_dx * shadow_dir.x + uv_dy * shadow_dir.y;

        let sh = sample(atlas, atlas_sampler, vec3f(in.uvw.xy - shadow_uv_offset, in.uvw.z));

        let shadow_dist = color_to_dist(sh.a, in.em_size);
        let sh_cov = dist_smooth_to_cov(shadow_dist, effect.shadow_size, effect.shadow_spread);

        let sa = sh_cov * (1.0 - fill_alpha) * effect.shadow_color.a;
        let sh_pre = effect.shadow_color.rgb * sa;

        out_pre = sh_pre + out_pre * (1.0 - sa);
        out_a   = sa     + out_a   * (1.0 - sa);
    }
//#endif

//#ifdef GLOW_OUT
    {
        let glow_cov = dist_smooth_to_cov(true_dist, effect.glow_out_size, effect.glow_out_spread);

        let ga      = glow_cov * (1.0 - fill_alpha) * effect.glow_out_color.a;
        let glo_pre = effect.glow_out_color.rgb * ga;

        out_pre = glo_pre + out_pre * (1.0 - ga);
        out_a   = ga      + out_a   * (1.0 - ga);
    }
//#endif

//#ifdef STROKE_OUT
    {
        let stroke_cov = dist_to_cov(true_dist - effect.stroke_out_size, in.em_size);
        var stroke_out_col = effect.stroke_out_color;
//#endif
//#ifdef STROKE_OUT_GRADIENT
        stroke_out_col = gradient(stroke_out_col, effect.stroke_out_gradient_color, effect.stroke_out_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_OUT
        let sa      = stroke_cov * (1.0 - fill_alpha) * stroke_out_col.a;
        let str_pre = stroke_out_col.rgb * sa;

        out_pre = str_pre + out_pre * (1.0 - sa);
        out_a   = sa      + out_a   * (1.0 - sa);
    }
//#endif

    {
        let fa      = fill_alpha * fill_color.a;
        let fil_pre = fill_color.rgb * fa;

        out_pre = fil_pre + out_pre * (1.0 - fa);
        out_a   = fa      + out_a   * (1.0 - fa);
    }

//#ifdef GLOW_IN
    {
        let glow_cov = dist_smooth_to_cov(-true_dist, effect.glow_in_size, effect.glow_in_spread);

        let ga      = fill_alpha * glow_cov * effect.glow_in_color.a;
        let gli_pre = effect.glow_in_color.rgb * ga;

        out_pre = gli_pre + out_pre * (1.0 - ga);
        out_a   = ga      + out_a   * (1.0 - ga);
    }
//#endif

//#ifdef STROKE_IN
    {
        let stroke_cov = dist_to_cov(true_dist + effect.stroke_in_size, in.em_size);
        var stroke_in_col = effect.stroke_in_color;
//#endif
//#ifdef STROKE_IN_GRADIENT
        stroke_in_col = gradient(stroke_in_col, effect.stroke_in_gradient_color, effect.stroke_in_gradient_direction, in.gradient_pos);
//#endif
//#ifdef STROKE_IN
        let sa      = fill_alpha * stroke_cov * stroke_in_col.a;
        let str_pre = stroke_in_col.rgb * sa;

        out_pre = str_pre + out_pre * (1.0 - sa);
        out_a   = sa      + out_a   * (1.0 - sa);
    }
//#endif

    // Convert premultiplied to straight alpha for ALPHA_BLENDING blend state.
    let out_rgb = out_pre / max(out_a, 0.0001);
    return vec4f(out_rgb + 0.3, out_a + 0.3);
}
