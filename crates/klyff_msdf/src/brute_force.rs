use glam::Vec2;

use crate::math_segment::Segment;

/// Find the closest segment of each color channel.
///
/// When two segments have approximately equal distance to the point, the segment with higher [`orthogonality`]
/// are priotized, according to 2.4 of Chlumsky's paper
///
/// # Returns
/// - Tuple of smallest distance of each channels, and indices to the corresponding segments. If
/// the channel has no segment, then the index is None and distance is [`f32::INFINITY`]
pub(crate) fn brute_force_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    col: usize,
) -> (f32, Option<usize>) {
    let mut min_seg = None;
    let mut min_dist = f32::INFINITY;
    let mut max_ortho = f32::MIN;
    for (i, seg) in segs.iter().enumerate() {
        if !seg.color[col] {
            continue;
        }
        let d = crate::math_segment::unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        let ortho = crate::math_segment::orthogonality(pos, seg.from, seg.to);
        let less = d <= min_dist - 1e-6;
        let equal = (d - min_dist).abs() < 1e-6;
        if less || (equal && ortho > max_ortho) {
            min_dist = d;
            min_seg = Some(i);
            max_ortho = ortho;
        }
    }
    (min_dist, min_seg)
}
