//! Math utilities.
//!
//! Based on chapter 2 of chlumsky's thesis.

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
