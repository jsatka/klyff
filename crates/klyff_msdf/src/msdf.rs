use super::{
    bvh::{BvhNode, BvhNodeContent},
    math::{
        Segment, dist_point_to_aabb_sqr, pseudo_signed_dist_point_to_segment,
        signed_dist_point_to_segment_sqr,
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
pub(crate) fn msdf(pos: Vec2, segs: &[Segment], nodes: &[BvhNode]) -> [f32; 3] {
    let mut state = MsdfState {
        best_dist: [f32::INFINITY; 3],
        best_seg: [0; 3],
        segs,
        nodes,
        pos,
        short_circuited: [false; 3],
    };
    visit(&mut state, 0, [true; 3]);
    let mut result = [0.; 3];
    for col in 0..3 {
        if state.best_dist[col].is_finite() {
            let seg = &state.segs[state.best_seg[col]];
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
pub(crate) fn mtsdf(pos: Vec2, segs: &[Segment], nodes: &[BvhNode]) -> [f32; 4] {
    let mut state = MsdfState {
        best_dist: [f32::INFINITY; 3],
        best_seg: [0; 3],
        segs,
        nodes,
        pos,
        short_circuited: [false; 3],
    };
    visit(&mut state, 0, [true; 3]);
    let mut result = [0.; 4];
    result[3] = f32::INFINITY;
    for col in 0..3 {
        if state.best_dist[col].is_finite() {
            let seg = &state.segs[state.best_seg[col]];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.to);
            result[col] = pseudo_dist;
            result[3] = result[3].min(state.best_dist[col])
        }
    }
    if result[3].is_finite() {
        result[3] = result[3].signum() * result[3].abs().sqrt();
    } else {
        result[3] = 0.;
    }

    result
}

struct MsdfState<'a> {
    best_dist: [f32; 3],
    best_seg: [usize; 3],
    segs: &'a [Segment],
    nodes: &'a [BvhNode],
    pos: Vec2,
    short_circuited: [bool; 3],
}

fn visit(s: &mut MsdfState<'_>, node_index: usize, mut visit_mask: [bool; 3]) {
    let node = &s.nodes[node_index];
    let dist_to_node_aabb = dist_point_to_aabb_sqr(s.pos, node.aabb);
    for col in 0..3 {
        if s.short_circuited[col] || dist_to_node_aabb > s.best_dist[col] {
            visit_mask[col] = false;
        }
    }
    if visit_mask == [false; 3] {
        return;
    }

    match &node.content {
        BvhNodeContent::Child { right_index } => {
            // Guaranteed to be in bound. Right node is always pushed after left node.
            let left_index = node_index + 1;
            let right_index = *right_index;
            let left_node = &s.nodes[node_index + 1];
            let right_node = &s.nodes[right_index];

            let dist_to_left = dist_point_to_aabb_sqr(s.pos, left_node.aabb);
            let dist_to_right = dist_point_to_aabb_sqr(s.pos, right_node.aabb);

            if dist_to_left < dist_to_right {
                visit(s, left_index, visit_mask);
                visit(s, right_index, visit_mask);
            } else {
                visit(s, right_index, visit_mask);
                visit(s, left_index, visit_mask);
            }
        }
        BvhNodeContent::Leaf {
            from_index,
            to_index,
        } => {
            let segs = &s.segs[*from_index..*to_index];
            for (offset, seg) in segs.iter().enumerate() {
                let dist = signed_dist_point_to_segment_sqr(s.pos, seg.from, seg.to);
                for col in 0..3 {
                    if seg.color[col] {
                        if dist == 0. {
                            s.best_dist[col] = dist;
                            s.best_seg[col] = *from_index + offset;
                            s.short_circuited[col] = true;
                        } else if dist < s.best_dist[col] {
                            s.best_dist[col] = dist;
                            s.best_seg[col] = *from_index + offset;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod test {
    // generate random segments, and check if `visit` actually finds the nearest segment
    // msdf and mtsdf won't be tested, intentionally, it will be tested by integration test code
}
