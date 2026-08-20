//! MSDF calculation for a single position.

use crate::MtsdfEncoding;
use crate::math_curve::cross;
use crate::segment_soa::SegmentSoa;

use super::math_segment::{
    Segment, pseudo_signed_dist_point_to_segment, signed_dist_point_to_segment,
};

use glam::Vec2;

// Negligible in font space where glyphs span ~1000 units.
const DIST_TOLERANCE: f32 = 0.0001;

/// Find the closest segment of each color channel via brute-force scan over the SoA.
///
/// Tie-break uses orthogonality (Chlumsky section 2.4): segments with higher
/// `|cross(tangent_unit, (perp / |perp|))|` win ties.
fn find_closest_seg(pos: Vec2, soa: &SegmentSoa, segs: &[Segment]) -> [Option<usize>; 3] {
    let mut best_dist = [f32::INFINITY; 3];
    let mut best_ortho = [f32::MIN; 3];
    let mut best_seg = [0usize; 3];

    for (i, seg) in segs.iter().copied().enumerate().take(soa.len()) {
        let dist = signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to).abs();
        let ortho = orthogonality_from_soa(pos, soa, i);

        let cmask = soa.color_mask[i];
        for col in 0..3 {
            if (cmask >> col) & 1 == 0 {
                continue;
            }
            let diff = dist - best_dist[col];
            let smaller = diff < -DIST_TOLERANCE;
            let equal = diff.abs() < DIST_TOLERANCE;
            if smaller || (equal && ortho > best_ortho[col]) {
                best_dist[col] = dist;
                best_seg[col] = i;
                best_ortho[col] = ortho;
            }
        }
    }

    std::array::from_fn(|i| best_dist[i].is_finite().then_some(best_seg[i]))
}

/// Compute orthogonality for a specific segment using precomputed SoA scratch.
/// Matches `math_segment::orthogonality` semantics.
#[inline]
fn orthogonality_from_soa(pos: Vec2, soa: &SegmentSoa, i: usize) -> f32 {
    let from = soa.from[i];
    let tangent = soa.tangent[i];
    let inv_tsq = soa.inv_tangent_len_sq[i];
    let tangent_unit = soa.tangent_unit[i];

    let pf = pos - from;
    let t = (pf.dot(tangent) * inv_tsq).clamp(0.0, 1.0);
    let perp = pos - (from + tangent * t);
    let perp_len = perp.length();
    if perp_len <= 0.0 {
        return 0.0;
    }
    cross(tangent_unit, perp / perp_len).abs()
}

/// Calculate MSDF (Multi-channel SDF) of a point.
/// Based on Algorithm 7 of Chlumsky's thesis.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels.
pub(crate) fn compute_msdf(
    pos: Vec2,
    soa: &SegmentSoa,
    segs: &[Segment],
    units_per_em: f32,
    encoding: MtsdfEncoding,
) -> [f32; 3] {
    let best_seg = find_closest_seg(pos, soa, segs);
    let mut result = [0.; 3];
    for col in 0..3 {
        if let Some(seg) = best_seg[col] {
            let seg = &segs[seg];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
            result[col] = pseudo_dist;
        }
    }

    [
        norm_dist(result[0], units_per_em, encoding),
        norm_dist(result[1], units_per_em, encoding),
        norm_dist(result[2], units_per_em, encoding),
    ]
}

/// Calculate MTSDF (Multi-channel + true sdf) of a point.
///
/// # Returns
/// - Pseudo distance in R, G, B color channels, plus true distance in A color channel.
pub(crate) fn compute_mtsdf(
    pos: Vec2,
    soa: &SegmentSoa,
    segs: &[Segment],
    units_per_em: f32,
    encoding: MtsdfEncoding,
) -> [u8; 4] {
    let best_seg = find_closest_seg(pos, soa, segs);
    let mut result = [0.; 3];

    for col in 0..3 {
        if let Some(seg_index) = best_seg[col] {
            let seg = &segs[seg_index];
            let pseudo_dist = pseudo_signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
            result[col] = pseudo_dist;
        }
    }

    // Alpha is a true SDF: unlike the RGB selector, every outline segment is eligible.
    let mut closest_distance = f32::INFINITY;
    let mut winding = 0_i32;
    for seg in segs {
        let candidate = signed_dist_point_to_segment(pos, seg.from, seg.mid, seg.to);
        if candidate.abs() < closest_distance - DIST_TOLERANCE {
            closest_distance = candidate.abs();
        }

        // Bias the horizontal ray away from exact contour vertices so CPU/GPU interpolation
        // roundoff cannot leave an unmatched crossing across a long scanline.
        let ray_pos = Vec2::new(pos.x, pos.y + 0.001);
        let side = cross(seg.to - seg.from, ray_pos - seg.from);
        if seg.from.y <= ray_pos.y && seg.to.y > ray_pos.y && side > 0.0 {
            winding += 1;
        } else if seg.from.y > ray_pos.y && seg.to.y <= ray_pos.y && side < 0.0 {
            winding -= 1;
        }
    }
    if !closest_distance.is_finite() {
        closest_distance = 0.0;
    }
    closest_distance = if winding == 0 {
        -closest_distance
    } else {
        closest_distance
    };

    correct_sign_at_edge(&mut result, closest_distance);

    [
        (norm_dist(result[0], units_per_em, encoding) * 255.) as u8,
        (norm_dist(result[1], units_per_em, encoding) * 255.) as u8,
        (norm_dist(result[2], units_per_em, encoding) * 255.) as u8,
        (norm_dist(closest_distance, units_per_em, encoding) * 255.) as u8,
    ]
}

/// MTSDF alpha gives us an independent true-distance oracle. Correct RGB only when its median
/// crosses the outline on the wrong side; this preserves multi-channel corner detail while
/// preventing the classic false-edge artifact.
fn correct_sign_at_edge(rgb: &mut [f32; 3], true_distance: f32) {
    let median = rgb[0].min(rgb[1]).max(rgb[0].max(rgb[1]).min(rgb[2]));
    if (median < 0.0) != (true_distance < 0.0) {
        *rgb = [true_distance; 3];
    }
}

/// Returns the most common value out of the three.
/// In a MSDF, the median of the 3 channels at each pixel yields the pseudo distance field.
pub fn median(r: u8, g: u8, b: u8) -> u8 {
    u8::max(r.min(g), r.max(g).min(b))
}

#[inline]
fn norm_dist(dist: f32, units_per_em: f32, encoding: MtsdfEncoding) -> f32 {
    encoding.encode_font_units(dist, units_per_em)
}
