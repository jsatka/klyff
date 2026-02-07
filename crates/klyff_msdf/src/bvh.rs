#![expect(dead_code)]

use super::math::{
    Aabb, Axis, Segment, dist_point_to_aabb_sqr, unsigned_dist_point_to_segment_sqr,
};
use glam::Vec2;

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
        seg_index_from: usize,
        depth: usize,
    ) {
        // segs can not be empty because we never split below MAX_LEAF_SIZE number of elements
        let aabb = calc_aabb(segs);
        let self_index = nodes.len();
        nodes.push(BvhNode {
            aabb,
            content: BvhNodeContent::Leaf {
                from_index: seg_index_from,
                to_index: seg_index_from + segs.len(),
            },
        });
        if segs.len() <= MAX_LEAF_SIZE || depth >= MAX_DEPTH {
            return;
        }

        let axis = if aabb.max.x - aabb.min.x > aabb.max.y - aabb.min.y {
            Axis::X
        } else {
            Axis::Y
        };
        // Segs must have more than MAX_LEAF_SIZE number of segments,
        // which satisfies partition_centroid's requirement.
        let split_at = partition_centroid(segs, axis);
        bvh_node(nodes, &mut segs[..split_at], seg_index_from, depth + 1);
        nodes[self_index].content = BvhNodeContent::Child {
            right_index: nodes.len(),
        };
        bvh_node(
            nodes,
            &mut segs[split_at..],
            seg_index_from + split_at,
            depth + 1,
        );
    }

    nodes.clear();
    bvh_node(nodes, segs, 0, 0);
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
fn partition_centroid(segs: &mut [Segment], axis: Axis) -> usize {
    assert!(segs.len() >= 2);

    let centroid = segs.iter().map(|x| x.centroid_coord(axis)).sum::<f32>() / (segs.len() as f32);

    let mut i = 0;
    let mut j = segs.len() - 1;
    while i <= j {
        if segs[i].centroid_coord(axis) < centroid {
            i += 1;
        } else {
            segs.swap(i, j);
            j -= 1;
        }
    }

    // Handle degenerate split
    if i == 0 || i == segs.len() {
        let mid = segs.len() / 2;
        // Notice, despite the name "select", this actually also partitions the slice.
        segs.select_nth_unstable_by(mid, |x, y| {
            x.centroid_coord(axis).total_cmp(&y.centroid_coord(axis))
        });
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
                let dist = unsigned_dist_point_to_segment_sqr(s.pos, seg.from, seg.to);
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

pub(crate) fn bvh_find_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    nodes: &[BvhNode],
) -> ([f32; 3], [Option<usize>; 3]) {
    let mut state = MsdfState {
        best_dist: [f32::INFINITY; 3],
        best_seg: [0; 3],
        segs,
        nodes,
        pos,
        short_circuited: [false; 3],
    };
    visit(&mut state, 0, [true; 3]);
    let best_seg =
        std::array::from_fn(|i| state.best_dist[i].is_finite().then_some(state.best_seg[i]));
    (state.best_dist, best_seg)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::math::Segment;
    use proptest::prelude::*;

    proptest! {
        #[test]
        fn bvh_forms_hierarchy(segments in Segment::arbitrary_vec(1..512)) {
            test_bvh_forms_hierarchy(segments)
        }
    }

    proptest! {
        #[test]
        fn bvh_single_element(segment in Segment::arbitrary()) {
            test_bvh_forms_hierarchy(vec![segment])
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
}
