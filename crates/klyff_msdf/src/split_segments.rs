use glam::Vec2;

use crate::{
    Aabb,
    bvh::{BvhNode, BvhNodeContent},
    math_curve::{cross, is_corner},
    math_segment::{Segment, SegmentColor},
};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Split {
    seg1_index: usize,
    seg2_index: usize,
    pos: Vec2,
}

pub(crate) fn remove_intersecting_shapes(
    segments: &mut Vec<Segment>,
    nodes: &mut [BvhNode],
    splits: &mut Vec<Split>,
    to_recolor: &mut Vec<usize>,
) {
    splits.clear();
    to_recolor.clear();

    // collect intersections
    let mut i = 0;
    while i < segments.len() {
        let seg = segments[i];
        let aabb = Aabb::from_segment(seg);
        visit_bvh(nodes, 0, &|node_aabb| node_aabb.overlap(&aabb), &mut |j| {
            let s2 = segments[j];
            if let Some(at) = segment_intersection(seg.from, seg.to, s2.from, s2.to) {
                splits.push(Split {
                    seg1_index: i,
                    seg2_index: j,
                    pos: at,
                });
            }
        });
        i += 1;
    }

    // split segments at intersections
    for i in 0..splits.len() {
        let Split {
            seg1_index,
            seg2_index,
            pos,
        } = splits[i];
        for seg_index in [seg1_index, seg2_index] {
            let seg = segments[seg_index];
            let seg1 = Segment {
                to: pos,
                next: Some(seg_index + 1),
                ..seg
            };
            let seg2 = Segment {
                from: pos,
                prev: Some(seg_index),
                ..seg
            };
            segments.iter_mut().for_each(|x| {
                if let Some(next) = x.next.as_mut()
                    && *next > seg_index
                {
                    *next += 1;
                }
                // It's greater or equal here to move the pointer from seg1 to seg2 as well
                if let Some(prev) = x.prev.as_mut()
                    && *prev >= seg_index
                {
                    *prev += 1;
                }
            });
            segments[seg_index] = seg1;
            segments.insert(seg_index + 1, seg2);
            splits.iter_mut().for_each(|split| {
                if split.seg1_index > seg_index {
                    split.seg1_index += 1;
                }
                if split.seg2_index > seg_index {
                    split.seg2_index += 1;
                }
            });
            nodes.iter_mut().for_each(|node| {
                if let BvhNodeContent::Leaf {
                    from_index,
                    to_index,
                } = &mut node.content
                {
                    if *from_index > seg_index {
                        *from_index += 1;
                    }
                    if *to_index > seg_index {
                        *to_index += 1;
                    }
                }
            });
        }
    }

    // go through the split segments and discard invalid ones.
    for i in (0..splits.len()).rev() {
        let Split {
            seg1_index,
            seg2_index,
            ..
        } = splits[i];
        let seg1_1_valid = is_valid_segment(seg1_index, segments, nodes);
        let seg1_2_valid = is_valid_segment(seg1_index + 1, segments, nodes);
        let seg2_1_valid = is_valid_segment(seg2_index, segments, nodes);
        let seg2_2_valid = is_valid_segment(seg2_index + 1, segments, nodes);

        // rewire the edges
        fn find_seg_to(pos: Vec2, segments: &[Segment], index: usize) -> Option<usize> {
            if segments[index].to.distance_squared(pos)
                < segments[index + 1].to.distance_squared(pos)
            {
                Some(index)
            } else {
                Some(index + 1)
            }
        }
        fn find_seg_from(pos: Vec2, segments: &[Segment], index: usize) -> Option<usize> {
            if segments[index].from.distance_squared(pos)
                < segments[index + 1].from.distance_squared(pos)
            {
                Some(index)
            } else {
                Some(index + 1)
            }
        }
        if !seg1_1_valid {
            segments[seg1_index + 1].prev =
                find_seg_to(segments[seg1_index + 1].from, segments, seg2_index);
        }
        if !seg1_2_valid {
            segments[seg1_index].next =
                find_seg_from(segments[seg1_index].to, segments, seg2_index);
        }
        if !seg2_1_valid {
            segments[seg2_index + 1].prev =
                find_seg_to(segments[seg2_index + 1].from, segments, seg1_index);
        }
        if !seg2_2_valid {
            segments[seg2_index].next =
                find_seg_from(segments[seg2_index].to, segments, seg1_index);
        }

        if seg1_1_valid && !seg1_2_valid {
            to_recolor.push(seg1_index);
        } else if !seg1_1_valid && seg1_2_valid {
            to_recolor.push(seg1_index + 1);
        }
        if seg2_1_valid && !seg2_2_valid {
            to_recolor.push(seg2_index);
        } else if !seg2_1_valid && seg2_2_valid {
            to_recolor.push(seg2_index + 1);
        }

        let removal_order = if seg1_index > seg2_index {
            [
                (seg1_2_valid, seg1_index + 1),
                (seg1_1_valid, seg1_index),
                (seg2_2_valid, seg2_index + 1),
                (seg2_1_valid, seg2_index),
            ]
        } else {
            [
                (seg2_2_valid, seg2_index + 1),
                (seg2_1_valid, seg2_index),
                (seg1_2_valid, seg1_index + 1),
                (seg1_1_valid, seg1_index),
            ]
        };
        for (valid, index) in removal_order {
            if !valid {
                segments.remove(index);
                segments.iter_mut().for_each(|x| {
                    if let Some(next) = x.next.as_mut() {
                        if *next > index {
                            *next -= 1;
                        }
                        if *next == index {
                            x.next = None;
                        }
                    }
                    if let Some(prev) = x.prev.as_mut() {
                        if *prev > index {
                            *prev -= 1;
                        }
                        if *prev == index {
                            x.prev = None;
                        }
                    }
                });
                splits.iter_mut().for_each(|split| {
                    if split.seg1_index > index {
                        split.seg1_index -= 1;
                    }
                    if split.seg2_index > index {
                        split.seg2_index -= 1;
                    }
                });
                to_recolor.iter_mut().for_each(|x| {
                    if *x > index {
                        *x -= 1;
                    }
                });
                nodes.iter_mut().for_each(|node| {
                    if let BvhNodeContent::Leaf {
                        from_index,
                        to_index,
                    } = &mut node.content
                    {
                        if *from_index > index {
                            *from_index -= 1;
                        }
                        if *to_index > index {
                            *to_index -= 1;
                        }
                    }
                });
            }
        }
    }

    for i in to_recolor.iter() {
        recolor(*i, segments);
    }
}

fn recolor(index: usize, segments: &mut [Segment]) {
    // go around segments and cycle the colors
    // if color never changed, set it to white
    let mut i = index;
    let mut no_corner = false;

    loop {
        let seg = segments[i];
        if let Some(prev) = seg.prev {
            let prev_seg = segments[prev];
            let is_corner = is_corner(seg.to - seg.from, prev_seg.to - prev_seg.from);
            if is_corner {
                let (new_prev_color, new_color) = adjust_corner_color(prev_seg.color, seg.color);
                segments[prev].color = new_prev_color;
                segments[i].color = new_color;
                no_corner = true;
            } else {
                segments[i].color = prev_seg.color;
            }
        }
        if let Some(next) = seg.next {
            // suspicious
            i = next;
        }
        if i == index {
            break;
        }
    }

    if no_corner {
        let mut i = 0;
        loop {
            segments[i].color = SegmentColor::White;
            if let Some(next) = segments[i].next {
                i = next;
            }
            if i == index {
                break;
            }
        }
    }
}

fn adjust_corner_color(c1: SegmentColor, c2: SegmentColor) -> (SegmentColor, SegmentColor) {
    match c1 {
        SegmentColor::White | SegmentColor::BlueRed => {
            (SegmentColor::BlueRed, SegmentColor::RedGreen)
        }
        SegmentColor::RedGreen => (SegmentColor::RedGreen, SegmentColor::GreenBlue),
        SegmentColor::GreenBlue => (SegmentColor::GreenBlue, SegmentColor::RedGreen),
    }
}

pub(crate) fn segment_intersection(
    s1_from: Vec2,
    s1_to: Vec2,
    s2_from: Vec2,
    s2_to: Vec2,
) -> Option<Vec2> {
    const EPS: f32 = 1e-6;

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
        Some(p + r * t)
    } else {
        None
    }
}

fn is_valid_segment(segment_index: usize, segs: &[Segment], nodes: &[BvhNode]) -> bool {
    let segment = segs[segment_index];
    let midpoint = segment.from.midpoint(segment.to);
    let mut winding_num = 0.;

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
            let a = midpoint - seg.from;
            let b = midpoint - seg.to;
            if a.y * b.y < 0. {
                let r = a.x + (a.y * (b.x - a.x)) / (a.y - b.y);
                if r < 0. {
                    if a.y < 0. {
                        winding_num += 1.;
                    } else {
                        winding_num -= 1.;
                    }
                }
            } else if a.y == 0. && a.x > 0. {
                if b.y > 0. {
                    winding_num += 0.5;
                } else {
                    winding_num -= 0.5;
                }
            } else if b.y == 0. && b.x > 0. {
                if a.y < 0. {
                    winding_num += 0.5;
                } else {
                    winding_num -= 0.5;
                }
            }
        },
    );

    winding_num as i32 % 2 == 0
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
