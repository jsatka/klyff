//! BVH method for retrieving closest segment.

use super::math_segment::{
    Aabb, Axis, Segment, dist_point_to_aabb_sqr, orthogonality, unsigned_dist_point_to_segment_sqr,
};
use glam::Vec2;

// This is negligible in font space where glyph spans about 1000
pub(crate) const DIST_TOLERANCE: f32 = 0.1;

/// A node in a BVH (bounding volume hierarchy).
pub(crate) struct BvhNode {
    pub(crate) aabb: Aabb,
    pub(crate) content: BvhNodeContent,
}

/// Content of a BVH node, which either contains two childs, or is a leaf node pointing to
/// a contiguous slice of segments
pub(crate) enum BvhNodeContent {
    /// Contains two childrens: left node, which is implicitly stored one element to the right
    /// of the parent node, and a right node, which is stored explictly in `right_node`.
    Child { right_index: usize },
    /// A leaf node pointing to contiguous slice of segments, in the form of [from_index, to_index)
    /// (Note that to_index is exclusive).
    Leaf { from_index: usize, to_index: usize },
}

/// Build BVH for line segments, allowing fast lookup of closest line segment for each point.
///
/// # Parameters:
/// - `segs`: mutable slice of line segments. Segments will be reordered during BVH construction.
/// - `nodes`: where BVH nodes are written to. User is expected to retain a pre-allocated vec
///   and pass it in. Nodes are stored in depth-first order, where left_index = parent_index + 1
///   and right_node_index is stored in each node (see [`BvhNodeContent`]).
pub(crate) fn build_bvh(segs: &mut [Segment], nodes: &mut Vec<BvhNode>) {
    assert!(!segs.is_empty());

    const MAX_LEAF_SIZE: usize = 4; // Must be > 2
    const MAX_DEPTH: usize = 16;

    /// Recursive partition.
    fn bvh_node(
        nodes: &mut Vec<BvhNode>,
        segs: &mut [Segment],
        index_range: (usize, usize),
        depth: usize,
    ) {
        // segs can not be empty because we never split below MAX_LEAF_SIZE number of elements
        let aabb = calc_aabb(segs);
        let self_index = nodes.len();
        nodes.push(BvhNode {
            aabb,
            content: BvhNodeContent::Leaf {
                from_index: index_range.0,
                to_index: index_range.1,
            },
        });
        if index_range.1.saturating_sub(index_range.0) <= MAX_LEAF_SIZE || depth >= MAX_DEPTH {
            return;
        }

        let axis = if aabb.max.x - aabb.min.x > aabb.max.y - aabb.min.y {
            Axis::X
        } else {
            Axis::Y
        };
        // Segs must have more than MAX_LEAF_SIZE number of segments,
        // which satisfies partition_centroid's requirement.
        let split_at = partition_centroid(segs, index_range, axis);
        bvh_node(nodes, segs, (index_range.0, split_at), depth + 1);
        nodes[self_index].content = BvhNodeContent::Child {
            right_index: nodes.len(),
        };
        bvh_node(nodes, segs, (split_at, index_range.1), depth + 1);
    }

    nodes.clear();
    bvh_node(nodes, segs, (0, segs.len()), 0);
}

/// Given a slice of segments, find the centroid and partition the slice, where the left
/// side has coordinate smaller than the centroid, and the right side has coordinate larger than
/// the centroid.
///
/// In degenerate case where partitioning with centroid results in one empty side, splitting with
/// the median coordinate will be used as a fallback.
///
/// This means that the two partitions are guaranteed to never be empty.
///
/// # Panic
/// - If segments does not have at least 2 elements.
///
/// # Returns
/// The partition index p, where [0..p) is the left partition, and [p..) is the right partition.
fn partition_centroid(segs: &mut [Segment], index_range: (usize, usize), axis: Axis) -> usize {
    assert!(segs.len() >= 2);

    let centroid = segs.iter().map(|x| x.centroid_coord(axis)).sum::<f32>() / (segs.len() as f32);

    let mut i = index_range.0;
    let mut j = index_range.1 - 1;
    while i <= j {
        if segs[i].centroid_coord(axis) < centroid {
            i += 1;
        } else {
            segs.swap(i, j);
            if j == 0 {
                break;
            }
            j -= 1;
        }
    }

    // Handle degenerate split
    if i == index_range.0 || i == index_range.1 {
        let mid = index_range.0.midpoint(index_range.1);
        let middle_coord = if (index_range.1.saturating_sub(index_range.0)) % 2 == 0 {
            segs[mid - 1]
                .centroid_coord(axis)
                .midpoint(segs[mid].centroid_coord(axis))
        } else {
            segs[mid].centroid_coord(axis)
        };

        let mut i = index_range.0;
        let mut j = index_range.1 - 1;
        while i <= j {
            if segs[i].centroid_coord(axis) < middle_coord {
                i += 1;
            } else {
                segs.swap(i, j);
                if j == 0 {
                    break;
                }
                j -= 1;
            }
        }
        mid
    } else {
        i
    }
}

/// Calculate the AABB bounding box of some number of segments.
/// Panics if the passed in segments slice is empty.
fn calc_aabb(segs: &[Segment]) -> Aabb {
    // segs must not be empty
    let mut iter = segs.iter();
    let first_seg = iter.next().expect("segment slice can not be empty");

    let mut aabb = Aabb {
        min: Vec2 {
            x: first_seg.from.x.min(first_seg.to.x),
            y: first_seg.from.y.min(first_seg.to.y),
        },
        max: Vec2 {
            x: first_seg.from.x.max(first_seg.to.x),
            y: first_seg.from.y.max(first_seg.to.y),
        },
    };

    for seg in iter {
        aabb.min.x = aabb.min.x.min(f32::min(seg.from.x, seg.to.x));
        aabb.max.x = aabb.max.x.max(f32::max(seg.from.x, seg.to.x));
        aabb.min.y = aabb.min.y.min(f32::min(seg.from.y, seg.to.y));
        aabb.max.y = aabb.max.y.max(f32::max(seg.from.y, seg.to.y));
    }

    aabb
}

struct MsdfState<'a> {
    best_dist: [f32; 3],
    best_orthogonality: [f32; 3],
    best_seg: [usize; 3],
    segs: &'a [Segment],
    nodes: &'a [BvhNode],
    pos: Vec2,
    short_circuited: [bool; 3],
}

fn visit(
    s: &mut MsdfState<'_>,
    node_index: usize,
    mut visit_mask: [bool; 3],
    dist_to_node_aabb: f32,
) {
    let node = &s.nodes[node_index];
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
                visit(s, left_index, visit_mask, dist_to_left);
                visit(s, right_index, visit_mask, dist_to_right);
            } else {
                visit(s, right_index, visit_mask, dist_to_right);
                visit(s, left_index, visit_mask, dist_to_left);
            }
        }
        BvhNodeContent::Leaf {
            from_index,
            to_index,
        } => {
            let segs = &s.segs[*from_index..*to_index];
            for (offset, seg) in segs.iter().enumerate() {
                for col in 0..3 {
                    let dist = unsigned_dist_point_to_segment_sqr(s.pos, seg.from, seg.to);
                    let ortho = orthogonality(s.pos, seg.from, seg.to);
                    if seg.has_color(col) {
                        if dist == 0. {
                            s.best_dist[col] = dist;
                            s.best_seg[col] = *from_index + offset;
                            s.best_orthogonality[col] = ortho;
                            s.short_circuited[col] = true;
                        } else {
                            let diff = dist - s.best_dist[col];
                            let smaller = diff < -DIST_TOLERANCE;
                            let equal = diff.abs() < DIST_TOLERANCE;
                            let higher_ortho = ortho > s.best_orthogonality[col];
                            if smaller || (equal && higher_ortho) {
                                s.best_dist[col] = dist;
                                s.best_seg[col] = *from_index + offset;
                                s.best_orthogonality[col] = ortho;
                            }
                        }
                    }
                }
            }
        }
    }
}

/// Find the closest segment of each color channel with BVH.
///
/// When two segments have approximately equal distance to the point, the segment with higher [`orthogonality`]
/// are priotized, according to 2.4 of Chlumsky's paper
///
/// # Returns
/// - Tuple of smallest distance of each channels, and indices to the corresponding segments. If
/// the channel has no segment, then the index is None and distance is [`f32::INFINITY`]
pub(crate) fn bvh_find_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    nodes: &[BvhNode],
) -> ([f32; 3], [Option<usize>; 3]) {
    let mut state = MsdfState {
        best_dist: [f32::INFINITY; 3],
        best_orthogonality: [f32::MIN; 3],
        best_seg: [0; 3],
        segs,
        nodes,
        pos,
        short_circuited: [false; 3],
    };
    let dist_to_root_aabb = dist_point_to_aabb_sqr(state.pos, state.nodes[0].aabb);
    visit(&mut state, 0, [true; 3], dist_to_root_aabb);
    let best_seg =
        std::array::from_fn(|i| state.best_dist[i].is_finite().then_some(state.best_seg[i]));
    (state.best_dist, best_seg)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::math_segment::Segment;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn bvh_forms_hierarchy(segments in Segment::arbitrary_poly_multi(0.2, 1..30, 3..30)) {
            test_bvh_forms_hierarchy(segments)
        }
    }

    #[test]
    #[should_panic]
    fn bvh_no_element_panics() {
        test_bvh_forms_hierarchy(vec![])
    }

    fn test_bvh_forms_hierarchy(mut segments: Vec<Segment>) {
        let mut nodes = Vec::with_capacity(segments.len() * 2);
        build_bvh(&mut segments, &mut nodes);

        for (i, node) in nodes.iter().enumerate() {
            let aabb = node.aabb;
            match &node.content {
                BvhNodeContent::Child { right_index } => {
                    let left_index = i + 1;
                    let right_index = *right_index;
                    let left_aabb = &nodes[left_index].aabb;
                    let right_aabb = &nodes[right_index].aabb;

                    assert!(
                        aabb.contains(left_aabb),
                        "Parent bound at index {i} doesn't contain left child ({left_index}) bound"
                    );
                    assert!(
                        aabb.contains(right_aabb),
                        "Parent bound at index {i} doesn't contain right child ({right_index}) bound"
                    );
                }
                BvhNodeContent::Leaf {
                    from_index,
                    to_index,
                } => {
                    let segs = &segments[*from_index..*to_index];
                    for (j, seg) in segs.iter().enumerate() {
                        assert!(
                            aabb.contains(&Aabb::from_segment(*seg)),
                            "Bound at index {i} doesn't contain segment ({j})"
                        );
                    }
                }
            }
        }
    }

    fn arb_positions() -> impl Strategy<Value = glam::Vec2> {
        let pos_range = -100.0..=100.0f32;
        (pos_range.clone(), pos_range).prop_map(|(x, y)| glam::vec2(x, y))
    }

    proptest! {
        #[test]
        fn find_nearest_segment(segments in Segment::arbitrary_poly_multi(0.2, 1..30, 3..30), pos in arb_positions()) {
            test_find_nearest_segment(segments, pos)
        }
    }

    fn test_find_nearest_segment(mut segments: Vec<Segment>, pos: glam::Vec2) {
        let mut nodes = Vec::with_capacity(segments.len() * 2);
        build_bvh(&mut segments, &mut nodes);

        let (best_dist, best_seg) = bvh_find_closest_seg(pos, &segments, &nodes);
        for col in 0..3 {
            let closest_seg = best_seg[col].map(|seg| (seg, best_dist[col]));

            let actual_closest_seg = {
                let segs: &[Segment] = &segments;
                let mut min_seg = None;
                let mut min_dist = f32::INFINITY;
                let mut max_ortho = f32::MIN;
                for (i, seg) in segs.iter().enumerate() {
                    if !seg.has_color(col) {
                        continue;
                    }
                    let d = crate::math_segment::unsigned_dist_point_to_segment_sqr(
                        pos, seg.from, seg.to,
                    );
                    let ortho = crate::math_segment::orthogonality(pos, seg.from, seg.to);
                    let diff = d - min_dist;
                    let smaller = diff < -DIST_TOLERANCE;
                    let equal = diff.abs() < DIST_TOLERANCE;
                    let higher_ortho = ortho > max_ortho;
                    if smaller || (equal && higher_ortho) {
                        min_dist = d;
                        min_seg = Some(i);
                        max_ortho = ortho;
                    }
                }
                (min_dist, min_seg)
            };

            let closest_seg_index = closest_seg.map(|x| x.0);
            let actual_closest_seg_index = actual_closest_seg.1;
            let closest_seg_dist = closest_seg.map(|x| x.1);
            let actual_closest_seg_dist = actual_closest_seg
                .1
                .is_some()
                .then_some(actual_closest_seg.0);
            let valid = match (closest_seg_dist, actual_closest_seg_dist) {
                (Some(calc), Some(actual)) => (calc - actual).abs() < DIST_TOLERANCE,
                (x, y) => x == y,
            };
            if !valid {
                panic!(
                    "Actual closest edge is at {actual_closest_seg_index:?} (d = {actual_closest_seg_dist:?}), \
while calculation yield {closest_seg_index:?} (d = {closest_seg_dist:?})"
                );
            };
        }
    }
}
