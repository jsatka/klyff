//! MSDF calculation for a single position.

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
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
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
    let mut result = [0.; 4];
    result[3] = f32::INFINITY;
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
            let true_dist = signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[3] = result[3].min(true_dist);
        }
    }
    if !result[3].is_finite() {
        result[3] = 0.;
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
        transform(result[3], em_size),
    ]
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
pub(crate) fn mtsdf_grid(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    aabb: &Aabb,
    em_size: f32,
) -> [u8; 4] {
    let mut result = [0.; 4];
    result[3] = f32::INFINITY;
    for col in 0..3 {
        let (_, best_seg) = grid_find_closest_seg(pos, segs, grid, aabb, col);
        if let Some(seg) = best_seg {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
            let true_dist = signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[3] = result[3].min(true_dist);
        }
    }
    if !result[3].is_finite() {
        result[3] = 0.;
    }

    [
        transform(result[0], em_size),
        transform(result[1], em_size),
        transform(result[2], em_size),
        transform(result[3], em_size),
    ]
}

#[inline]
fn transform(dist: f32, em_size: f32) -> u8 {
    ((dist / em_size + 0.5).clamp(0., 1.) * 255.) as u8
}
