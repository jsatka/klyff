use super::{
    bvh::{BvhNode, BvhNodeContent},
    grid::Grid,
    math::{
        Aabb, Segment, dist_point_to_aabb_sqr, pseudo_signed_dist_point_to_segment,
        signed_dist_point_to_segment, unsigned_dist_point_to_segment_sqr,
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
///
/// # Returns
/// - Pseudo distance in R, G, B color channels.
pub(crate) fn msdf_bvh(pos: Vec2, segs: &[Segment], nodes: &[BvhNode]) -> [f32; 3] {
    let (_, best_seg) = bvh_find_closest_seg(pos, segs, nodes);
    let mut result = [0.; 3];
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
        }
    }

    result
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
pub(crate) fn mtsdf_bvh(pos: Vec2, segs: &[Segment], nodes: &[BvhNode]) -> [f32; 4] {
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

    result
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
pub(crate) fn msdf_grid(pos: Vec2, segs: &[Segment], grid: &Grid, aabb: &Aabb) -> [f32; 3] {
    let mut result = [0.; 3];
    for col in 0..3 {
        let (_, best_seg) = grid_find_closest_seg(pos, segs, grid, aabb, col);
        if let Some(seg) = best_seg {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
        }
    }

    result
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
pub(crate) fn mtsdf_grid(pos: Vec2, segs: &[Segment], grid: &Grid, aabb: &Aabb) -> [f32; 4] {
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

    result
}

fn grid_find_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    bound: &Aabb,
    col: usize,
) -> (f32, Option<usize>) {
    let mut best_dist = f32::INFINITY;
    let mut best_seg = None;

    let candidates = grid.candidates_for_pos(pos, &bound, col);
    for candidate in candidates {
        let seg = &segs[*candidate];
        let dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        if dist < best_dist {
            best_dist = dist;
            best_seg = Some(*candidate);
        }
    }
    (best_dist, best_seg)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::math::bound_of_segments;
    use proptest::prelude::*;

    fn arb_positions() -> impl Strategy<Value = glam::Vec2> {
        let pos_range = -100.0..=100.0f32;
        (pos_range.clone(), pos_range).prop_map(|(x, y)| glam::vec2(x, y))
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(100))]
        #[test]
        fn find_nearest_segment(segments in Segment::arbitrary_vec(64..256), pos in arb_positions()) {
            test_find_nearest_segment(segments, pos)
        }
    }

    fn test_find_nearest_segment(mut segments: Vec<Segment>, pos: glam::Vec2) {
        let aabb = bound_of_segments(&segments);
        let mut grid = Grid::new();
        grid.rebuild_for_segments(&mut segments, &aabb);

        for col in 0..3 {
            let closest_seg = {
                let (best_dist, best_seg) =
                    grid_find_closest_seg(pos, &segments, &grid, &aabb, col);
                best_seg.map(|seg| (seg, best_dist))
            };

            let actual_closest_seg = {
                let mut min_seg = None;
                let mut min_dist = f32::INFINITY;
                for (i, seg) in segments.iter().enumerate() {
                    if !seg.color[col] {
                        continue;
                    }
                    let d = super::unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
                    if d < min_dist {
                        min_dist = d;
                        min_seg = Some((i, d));
                    }
                }
                min_seg
            };

            let closest_seg_index = closest_seg.map(|x| x.0);
            let actual_closest_seg_index = actual_closest_seg.map(|x| x.0);
            let closest_seg_dist = closest_seg.map(|x| x.1);
            let actual_closest_seg_dist = actual_closest_seg.map(|x| x.1);
            assert_eq!(
                closest_seg_dist, actual_closest_seg_dist,
                "Actual closest edge is at {actual_closest_seg_index:?} (d = {actual_closest_seg_dist:?}), \
while calculation yield {closest_seg_index:?} (d = {closest_seg_dist:?})"
            );
        }
    }
}
