use glam::{Vec2, vec2};

use crate::{
    Aabb,
    bvh::BvhNode,
    math_curve::{are_very_close_points, cross},
    math_segment::{Segment, SegmentColor},
    segment::cycle_color,
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Split {
    seg_index: usize,
    t: f32,
    pos: Vec2,
}

const EPS: f32 = 1e-6;

#[derive(Default)]
pub(crate) struct IntersectRemoveState {
    visited: Vec<bool>,
    stack: Vec<RecolorVisit>,
    splits: Vec<Split>,
    valid_segment: Vec<bool>,

    l: String,
}

pub(crate) fn remove_intersecting_shapes(
    segments: &mut Vec<Segment>,
    nodes: &mut Vec<BvhNode>,
    state: &mut IntersectRemoveState,
) {
    state.splits.clear();

    // collect intersections
    for (i, seg) in segments.iter().enumerate() {
        let aabb = Aabb::from_segment(*seg);
        visit_bvh(nodes, 0, &|node_aabb| node_aabb.overlap(&aabb), &mut |j| {
            if j <= i {
                return;
            }
            let s2 = segments[j];
            if let Some((t1, t2, at)) = segment_intersection(seg.from, seg.to, s2.from, s2.to) {
                state.l.push_str(&format!("{seg:?} {s2:?} {at}\n"));
                state.splits.push(Split {
                    seg_index: i,
                    t: t1,
                    pos: at,
                });
                state.splits.push(Split {
                    seg_index: j,
                    t: t2,
                    pos: at,
                });
            }
        });
    }

    if state.splits.is_empty() {
        return;
    }

    state
        .splits
        .sort_by(|x, y| match x.seg_index.cmp(&y.seg_index) {
            std::cmp::Ordering::Equal => x.t.total_cmp(&y.t).reverse(),
            cmp => cmp,
        });
    state
        .splits
        .dedup_by(|x, y| are_very_close_points(x.pos, y.pos) && x.seg_index == y.seg_index);

    let len_before_split = segments.len();
    state.l.push_str("----\n");

    // split segments at intersections
    for i in 0..state.splits.len() {
        let Split { seg_index, pos, .. } = state.splits[i];
        let seg = segments[seg_index];
        let seg1 = Segment { to: pos, ..seg };
        let seg2 = Segment { from: pos, ..seg };
        segments[seg_index] = seg1;
        segments.push(seg2);
        state.l.push_str(&format!("{seg1:?} {seg2:?} {pos}\n"));
    }

    state.valid_segment.resize(segments.len(), false);
    for i in 0..segments.len() {
        state.valid_segment[i] = is_valid_segment(i, segments, len_before_split, nodes);
        state.l.push_str(&format!("remove {i} {:?}\n", segments[i]));
    }
    for i in (0..segments.len()).rev() {
        if !state.valid_segment[i] {
            segments.remove(i);
        }
    }

    crate::bvh::build_bvh(segments, nodes);
    recolor(segments, nodes, state);
}

enum RecolorVisit {
    Start {
        index: usize,
    },
    Continue {
        index: usize,
        previous_angle: i16,
        previous_color: SegmentColor,
    },
}
fn recolor(segments: &mut [Segment], nodes: &[BvhNode], state: &mut IntersectRemoveState) {
    state.stack.clear();
    state.stack.push(RecolorVisit::Start { index: 0 });
    state.visited.clear();
    state.visited.resize(segments.len(), false);

    fn push_next_segments(
        segments: &mut [Segment],
        i: usize,
        stack: &mut Vec<RecolorVisit>,
        nodes: &[BvhNode],
    ) {
        let seg = segments[i];
        let mut seg_aabb = Aabb::from_segment(seg);
        seg_aabb.min -= vec2(EPS, EPS);
        seg_aabb.max += vec2(EPS, EPS);

        let mut is_first = true;
        visit_bvh(nodes, 0, &|aabb| aabb.overlap(&seg_aabb), &mut |i| {
            if are_very_close_points(seg.to, segments[i].from) {
                if is_first {
                    stack.push(RecolorVisit::Continue {
                        index: i,
                        previous_angle: seg.angle(),
                        previous_color: seg.color,
                    });
                    is_first = false;
                } else {
                    stack.push(RecolorVisit::Start { index: i });
                }
            }
        });
    }

    while let Some(visit) = state.stack.pop() {
        match visit {
            RecolorVisit::Start { index } => {
                if state.visited[index] {
                    continue;
                }
                state.visited[index] = true;
                segments[index].color = SegmentColor::BlueRed;
                push_next_segments(segments, index, &mut state.stack, nodes);
            }
            RecolorVisit::Continue {
                index,
                previous_angle,
                previous_color,
            } => {
                if state.visited[index] {
                    continue;
                }
                state.visited[index] = true;
                let angle = segments[index].angle();
                let is_corner = if let Some(seg_prev_angle) = segments[index].prev_angle {
                    segments[index].prev_angle = None;
                    seg_prev_angle != previous_angle
                } else {
                    segments[index].prev_angle = Some(previous_angle);
                    angle != previous_angle
                };
                let mut color = previous_color;
                if is_corner {
                    cycle_color(&mut color);
                }
                segments[index].color = color;
                push_next_segments(segments, index, &mut state.stack, nodes);
            }
        }
    }
}

pub(crate) fn segment_intersection(
    s1_from: Vec2,
    s1_to: Vec2,
    s2_from: Vec2,
    s2_to: Vec2,
) -> Option<(f32, f32, Vec2)> {
    let p = s1_from;
    let r = s1_to - s1_from;
    let q = s2_from;
    let s = s2_to - s2_from;

    let rxs = cross(r, s);
    let q_p = q - p;

    // Parallel or colinear
    if rxs.abs() < EPS {
        return None;
    }

    let t = cross(q_p, s) / rxs;
    let u = cross(q_p, r) / rxs;

    if (EPS..=1.0 - EPS).contains(&t) && (EPS..=1.0 - EPS).contains(&u) {
        Some((t, u, p + r * t))
    } else {
        None
    }
}

fn is_valid_segment(
    segment_index: usize,
    segs: &[Segment],
    bvh_end_at: usize,
    nodes: &[BvhNode],
) -> bool {
    let segment = segs[segment_index];
    let midpoint = segment.from.midpoint(segment.to);
    let mut winding_num = 0;

    visit_bvh(
        nodes,
        0,
        &|node_aabb| {
            node_aabb.min.y <= midpoint.y
                && node_aabb.max.y >= midpoint.y
                && node_aabb.max.x >= midpoint.x
        },
        &mut |i| {
            let seg = segs[i];
            if i == segment_index {
                return;
            }
            winding_num += winding_contribution(midpoint, &seg);
        },
    );
    for seg in &segs[bvh_end_at..] {
        winding_num += winding_contribution(midpoint, &seg);
    }

    let self_winding = if segment.from.y == segment.to.y {
        0
    } else {
        winding_contribution(midpoint - glam::vec2(1., 0.), &segment)
    };
    winding_num >= -1
        && winding_num <= 1
        && (winding_num + self_winding) >= -1
        && (winding_num + self_winding) <= 1
}

fn winding_contribution(p: Vec2, seg: &Segment) -> i32 {
    const EPS: f32 = 1e-6;
    let mut a = seg.from;
    let mut b = seg.to;

    // Ensure a.y <= b.y
    if a.y > b.y {
        std::mem::swap(&mut a, &mut b);
    }

    // Ray does not cross segment vertically
    if p.y < a.y - EPS || p.y > b.y + EPS {
        return 0;
    }

    // Compute x intersection
    let t = (p.y - a.y) / (b.y - a.y);
    let x_int = a.x + t * (b.x - a.x);

    if x_int <= p.x {
        return 0;
    }

    // Orientation determines winding sign
    let cross = (seg.to - seg.from).perp_dot(p - seg.from);
    if cross > 0.0 { 1 } else { -1 }
}

fn visit_bvh(
    nodes: &[BvhNode],
    node_index: usize,
    test: &impl Fn(&Aabb) -> bool,
    process: &mut impl FnMut(usize),
) {
    let node = &nodes[node_index];
    match &node.content {
        crate::bvh::BvhNodeContent::Child { right_index } => {
            let left_index = node_index + 1;
            let right_index = *right_index;
            let left_node = &nodes[left_index];
            let right_node = &nodes[right_index];
            if test(&left_node.aabb) {
                visit_bvh(nodes, left_index, test, process);
            }
            if test(&right_node.aabb) {
                visit_bvh(nodes, right_index, test, process);
            }
        }
        crate::bvh::BvhNodeContent::Leaf {
            from_index,
            to_index,
        } => {
            for i in *from_index..*to_index {
                process(i)
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use glam::vec2;
    use proptest::prelude::*;

    use crate::{
        SegmentCollector,
        bvh::{BvhNode, BvhNodeContent, build_bvh},
        math_segment::Segment,
    };

    fn make_polys(polys: Vec<Vec<Vec2>>) -> Vec<Segment> {
        let mut segs = vec![];
        let mut collector = SegmentCollector::new(&mut segs, 1.);
        for poly in polys {
            let mut point_iter = poly.into_iter();
            if let Some(first) = point_iter.next() {
                collector.move_to(first.x, first.y);
            }

            for point in point_iter {
                collector.line_to(point.x, point.y);
            }

            collector.close();
        }

        segs
    }

    #[test]
    fn valid_edge_check() {
        let mut poly = make_polys(vec![
            vec![
                vec2(0.0, 0.0),
                vec2(0.0, 10.0),
                vec2(10.0, 10.0),
                vec2(10.0, 0.0),
            ],
            vec![vec2(1., 1.), vec2(1., 9.), vec2(9., 9.), vec2(9., 1.)],
        ]);
        let mut nodes: Vec<BvhNode> = vec![];
        build_bvh(&mut poly, &mut nodes);
        for (i, s) in poly.iter().enumerate() {
            if s.from.x == 1. || s.from.x == 9. {
                assert!(
                    !is_valid_segment(i, &poly, poly.len(), &nodes),
                    "Segment {s:?} failed"
                );
            } else {
                assert!(
                    is_valid_segment(i, &poly, poly.len(), &nodes),
                    "Segment {s:?} failed"
                );
            }
        }
    }

    #[test]
    fn completely_enclosed() {}

    #[test]
    fn intersecting() {}

    #[test]
    fn intersecting_with_hole() {}

    proptest! {
        #[test]
        fn random_polygons(segments in Segment::arbitrary_poly_multi(0.2, 1..30, 3..30)) {
            test_random_polygons(segments);
        }
    }
    fn test_random_polygons(mut segs: Vec<Segment>) {
        let mut nodes: Vec<BvhNode> = vec![];
        build_bvh(&mut segs, &mut nodes);
        let mut state = IntersectRemoveState::default();
        remove_intersecting_shapes(&mut segs, &mut nodes, &mut state);

        for (i, node) in nodes.iter().enumerate() {
            match &node.content {
                BvhNodeContent::Child { right_index } => {
                    let left = &nodes[i + 1];
                    let right = &nodes[*right_index];
                    let left_contained = node.aabb.contains(&left.aabb);
                    let right_contained = node.aabb.contains(&right.aabb);
                    assert!(
                        left_contained,
                        "BVH node {i} no longer contains left child ({:?}, {:?})",
                        node.aabb, left.aabb
                    );
                    assert!(
                        right_contained,
                        "BVH node {i} no longer contains right child ({:?}, {:?})",
                        node.aabb, right.aabb
                    );
                }
                BvhNodeContent::Leaf {
                    from_index,
                    to_index,
                } => {
                    for i in *from_index..*to_index {
                        let seg = segs[i];
                        let contained = node.aabb.contains(&Aabb::from_segment(seg));
                        assert!(
                            contained,
                            "BVH node {i} no longer contains segment ({:?}, {:?})",
                            &node.aabb, seg
                        );
                    }
                }
            }
        }

        let mut intersection = vec![];
        for (i, seg) in segs.iter().enumerate() {
            let aabb = Aabb::from_segment(*seg);
            visit_bvh(&nodes, 0, &|node_aabb| node_aabb.overlap(&aabb), &mut |j| {
                if j <= i {
                    return;
                }
                let s2 = segs[j];
                if let Some(at) = segment_intersection(seg.from, seg.to, s2.from, s2.to) {
                    intersection.push((i, j, at));
                }
            });
        }

        let mut l = "".to_string();
        for seg in segs.iter() {
            l.push_str(&format!("{seg:?}\n"));
        }
        assert!(
            intersection.is_empty(),
            "There are still intersections left: {intersection:?}\n----\n{}\n----\n{l}",
            state.l
        );
    }
}
