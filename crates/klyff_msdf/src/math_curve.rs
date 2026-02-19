//! Math utilities.
//!
//! Based on chapter 2 of chlumsky's thesis.

use crate::math_segment::distance_point_to_line;
use glam::Vec2;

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

// Sin 175deg
const CORNER_THRESHOLD: f32 = 0.0871557;
pub fn is_corner(v1: Vec2, v2: Vec2) -> bool {
    v1.dot(v2) > 0. && cross(v1.normalize(), v2.normalize()) <= CORNER_THRESHOLD
}

pub fn are_very_close_points(a: Vec2, b: Vec2) -> bool {
    a.distance_squared(b) <= 1e-6
}

/// Flattening a quadratic bezier by recursively subdividing with de casteljau.
pub fn flatten_quad<T>(
    p: [Vec2; 3],
    pixel_len: f32,
    segs: &mut Vec<T>,
    to_seg: &impl Fn(Vec2, Vec2) -> T,
) {
    let [p0, p1, p2] = p;
    let p01 = p0.midpoint(p1);
    let p12 = p1.midpoint(p2);
    let mid = p01.midpoint(p12);
    if !flat_enough_quad(p0, p01, mid, pixel_len) {
        flatten_quad([p0, p01, mid], pixel_len, segs, &to_seg);
    } else {
        segs.push(to_seg(p0, mid));
    }
    if !flat_enough_quad(mid, p12, p2, pixel_len) {
        flatten_quad([mid, p12, p2], pixel_len, segs, &to_seg);
    } else {
        segs.push(to_seg(mid, p2));
    }
}

/// Flattening a cubic bezier by recursively subdividing with de casteljau.
pub fn flatten_cube<T>(
    p: [Vec2; 4],
    pixel_len: f32,
    segs: &mut Vec<T>,
    to_seg: &impl Fn(Vec2, Vec2) -> T,
) {
    let [p0, p1, p2, p3] = p;
    let (p01, p012, mid, p123, p23) = split_cube(p0, p1, p2, p3);

    if !flat_enough_cube(p0, p01, p012, mid, pixel_len) {
        flatten_cube([p0, p01, p012, mid], pixel_len, segs, &to_seg);
    } else {
        segs.push(to_seg(p0, mid));
    }

    if !flat_enough_cube(mid, p123, p23, p3, pixel_len) {
        flatten_cube([mid, p123, p23, p3], pixel_len, segs, &to_seg);
    } else {
        segs.push(to_seg(mid, p3));
    }
}

fn flat_enough_quad(p0: Vec2, p1: Vec2, p2: Vec2, pixel_len: f32) -> bool {
    let d = p0 - p1 * 2.0 + p2;
    let error = d.length_squared() / 16.0;
    error <= (pixel_len * pixel_len)
}

fn flat_enough_cube(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, pixel_len: f32) -> bool {
    let d1 = distance_point_to_line(p1, p0, p3);
    let d2 = distance_point_to_line(p2, p0, p3);
    d1.max(d2) <= pixel_len
}

pub fn split_cube(p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2) -> (Vec2, Vec2, Vec2, Vec2, Vec2) {
    let p01 = p0.midpoint(p1);
    let p12 = p1.midpoint(p2);
    let p23 = p2.midpoint(p3);
    let p012 = p01.midpoint(p12);
    let p123 = p12.midpoint(p23);
    let mid = p012.midpoint(p123);
    (p01, p012, mid, p123, p23)
}

pub(crate) fn cross(v1: Vec2, v2: Vec2) -> f32 {
    v1.x * v2.y - v1.y * v2.x
}
