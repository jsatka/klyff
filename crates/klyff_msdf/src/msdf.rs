//! MSDF calculation for a single position.

use crate::math_segment::{orthogonality, unsigned_dist_point_to_segment_sqr};

use super::{
    bvh::{BvhNode, bvh_find_closest_seg},
    grid::{Grid, grid_find_closest_seg},
    math_segment::{
        Aabb, Segment, pseudo_signed_dist_point_to_segment, signed_dist_point_to_segment,
    },
};

use glam::Vec2;

/// Calculate MSDF (Multi-channel SDF) of a point.
/// Based on Algorithm 7 of Chlumsky's thesis.
///
/// # Parameters
/// - `pos`: Position to calculate MSDF of
/// - `segs`: Line segments, after being reordered by `build_bvh`.
/// - `nodes`: BVH nodes, constructed by `build_bvh`.
/// - `em_size`: Length of 1 em
///
/// # Returns
/// - Pseudo distance in R, G, B color channels.
pub(crate) fn msdf_bvh(pos: Vec2, segs: &[Segment], nodes: &[BvhNode], em_size: f32) -> [u8; 3] {
    let (_, best_seg) = bvh_find_closest_seg(pos, segs, nodes);
    let mut result = [0.; 3];
    let mut best_segs = [0; 3];
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
            best_segs[col] = seg;
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
        }
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
    ]
}

/// Calculate MTSDF (Multi-channel + true sdf) of a point.
///
/// # Parameters
/// - `pos`: Position to calculate MTSDF of
/// - `segs`: Line segments, after being reordered by `build_bvh`.
/// - `nodes`: BVH nodes, constructed by `build_bvh`.
/// - `em_size`: Length of 1 em
///
/// # Returns
/// - Pseudo distance in R, G, B color channels, plus true distance in A color channel.
pub(crate) fn mtsdf_bvh(pos: Vec2, segs: &[Segment], nodes: &[BvhNode], em_size: f32) -> [u8; 4] {
    let (_, best_seg) = bvh_find_closest_seg(pos, segs, nodes);
    let mut result = [0.; 3];
    let mut closest_segment = 0;
    let mut closest_distance = f32::INFINITY;
    let mut max_ortho = 0.;

    for col in 0..3 {
        if let Some(seg_index) = best_seg[col] {
            let seg = &segs[seg_index];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;

            let true_dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
            let true_ortho = orthogonality(pos, seg.from, seg.to);
            let diff = true_dist - closest_distance;
            let smaller = diff <= -1e-6;
            let equal = diff.abs() < 1e-6;
            if smaller || (equal && true_ortho > max_ortho) {
                closest_distance = true_dist;
                closest_segment = seg_index;
                max_ortho = true_ortho
            }
        }
    }

    if closest_distance.is_finite() {
        closest_distance =
            signed_dist_point_to_segment(pos, segs[closest_segment].from, segs[closest_segment].to);
    } else {
        closest_distance = 0.;
    }

    let xd = [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
        transform(closest_distance, em_size),
    ];

    xd
}

/// Calculate MSDF (Multi-channel SDF) of a point.
/// Based on Algorithm 7 of Chlumsky's thesis.
///
/// # Parameters
/// - `pos`: Position to calculate MSDF of
/// - `segs`: Line segments, after being reordered by `build_bvh`.
/// - `nodes`: BVH nodes, constructed by `build_bvh`.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels.
#[expect(dead_code)]
pub(crate) fn msdf_grid(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    aabb: &Aabb,
    em_size: f32,
) -> [u8; 3] {
    let mut result = [0.; 3];
    for col in 0..3 {
        let (_, best_seg) = grid_find_closest_seg(pos, segs, grid, aabb, col);
        if let Some(seg) = best_seg {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
        }
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
    ]
}

/// Calculate MTSDF (Multi-channel + true sdf) of a point.
///
/// # Parameters
/// - `pos`: Position to calculate MTSDF of
/// - `segs`: Line segments, after being reordered by `build_bvh`.
/// - `nodes`: BVH nodes, constructed by `build_bvh`.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels, plus true distance in A color channel.
#[expect(dead_code)]
pub(crate) fn mtsdf_grid(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    aabb: &Aabb,
    em_size: f32,
) -> [u8; 4] {
    let mut result = [0.; 3];
    let mut closest_segment = 0;
    let mut closest_distance = f32::INFINITY;
    let mut max_ortho = 0.;

    for col in 0..3 {
        let (_, best_seg) = grid_find_closest_seg(pos, segs, grid, aabb, col);
        if let Some(seg_index) = best_seg {
            let seg = &segs[seg_index];

            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;

            let true_dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
            let true_ortho = orthogonality(pos, seg.from, seg.to);
            let diff = true_dist - closest_distance;
            let smaller = diff <= -1e-6;
            let equal = diff.abs() < 1e-6;
            if smaller || (equal && true_ortho > max_ortho) {
                closest_distance = true_dist;
                closest_segment = seg_index;
                max_ortho = true_ortho
            }
        }
    }

    if closest_distance.is_finite() {
        closest_distance =
            signed_dist_point_to_segment(pos, segs[closest_segment].from, segs[closest_segment].to);
    } else {
        closest_distance = 0.;
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
        transform(closest_distance, em_size),
    ]
}

#[expect(dead_code)]
pub(crate) fn msdf_brute_force(pos: Vec2, segs: &[Segment], em_size: f32) -> [u8; 3] {
    let mut result = [0.; 3];
    for col in 0..3 {
        let (_, best_seg) = brute_force_closest_seg(pos, segs, col);
        if let Some(seg) = best_seg {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
        }
    }

    let xd = [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
    ];
    xd
}

#[expect(dead_code)]
pub(crate) fn mtsdf_brute_force(pos: Vec2, segs: &[Segment], em_size: f32) -> [u8; 4] {
    let mut result = [0.; 3];
    let mut closest_segment = 0;
    let mut closest_distance = f32::INFINITY;
    let mut max_ortho = 0.;

    for col in 0..3 {
        let (_, best_seg) = brute_force_closest_seg(pos, segs, col);
        if let Some(seg_index) = best_seg {
            let seg = &segs[seg_index];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;

            let true_dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
            let true_ortho = orthogonality(pos, seg.from, seg.to);
            let diff = true_dist - closest_distance;
            let smaller = diff <= -1e-6;
            let equal = diff.abs() < 1e-6;
            if smaller || (equal && true_ortho > max_ortho) {
                closest_distance = true_dist;
                closest_segment = seg_index;
                max_ortho = true_ortho
            }
        }
    }

    if closest_distance.is_finite() {
        closest_distance =
            signed_dist_point_to_segment(pos, segs[closest_segment].from, segs[closest_segment].to);
    } else {
        closest_distance = 0.;
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
        transform(closest_distance, em_size),
    ]
}

fn brute_force_closest_seg(pos: Vec2, segs: &[Segment], col: usize) -> (f32, Option<usize>) {
    let mut min_seg = None;
    let mut min_dist = f32::INFINITY;
    let mut max_ortho = f32::MIN;
    for (i, seg) in segs.iter().enumerate() {
        if !seg.color[col] {
            continue;
        }
        let d = crate::math_segment::unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        let ortho = crate::math_segment::orthogonality(pos, seg.from, seg.to);
        let less = d <= min_dist - 1e-6;
        let equal = (d - min_dist).abs() < 1e-6;
        if less || (equal && ortho > max_ortho) {
            min_dist = d;
            min_seg = Some(i);
            max_ortho = ortho;
        }
    }
    (min_dist, min_seg)
}

/// Correct collisions that cause visual artifacts (Chlumsky's paper, chapter 4.4.3).
///
/// # Parameters
/// - `colors`: The color buffer, flattened, indexed by (width * height + column) * stride + color component.
/// - `width`: width of the buffer.
/// - `height`: height of the buffer.
/// - `stride`: number of bytes of one color. 3 for msdf and 4 for mtsdf.
pub(crate) fn collision_correct(colors: &mut [u8], width: usize, height: usize, stride: usize) {
    const SHARP_JUMP_THRESHOLD: u8 = 96;
    fn sharp_jump(a: u8, b: u8) -> u8 {
        let min = a.min(b);
        let max = a.max(b);
        let is_sharp = max > 127 && min <= 127 && (max - min) > SHARP_JUMP_THRESHOLD;
        if is_sharp { 1 } else { 0 }
    }

    #[inline]
    fn process_x(colors: &mut [u8], width: usize, stride: usize, x: usize, y: usize) {
        let this = (y * width + x) * stride;
        let offsetx = (y * width + x + 1) * stride;
        let sharp_jump_count_x = sharp_jump(colors[this], colors[offsetx])
            + sharp_jump(colors[this + 1], colors[offsetx + 1])
            + sharp_jump(colors[this + 2], colors[offsetx + 2]);
        if sharp_jump_count_x >= 2 {
            let median = median(colors[this], colors[this + 1], colors[this + 2]);
            colors[this] = median;
            colors[this + 1] = median;
            colors[this + 2] = median;
        }
    }
    #[inline]
    fn process_y(colors: &mut [u8], width: usize, stride: usize, x: usize, y: usize) {
        let this = (y * width + x) * stride;
        let offsety = ((y + 1) * width + x) * stride;
        let sharp_jump_count_y = sharp_jump(colors[this], colors[offsety])
            + sharp_jump(colors[this + 1], colors[offsety + 1])
            + sharp_jump(colors[this + 2], colors[offsety + 2]);
        if sharp_jump_count_y >= 2 {
            let median = median(colors[this], colors[this + 1], colors[this + 2]);
            colors[this] = median;
            colors[this + 1] = median;
            colors[this + 2] = median;
        }
    }

    for y in 0..(height - 1) {
        for x in 0..(width - 1) {
            process_x(colors, width, stride, x, y);
            process_y(colors, width, stride, x, y);
        }
    }
    for y in 0..(height - 1) {
        let x = width - 1;
        process_y(colors, width, stride, x, y);
    }
    for x in 0..(width - 1) {
        let y = height - 1;
        process_x(colors, width, stride, x, y);
    }
}

pub fn median(r: u8, g: u8, b: u8) -> u8 {
    u8::max(r.min(g), r.max(g).min(b))
}

#[inline]
fn transform(dist: f32, em_size: f32) -> u8 {
    ((dist / (em_size * 0.25) + 0.5).clamp(0., 1.) * 255.) as u8
}
