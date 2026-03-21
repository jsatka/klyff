// MTSDF glyph shader — custom pipeline variant.
//
// This shader is a template. Before compilation the system substitutes each
// injection region (marked <<< REGION >>>) with user-provided WGSL source.
//
// ─── Atlas format ────────────────────────────────────────────────────────────
//   RGB = multi-channel SDF (MSDF)   – sharp, well-antialiased fill edges.
//   A   = true signed distance field – smooth distance used for coverage & d.
//   Convention: 0.5 = glyph edge, >0.5 = inside, <0.5 = outside.
//
// ─── Reserved bind groups ────────────────────────────────────────────────────
//   group(0) binding(0): atlas texture array
//   group(0) binding(1): atlas sampler
//   group(1) binding(0): Uniforms { screen_size: vec2f }
//   group(2+):           available for USER_BINDINGS
//
// ─── Reserved vertex locations ───────────────────────────────────────────────
//   VertexInput:  @location(0) uvw        – atlas UV + layer index (W)
//                 @location(1) screen_pos – position in screen pixels
//                 @location(2+) → USER_VERTEX_IN
//   VertexOutput: @location(0) uvw
//                 @location(1+) → USER_VERTEX_OUT
//   Note: in the fragment stage, in.clip_position.xy is the pixel position.
//
// ─── Required user definition ────────────────────────────────────────────────
//   The user MUST provide this function in USER_HELPERS:
//
//   fn shade_glyph(in: VertexOutput, coverage: f32, d: f32) -> vec4f
//
//   Parameters:
//     in       – interpolated vertex output; includes all USER_VERTEX_OUT fields
//     coverage – MSDF fill mask in [0, 1]:
//                  1 = fully inside the glyph, 0 = fully outside, AA-blended at edge
//     d        – signed distance from the glyph edge in SDF units
//                  positive = inside, negative = outside
//   Return: straight-alpha RGBA for the ALPHA_BLENDING blend state.

struct VertexInput {
    @location(0) uvw: vec3f,
    @location(1) screen_pos: vec2f,
// <<< USER_VERTEX_IN >>>
}

struct VertexOutput {
    @builtin(position) clip_position: vec4f,
    @location(0) uvw: vec3f,
// <<< USER_VERTEX_OUT >>>
}

struct Uniforms {
    screen_size: vec2f,
}

@group(0) @binding(0) var atlas: texture_2d_array<f32>;
@group(0) @binding(1) var atlas_sampler: sampler;
@group(1) @binding(0) var<uniform> uniforms: Uniforms;

// <<< USER_BINDINGS >>>

// <<< USER_HELPERS >>>

fn median(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

@vertex
fn vs_main(in: VertexInput) -> VertexOutput {
    var out: VertexOutput;
    let ndc = (in.screen_pos / uniforms.screen_size) * 2.0 - 1.0;
    out.clip_position = vec4f(ndc.x, -ndc.y, 0.0, 1.0);
    out.uvw = in.uvw;
// <<< USER_VERTEX_FORWARD >>>
    return out;
}

@fragment
fn fs_main(in: VertexOutput) -> @location(0) vec4f {
    let layer    = i32(in.uvw.z);
    let s        = textureSample(atlas, atlas_sampler, in.uvw.xy, layer);

    // MTSDF channels:
    //   RGB – multi-channel SDF for the sharp, well-antialiased fill edge.
    //   A   – true SDF for smooth per-pixel distance.
    let msdf     = median(s.r, s.g, s.b);
    let true_sdf = s.a;

    // Screen-space gradient magnitude — half-width of the AA transition band.
    let msdf_aa = length(vec2f(dpdx(msdf),     dpdy(msdf)));

    // Fill coverage: 1 inside the glyph, 0 outside, smoothly blended at the edge.
    let coverage = smoothstep(0.5 - msdf_aa, 0.5 + msdf_aa, msdf);

    // Signed distance from the glyph edge (positive = inside).
    let d = true_sdf - 0.5;

    return shade_glyph(in, coverage, d);
}
