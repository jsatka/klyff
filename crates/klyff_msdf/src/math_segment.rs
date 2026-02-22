#![allow(dead_code)] //why does expect produce warning here? there are dead code

//! Math utilities for line segments.
//!
//! Based on chapter 2 of chlumsky's thesis.

use super::math_curve::cross;
use glam::{Vec2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Segment {
    pub(crate) from: Vec2,
    pub(crate) to: Vec2,
    pub(crate) color: SegmentColor,
    pub(crate) next: Option<usize>,
    pub(crate) prev: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum SegmentColor {
    White,
    RedGreen,
    GreenBlue,
    BlueRed,
}

#[derive(Clone, Copy, PartialEq)]
pub enum SegmentValidity {
    Unknown,
    Valid,
    Invalid,
}

impl Segment {
    /// Coordinate of the center of this segment, along an axis.
    pub(crate) fn centroid_coord(&self, axis: Axis) -> f32 {
        (select(self.from, axis) + select(self.to, axis)) / 2.
    }
    pub(crate) fn has_color(&self, channel: usize) -> bool {
        match self.color {
            SegmentColor::White => true,
            SegmentColor::RedGreen => channel != 2,
            SegmentColor::GreenBlue => channel != 0,
            SegmentColor::BlueRed => channel != 1,
        }
    }
}

impl std::fmt::Debug for Segment {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fn disp(c: [bool; 3]) -> String {
            let x0 = if c[0] { 1 } else { 0 };
            let x1 = if c[1] { 1 } else { 0 };
            let x2 = if c[2] { 1 } else { 0 };
            format!("{x0}{x1}{x2}")
        }
        write!(
            f,
            "Segment({},{} - {},{})",
            self.from.x.floor(),
            self.from.y.floor(),
            self.to.x.floor(),
            self.to.y.floor(),
        )
    }
}

/// Select one component of a [`Vec2`].
pub(crate) fn select(v: Vec2, axis: Axis) -> f32 {
    match axis {
        Axis::X => v.x,
        Axis::Y => v.y,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Axis {
    X,
    Y,
}

/// A bounding box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn new(min_x: f32, min_y: f32, max_x: f32, max_y: f32) -> Self {
        Self {
            min: vec2(min_x, min_y),
            max: vec2(max_x, max_y),
        }
    }
    /// Creates from a line segment.
    pub(crate) fn from_segment(seg: Segment) -> Self {
        Self {
            min: vec2(seg.from.x.min(seg.to.x), seg.from.y.min(seg.to.y)),
            max: vec2(seg.from.x.max(seg.to.x), seg.from.y.max(seg.to.y)),
        }
    }

    /// Check if a bounding box is wholely contained inside this bounding box.
    pub fn contains(&self, other: &Self) -> bool {
        let xr = self.min.x..=self.max.x;
        let yr = self.min.y..=self.max.y;
        xr.contains(&other.min.x)
            && xr.contains(&other.max.x)
            && yr.contains(&other.min.y)
            && yr.contains(&other.max.y)
    }

    /// Check if a point belong to this bounding box.
    pub fn contains_pos(&self, pos: Vec2) -> bool {
        let xr = self.min.x..=self.max.x;
        let yr = self.min.y..=self.max.y;
        xr.contains(&pos.x) && yr.contains(&pos.y)
    }

    /// Corner with maximum x and minimum y component.
    pub fn maxx_miny(&self) -> Vec2 {
        vec2(self.max.x, self.min.y)
    }

    /// Corner with minimum x and maximum y component.
    pub fn minx_maxy(&self) -> Vec2 {
        vec2(self.min.x, self.max.y)
    }

    pub(crate) fn overlap(&self, aabb: &Aabb) -> bool {
        todo!()
    }
}

/// True signed distance from a point to a segment.
///
/// Chlumsky's thesis, Formula 2.41
pub(crate) fn signed_dist_point_to_segment(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    if tangent.length_squared() <= 1e-6 {
        let perpendicular = pos - from.midpoint(to);
        return cross(tangent, perpendicular).signum() * (pos - from).length_squared();
    }
    // Can NOT use clamped t for sign calculation here, since the cross product might flip sign
    // when the point is outside the [0, 1] range.
    let t = (pos - from).dot(tangent) / tangent.length_squared();
    let t_clamp = t.clamp(0., 1.);
    let projected = from + (to - from) * t;
    let projected_clamp = from + (to - from) * t_clamp;
    let perpendicular = projected - pos;
    let shortest = projected_clamp - pos;
    cross(tangent, perpendicular).signum() * shortest.length()
}

/// Orthogonality measure from a point to a segment.
///
/// Used to disambiguate between segments with the same distance to a point.
/// See Chlumsky's thesis, Formula 2.43
pub(crate) fn orthogonality(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    let t = (pos - from).dot(tangent) / tangent.length_squared();
    let t_clamp = t.clamp(0., 1.);
    let projected = from + (to - from) * t_clamp;
    cross(tangent.normalize(), (pos - projected).normalize()).abs()
}

/// Unsigned, true distance from a point to a line segment, squared.
pub(crate) fn unsigned_dist_point_to_segment_sqr(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    if tangent.length_squared() <= 1e-6 {
        return (pos - from).length_squared();
    }
    let t = (pos - from).dot(tangent) / tangent.length_squared();
    let t = t.clamp(0., 1.);
    let projected = from + (to - from) * t;
    let shortest = projected - pos;
    shortest.length_squared()
}

/// Signed pseudo distance from a point to a line segment.
///
/// This distance is only meaningful if taken to the closest line segment.
/// See Chlumsky's thesis, Formula 2.28 and section 2.4
pub(crate) fn pseudo_signed_dist_point_to_segment(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    if tangent.length_squared() <= 1e-6 {
        let perpendicular = pos - from.midpoint(to);
        return cross(tangent, perpendicular).signum() * (pos - from).length_squared();
    }
    let t = (pos - from).dot(tangent) / tangent.length_squared();
    let projected = from + (to - from) * t;
    let perpendicular = projected - pos;
    cross(tangent, perpendicular).signum() * perpendicular.length()
}

pub(crate) fn distance_point_to_line(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let v1 = to - from;
    let v2 = pos - from;
    let perp_dot = (v1.perp_dot(v2)).abs();
    perp_dot / v1.length()
}

/// Unsigned distance from a point to an AABB, squared.
pub(crate) fn dist_point_to_aabb_sqr(pos: Vec2, aabb: Aabb) -> f32 {
    // See RafiRome's answer:
    // https://stackoverflow.com/questions/5254838/calculating-distance-between-a-point-and-a-rectangular-box-nearest-point
    let dx = (aabb.min.x - pos.x).max(0.).max(pos.x - aabb.max.x);
    let dy = (aabb.min.y - pos.y).max(0.).max(pos.y - aabb.max.y);
    dx * dx + dy * dy
}

/// Calculate the AABB bounding box of some number of segments.
pub(crate) fn bound_of_segments(segs: &[Segment]) -> Aabb {
    let mut iter = segs.iter();
    let Some(first_seg) = iter.next() else {
        return Aabb {
            min: Vec2::ZERO,
            max: Vec2::ZERO,
        };
    };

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

#[cfg(test)]
use proptest::prelude::*;
#[cfg(test)]
impl Segment {
    pub(crate) fn arbitrary() -> impl Strategy<Value = Segment> {
        let coord_range = -100.0..=100.0f32;
        let length_range = -10.0..=10.0f32;
        (
            coord_range.clone(),
            coord_range,
            length_range.clone(),
            length_range,
            0usize..3usize,
        )
            .prop_map(|(x, y, dx, dy, disabled_color)| Segment {
                from: glam::vec2(x, y),
                to: glam::vec2(x + dx, y + dy),
                color: match disabled_color {
                    0 => SegmentColor::White,
                    1 => SegmentColor::RedGreen,
                    2 => SegmentColor::GreenBlue,
                    3 => SegmentColor::BlueRed,
                    _ => unreachable!(),
                },
                next: None,
                prev: None,
            })
    }

    pub(crate) fn arbitrary_vec(
        size_range: std::ops::Range<usize>,
    ) -> impl Strategy<Value = Vec<Self>> {
        proptest::collection::vec(Self::arbitrary(), size_range)
    }
}
