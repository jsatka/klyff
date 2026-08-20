mod intersection;
mod recolor;
mod validity;

use glam::Vec2;
use recolor::RecolorVisit;

use crate::{Aabb, math_curve::are_very_close_points, math_segment::Segment};

const EPS: f32 = 1e-6;

// This stage currently uses a brute-force pair scan. Keep its worst-case CPU
// work deterministic even when the outline collector's segment cap is met.
// A real spatial index can raise or remove this limit in a later algorithm
// version without allowing untrusted outlines to monopolize preparation now.
const MAX_INTERSECTION_PAIR_TESTS: usize = 131_072;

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

/// Split intersecting segments and discard edges that do not contribute to the
/// shape outline.
///
/// Returns `None` when cleanup removes the complete outline or intersection
/// splitting would exceed `max_segments`. Callers must treat either case as
/// unsupported vector input instead of attempting generation.
pub(crate) fn remove_intersecting_shapes(
    segments: &mut Vec<Segment>,
    state: &mut IntersectRemoveState,
    max_segments: usize,
) -> Option<f32> {
    let mut shape_closest_distance_sqr = f32::MAX;
    state.splits.clear();

    let split_record_limit = max_segments.checked_sub(segments.len())?;
    let pair_test_count = segments
        .len()
        .checked_mul(segments.len().saturating_sub(1))?
        / 2;
    if pair_test_count > MAX_INTERSECTION_PAIR_TESTS {
        return None;
    }

    // collect intersections
    for (i, seg) in segments.iter().enumerate() {
        let aabb = Aabb::from_segment(*seg);
        for (j, s2) in segments.iter().copied().enumerate().skip(i + 1) {
            if !Aabb::from_segment(s2).overlap(&aabb) {
                continue;
            }
            match intersection::segment_intersection(seg.from, seg.to, s2.from, s2.to) {
                intersection::SegmentIntersection::Parallel => {}
                intersection::SegmentIntersection::Colinear => {}
                intersection::SegmentIntersection::NonIntersecting {
                    closest_distance_sqr,
                } => {
                    shape_closest_distance_sqr =
                        shape_closest_distance_sqr.min(closest_distance_sqr);
                }
                intersection::SegmentIntersection::Intersect { s1_t, s2_t, pos } => {
                    // Each intersection contributes two candidate split records. Reject before
                    // pushing beyond the final segment expansion budget; otherwise duplicate
                    // intersections could build an O(n^2) Vec only to be deduplicated later.
                    if state
                        .splits
                        .len()
                        .checked_add(2)
                        .is_none_or(|next_len| next_len > split_record_limit)
                    {
                        return None;
                    }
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
        }
    }

    if state.splits.is_empty() {
        return Some(shape_closest_distance_sqr);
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

    if segments
        .len()
        .checked_add(state.splits.len())
        .is_none_or(|total| total > max_segments)
    {
        return None;
    }

    let len_before_split = segments.len();

    // split segments at intersections
    for i in 0..state.splits.len() {
        let Split { seg_index, pos, .. } = state.splits[i];
        let seg = segments[seg_index];
        // TODO: All quads are flattened to line segment. We accepts a small loss in fidelity for now.
        let (seg1, seg2) = seg.split_at(pos);
        segments[seg_index] = seg1;
        segments.push(seg2);
    }

    state.valid_segment.resize(segments.len(), false);
    for i in 0..segments.len() {
        state.valid_segment[i] = validity::is_valid_segment(i, segments, len_before_split);
    }
    for i in (0..segments.len()).rev() {
        if !state.valid_segment[i] {
            segments.remove(i);
        }
    }

    if segments.is_empty() {
        return None;
    }
    recolor::recolor(segments, state);

    Some(shape_closest_distance_sqr)
}

// TEMP: BVH-free brute scan for bench comparison. Per-segment AABB test
// preserves the same filter semantics callers had before.
fn visit_bvh(segments: &[Segment], test: &impl Fn(&Aabb) -> bool, process: &mut impl FnMut(usize)) {
    for (i, seg) in segments.iter().enumerate() {
        let aabb = Aabb::from_segment(*seg);
        if test(&aabb) {
            process(i);
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use proptest::prelude::*;

    use crate::{
        math_segment::{Segment, SegmentColor},
        polygon_clipping::intersection::SegmentIntersection,
    };

    fn radial_intersections(count: usize) -> Vec<Segment> {
        (0..count)
            .map(|index| {
                let angle = std::f32::consts::PI * index as f32 / count as f32;
                let direction = Vec2::new(angle.cos(), angle.sin()) * 100.0;
                Segment {
                    from: -direction,
                    mid: Vec2::ZERO,
                    to: direction,
                    color: SegmentColor::White,
                    prev_angle: None,
                }
            })
            .collect()
    }

    #[test]
    fn intersection_expansion_respects_segment_cap() {
        let mut segments = vec![
            Segment {
                from: Vec2::new(0.0, 0.0),
                mid: Vec2::new(0.5, 0.5),
                to: Vec2::new(1.0, 1.0),
                color: SegmentColor::White,
                prev_angle: None,
            },
            Segment {
                from: Vec2::new(0.0, 1.0),
                mid: Vec2::new(0.5, 0.5),
                to: Vec2::new(1.0, 0.0),
                color: SegmentColor::White,
                prev_angle: None,
            },
        ];
        let original = segments.clone();
        let mut state = IntersectRemoveState::default();

        assert_eq!(
            remove_intersecting_shapes(&mut segments, &mut state, 3),
            None
        );
        assert_eq!(segments, original);
    }

    #[test]
    fn excessive_pair_work_is_rejected_before_intersection_collection() {
        // 513 choose 2 is 131,328, just beyond the deterministic work cap.
        // Every line intersects every other line, so an unbounded collector
        // would immediately start building a quadratic split list.
        let mut segments = radial_intersections(513);
        let original = segments.clone();
        let mut state = IntersectRemoveState::default();

        assert_eq!(
            remove_intersecting_shapes(&mut segments, &mut state, 1_024),
            None
        );
        assert!(
            state.splits.is_empty(),
            "pair-work preflight must reject before collecting any split records"
        );
        assert_eq!(segments, original);
    }

    #[test]
    fn raw_split_records_stop_at_expansion_budget_before_sort() {
        // This input remains just within the pair-work cap, but all pairs
        // intersect at the same point. Deduplication would collapse the raw
        // records substantially; waiting for it would first accumulate and
        // sort O(n^2) records.
        let mut segments = radial_intersections(512);
        let original = segments.clone();
        let mut state = IntersectRemoveState::default();

        assert_eq!(
            remove_intersecting_shapes(&mut segments, &mut state, 1_024),
            None
        );
        assert_eq!(
            state.splits.len(),
            1_024 - original.len(),
            "the raw split list must never grow beyond the final expansion budget"
        );
        assert!(
            state
                .splits
                .windows(2)
                .any(|pair| pair[0].seg_index > pair[1].seg_index),
            "early rejection must occur before sorting the partial split list"
        );
        assert_eq!(segments, original);
    }

    proptest! {
        #[test]
        fn random_polygons(segments in Segment::arbitrary_poly_multi(0.2, 1..10, 3..15)) {
            test_random_polygons(segments);
        }
    }
    fn test_random_polygons(mut segs: Vec<Segment>) {
        let mut state = IntersectRemoveState::default();
        remove_intersecting_shapes(&mut segs, &mut state, usize::MAX);

        let mut intersection = vec![];
        for (i, seg) in segs.iter().enumerate() {
            let aabb = Aabb::from_segment(*seg);
            visit_bvh(&segs, &|seg_aabb| seg_aabb.overlap(&aabb), &mut |j| {
                if j <= i {
                    return;
                }
                let s2 = segs[j];
                if let SegmentIntersection::Intersect { pos, s1_t, s2_t } =
                    intersection::segment_intersection(seg.from, seg.to, s2.from, s2.to)
                {
                    let eps = 1e-3;
                    if (seg.from.distance(pos) > eps && seg.to.distance(pos) > eps)
                        && (s2.from.distance(pos) > eps && s2.to.distance(pos) > eps)
                    {
                        intersection.push((seg, s2, pos, s1_t, s2_t));
                    }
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
