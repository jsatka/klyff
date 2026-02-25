use glam::Vec2;

use crate::{bvh::BvhNode, math_segment::Segment, polygon_clipping::EPS};

pub(super) fn is_valid_segment(
    segment_index: usize,
    segs: &[Segment],
    bvh_end_at: usize,
    nodes: &[BvhNode],
) -> bool {
    let segment = segs[segment_index];
    let midpoint = segment.from.midpoint(segment.to);
    let mut winding_num = 0.;

    super::visit_bvh(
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
            winding_num += if (segment.from.y - segment.to.y).abs() < EPS {
                winding_contribution_y(midpoint, &seg)
            } else {
                winding_contribution_x(midpoint, &seg)
            };
        },
    );
    for i in bvh_end_at..segs.len() {
        if i == segment_index {
            continue;
        }
        let seg = &segs[i];
        winding_num += if (segment.from.y - segment.to.y).abs() < EPS {
            winding_contribution_y(midpoint, &seg)
        } else {
            winding_contribution_x(midpoint, &seg)
        };
    }

    let self_winding = if segment.from.y == segment.to.y {
        winding_contribution_y(midpoint - glam::vec2(0., 1.), &segment)
    } else {
        winding_contribution_x(midpoint - glam::vec2(1., 0.), &segment)
    };
    winding_num.signum() != (winding_num + self_winding).signum()
}

fn winding_contribution_x(p: Vec2, seg: &Segment) -> f32 {
    const EPS: f32 = 1e-6;
    let mut a = seg.from;
    let mut b = seg.to;

    if a.y > b.y {
        std::mem::swap(&mut a, &mut b);
    }
    if (a.y - b.y).abs() < EPS {
        return 0.;
    }

    if p.y < a.y - EPS || p.y > b.y + EPS {
        return 0.;
    }
    let mult = if p.y <= a.y + EPS || p.y >= b.y - EPS {
        0.5
    } else {
        1.
    };

    let t = (p.y - a.y) / (b.y - a.y);
    let x_intersect = a.x + t * (b.x - a.x);

    if x_intersect <= p.x {
        return 0.;
    }

    let cross = (seg.to - seg.from).perp_dot(p - seg.from);
    if cross > 0.0 { mult } else { -mult }
}

fn winding_contribution_y(p: Vec2, seg: &Segment) -> f32 {
    const EPS: f32 = 1e-6;
    let mut a = seg.from;
    let mut b = seg.to;

    if a.x > b.x {
        std::mem::swap(&mut a, &mut b);
    }
    if (a.x - b.x).abs() < EPS {
        return 0.;
    }

    if p.x < a.x - EPS || p.x > b.x + EPS {
        return 0.;
    }
    let mult = if p.x <= a.x + EPS || p.x >= b.x - EPS {
        0.5
    } else {
        1.
    };

    let t = (p.x - a.x) / (b.x - a.x);
    let y_intersect = a.y + t * (b.y - a.y);

    if y_intersect <= p.y {
        return 0.;
    }

    let cross = (seg.to - seg.from).perp_dot(p - seg.from);
    if cross > 0.0 { mult } else { -mult }
}
