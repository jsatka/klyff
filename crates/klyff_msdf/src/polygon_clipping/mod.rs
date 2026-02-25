mod intersection;
mod recolor;
mod validity;

use glam::Vec2;
use recolor::RecolorVisit;

use crate::{Aabb, bvh::BvhNode, math_curve::are_very_close_points, math_segment::Segment};

const EPS: f32 = 1e-6;

#[derive(Default)]
pub(crate) struct IntersectRemoveState {
    visited: Vec<bool>,
    stack: Vec<RecolorVisit>,
    splits: Vec<Split>,
    valid_segment: Vec<bool>,
}

#[derive(Debug, Clone, Copy)]
struct Split {
    seg_index: usize,
    t: f32,
    pos: Vec2,
}

pub(crate) fn remove_intersecting_shapes(
    segments: &mut Vec<Segment>,
    nodes: &mut Vec<BvhNode>,
    state: &mut IntersectRemoveState,
    shape_closest_distance_sqr: &mut f32,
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
            match intersection::segment_intersection(seg.from, seg.to, s2.from, s2.to) {
                intersection::SegmentIntersection::Parallel => {}
                intersection::SegmentIntersection::Colinear => {}
                intersection::SegmentIntersection::NonIntersecting {
                    closest_distance_sqr,
                } => {
                    *shape_closest_distance_sqr =
                        shape_closest_distance_sqr.min(closest_distance_sqr);
                }
                intersection::SegmentIntersection::Intersect { s1_t, s2_t, pos } => {
                    state.splits.push(Split {
                        seg_index: i,
                        t: s1_t,
                        pos,
                    });
                    state.splits.push(Split {
                        seg_index: j,
                        t: s2_t,
                        pos,
                    });
                }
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

    // split segments at intersections
    for i in 0..state.splits.len() {
        let Split { seg_index, pos, .. } = state.splits[i];
        let seg = segments[seg_index];
        let seg1 = Segment { to: pos, ..seg };
        let seg2 = Segment { from: pos, ..seg };
        segments[seg_index] = seg1;
        segments.push(seg2);
    }

    state.valid_segment.resize(segments.len(), false);
    for i in 0..segments.len() {
        state.valid_segment[i] = validity::is_valid_segment(i, segments, len_before_split, nodes);
    }
    for i in (0..segments.len()).rev() {
        if !state.valid_segment[i] {
            segments.remove(i);
        }
    }

    crate::bvh::build_bvh(segments, nodes);
    recolor::recolor(segments, nodes, state);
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
        polygon_clipping::intersection::SegmentIntersection,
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
                    !validity::is_valid_segment(i, &poly, poly.len(), &nodes),
                    "Segment {s:?} failed"
                );
            } else {
                assert!(
                    validity::is_valid_segment(i, &poly, poly.len(), &nodes),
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
        remove_intersecting_shapes(&mut segs, &mut nodes, &mut state, &mut 0.);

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
                if let SegmentIntersection::Intersect { pos, .. } =
                    intersection::segment_intersection(seg.from, seg.to, s2.from, s2.to)
                {
                    intersection.push((i, j, pos));
                }
            });
        }

        let mut l = "".to_string();
        for seg in segs.iter() {
            l.push_str(&format!("{seg:?}\n"));
        }
        assert!(
            intersection.is_empty(),
            "There are still intersections left: {intersection:?}\n----\n{l}",
        );
    }
}
