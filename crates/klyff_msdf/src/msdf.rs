//! MSDF calculation for a single position.

use crate::math_segment::{orthogonality, unsigned_dist_point_to_segment_sqr};

use super::math_segment::{
    Segment, pseudo_signed_dist_point_to_segment, signed_dist_point_to_segment,
};

use glam::Vec2;

// Negligible in font space where glyphs span ~1000 units.
const DIST_TOLERANCE: f32 = 0.1;

/// Find the closest segment of each color channel via brute-force scan.
///
/// When two segments have approximately equal distance to the point, the segment with higher
/// [`orthogonality`] is prioritized, per section 2.4 of Chlumsky's paper.
///
/// # Returns
/// Per-channel `(squared distance, segment index)`. Index is `None` when no segment matches
/// the channel.
fn find_closest_seg(pos: Vec2, segs: &[Segment]) -> ([f32; 3], [Option<usize>; 3]) {
    let mut best_dist = [f32::INFINITY; 3];
    let mut best_orthogonality = [f32::MIN; 3];
    let mut best_seg = [0usize; 3];

    for (i, seg) in segs.iter().enumerate() {
        let dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        let ortho = orthogonality(pos, seg.from, seg.to);
        for col in 0..3 {
            if !seg.has_color(col) {
                continue;
            }
            let diff = dist - best_dist[col];
            let smaller = diff < -DIST_TOLERANCE;
            let equal = diff.abs() < DIST_TOLERANCE;
            let higher_ortho = ortho > best_orthogonality[col];
            if smaller || (equal && higher_ortho) {
                best_dist[col] = dist;
                best_seg[col] = i;
                best_orthogonality[col] = ortho;
            }
        }
    }

    let out_seg = std::array::from_fn(|i| best_dist[i].is_finite().then_some(best_seg[i]));
    (best_dist, out_seg)
}

/// Calculate MSDF (Multi-channel SDF) of a point.
/// Based on Algorithm 7 of Chlumsky's thesis.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels.
pub(crate) fn compute_msdf(pos: Vec2, segs: &[Segment], em_size: f32) -> [f32; 3] {
    let (_, best_seg) = find_closest_seg(pos, segs);
    let mut result = [0.; 3];
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
            result[col] = pseudo_dist;
        }
    }

    [
        norm_dist(result[0], em_size),
        norm_dist(result[1], em_size),
        norm_dist(result[2], em_size),
    ]
}

/// Calculate MTSDF (Multi-channel + true sdf) of a point.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels, plus true distance in A color channel.
pub(crate) fn compute_mtsdf(pos: Vec2, segs: &[Segment], em_size: f32) -> [u8; 4] {
    let (_, best_seg) = find_closest_seg(pos, segs);
    let mut result = [0.; 3];
    let mut closest_segment = 0;
    let mut closest_distance = f32::INFINITY;
    let mut max_ortho = 0.;

    for col in 0..3 {
        if let Some(seg_index) = best_seg[col] {
            let seg = &segs[seg_index];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
            result[col] = pseudo_dist;

            let true_dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
            let true_ortho = orthogonality(pos, seg.from, seg.to);
            let diff = true_dist - closest_distance;
            let smaller = diff <= -1.;
            let equal = diff.abs() < 1.;
            if smaller || (equal && true_ortho > max_ortho) {
                closest_distance = true_dist;
                closest_segment = seg_index;
                max_ortho = true_ortho
            }
        }
    }

    if closest_distance.is_finite() {
        let seg = segs[closest_segment];
        closest_distance = signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
    } else {
        closest_distance = 0.;
    }

    [
        (norm_dist(result[0], em_size) * 255.) as u8,
        (norm_dist(result[1], em_size) * 255.) as u8,
        (norm_dist(result[2], em_size) * 255.) as u8,
        (norm_dist(closest_distance, em_size) * 255.) as u8,
    ]
}

/// Correct collisions that cause visual artifacts (Chlumsky's paper, chapter 4.4.3).
///
/// # Parameters
/// - `colors`: The color buffer, flattened, indexed by (width * height + column) * stride + color component.
/// - `width`: width of the buffer.
/// - `height`: height of the buffer.
/// - `stride`: number of bytes of one color. 3 for msdf and 4 for mtsdf.
pub(crate) fn collision_correct(colors: &mut [u8], width: usize, height: usize, stride: usize) {
    const SHARP_JUMP_THRESHOLD: u8 = 64;
    fn sharp_jump(a: u8, b: u8) -> u8 {
        let min = a.min(b);
        let max = a.max(b);
        let is_sharp = (max - min) > SHARP_JUMP_THRESHOLD;
        if is_sharp { 1 } else { 0 }
    }

    #[inline]
    fn process_x(colors: &mut [u8], width: usize, stride: usize, x: usize, y: usize) {
        let this = (y * width + x) * stride;
        let offsetx = (y * width + x + 1) * stride;
        let sharp_jump_count_x = sharp_jump(colors[this], colors[offsetx])
            + sharp_jump(colors[this + 1], colors[offsetx + 1])
            + sharp_jump(colors[this + 2], colors[offsetx + 2]);
        if sharp_jump_count_x >= 1 {
            let median = median(colors[this], colors[this + 1], colors[this + 2]);
            colors[this] = median;
            colors[this + 1] = median;
            colors[this + 2] = median;
        }
    }
    #[inline]
    fn process_y(colors: &mut [u8], width: usize, stride: usize, x: usize, y: usize) {
        let this = (y * width + x) * stride;
        let offsety = ((y + 1) * width + x) * stride;
        let sharp_jump_count_y = sharp_jump(colors[this], colors[offsety])
            + sharp_jump(colors[this + 1], colors[offsety + 1])
            + sharp_jump(colors[this + 2], colors[offsety + 2]);
        if sharp_jump_count_y >= 1 {
            let median = median(colors[this], colors[this + 1], colors[this + 2]);
            colors[this] = median;
            colors[this + 1] = median;
            colors[this + 2] = median;
        }
    }

    for y in 0..(height - 1) {
        for x in 0..(width - 1) {
            process_x(colors, width, stride, x, y);
            process_y(colors, width, stride, x, y);
        }
    }
    for y in 0..(height - 1) {
        let x = width - 1;
        process_y(colors, width, stride, x, y);
    }
    for x in 0..(width - 1) {
        let y = height - 1;
        process_x(colors, width, stride, x, y);
    }
}

/// Returns the most common value out of the three.
/// In a MSDF, the median of the 3 channels at each pixel yields the pseudo distance field.
pub fn median(r: u8, g: u8, b: u8) -> u8 {
    u8::max(r.min(g), r.max(g).min(b))
}

#[inline]
fn norm_dist(dist: f32, em_size: f32) -> f32 {
    (dist / (em_size * 0.25) + 0.5).clamp(0., 1.)
}
