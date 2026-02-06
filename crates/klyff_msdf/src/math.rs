//! Math calculation
//! Based on chapter 2 of chlumsky's thesis

use glam::{Vec2, vec2};

pub fn line(t: f32, p0: Vec2, p1: Vec2) -> Vec2 {
    p0 + t * (p1 - p0)
}

pub fn quad_bezier(t: f32, p0: Vec2, p1: Vec2, p2: Vec2) -> Vec2 {
    p0 + 2. * t * (p1 - p0) + t * t * (p2 - 2. * p1 + p0)
}

pub fn cube_bezier(t: f32, p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> Vec2 {
    p0 + 3. * t * (p1 - p0)
        + 3. * t * t * (p2 - 2. * p1 + p0)
        + t * t * t * (p3 - 3. * p2 + 3. * p1 - p0)
}

pub fn is_corner(v1: Vec2, v2: Vec2) -> bool {
    todo!()
}

pub fn cycle_color(color: &mut [bool; 3]) {
    todo!()
}

pub fn are_very_close_points(p0: Vec2, p2: Vec2) -> bool {
    todo!()
}

pub fn flatten_quad<T>(
    p0: Vec2,
    p1: Vec2,
    p2: Vec2,
    edges: &mut [T],
    color: impl Fn(Vec2, Vec2) -> T,
) {
    todo!()
}

pub fn flatten_cube<T>(
    p0: Vec2,
    p1: Vec2,
    p2: Vec2,
    p3: Vec2,
    edges: &mut [T],
    color: impl Fn(Vec2, Vec2) -> T,
) {
    todo!()
}

pub fn split_cube(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> (Vec2, Vec2, Vec2, Vec2, Vec2) {
    todo!()
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Segment {
    pub from: Vec2,
    pub to: Vec2,
    pub color: [bool; 3],
}

impl Segment {
    pub fn centroid_coord(&self, axis: Axis) -> f32 {
        (select(self.from, axis) + select(self.to, axis)) / 2.
    }
}

pub fn select(v: Vec2, axis: Axis) -> f32 {
    match axis {
        Axis::X => v.x,
        Axis::Y => v.y,
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Axis {
    X,
    Y,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Aabb {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb {
    pub fn from_segment(seg: Segment) -> Self {
        Self {
            min: vec2(seg.from.x.min(seg.to.x), seg.from.y.min(seg.to.y)),
            max: vec2(seg.from.x.max(seg.to.x), seg.from.y.max(seg.to.y)),
        }
    }
    pub fn contains(&self, other: &Self) -> bool {
        let xr = self.min.x..=self.max.x;
        let yr = self.min.y..=self.max.y;
        xr.contains(&other.min.x)
            && xr.contains(&other.max.x)
            && yr.contains(&other.min.y)
            && yr.contains(&other.max.y)
    }
}

pub fn dist_point_to_aabb_sqr(pos: Vec2, aabb: Aabb) -> f32 {
    let dx = (aabb.min.x - pos.x).max(0.).max(pos.x - aabb.max.x);
    let dy = (aabb.min.y - pos.y).max(0.).max(pos.y - aabb.max.y);
    dx * dx + dy * dy
}

// Chlumsky's thesis, Formula 2.41 except it's length squared
pub fn signed_dist_point_to_segment_sqr(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    if tangent.length_squared() <= 1e-6 {
        return (pos - from).length_squared();
    }
    let t = ((pos - from).dot(tangent) / tangent.length_squared()).clamp(0., 1.);
    let projected = from + (to - from) * t;
    let perpendicular = projected - pos;
    cross(tangent, perpendicular).signum() * perpendicular.length_squared()
}

// Chlumsky's thesis, Formula 2.28
pub fn pseudo_signed_dist_point_to_segment(pos: Vec2, from: Vec2, to: Vec2) -> f32 {
    let tangent = to - from;
    if tangent.length_squared() <= 1e-6 {
        return (pos - from).length();
    }
    let t = (pos - from).dot(tangent) / tangent.length_squared();
    let projected = from + (to - from) * t;
    let perpendicular = projected - pos;
    cross(tangent, perpendicular).signum() * perpendicular.length()
}

fn cross(v1: Vec2, v2: Vec2) -> f32 {
    v1.x * v2.y - v1.y + v2.x
}

#[cfg(test)]
use proptest::prelude::*;

#[cfg(test)]
impl Segment {
    pub fn arbitrary() -> impl Strategy<Value = Segment> {
        let coord_range = -100.0..=100.0f32;
        let length_range = -10.0..=10.0f32;
        (
            coord_range.clone(),
            coord_range,
            length_range.clone(),
            length_range,
            0usize..8usize,
        )
            .prop_map(|(x, y, dx, dy, color)| Segment {
                from: glam::vec2(x, y),
                to: glam::vec2(x + dx, y + dy),
                color: std::array::from_fn(|i| (color >> i) % 2 == 1),
            })
    }

    pub fn arbitrary_vec(size_range: std::ops::Range<usize>) -> impl Strategy<Value = Vec<Self>> {
        proptest::collection::vec(Self::arbitrary(), size_range)
    }
}

#[cfg(test)]
mod test {
    // generate random segments and calc BVH of it
    // test that it doesn't crash, and aabb of parent contains aabb of child
}
