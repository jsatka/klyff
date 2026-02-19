//! Process incoming outline segments.

use super::math_segment::{Aabb, Segment};
use glam::{Vec2, vec2};

/// State for processing glyph's outline segment.
///
/// This can process incoming glyph segment by splitting quadratic and cubic bezier into flat lines,
/// and also tag each segment with at least two R, G or B color (according to Chlumsky's algorithm).
///
/// It is necessary to store collected segments in a Vec. This type does not allocate the vec
/// directly, but instead accepts an exclusive reference to the Vec, so the vec can be reused between
/// different glyphs.
pub struct SegmentCollector<'a> {
    len_per_pixel: f32,
    segs: &'a mut Vec<Segment>,
    current_subpath_start: Vec2,
    current_subpath_edge_count: usize,
    current_pos: Vec2,
    start_seg_at_index: usize,
    last_vector_end: Vec2,
    color: [bool; 3],
    check_teardrop_state: CheckTeardropState,
    bound: Option<Aabb>,
}

pub struct SegmentCollectionResult {
    pub(crate) num_segments_collected: usize,
    pub(crate) bound: Option<Aabb>,
}

#[derive(Clone, Copy)]
enum CheckTeardropState {
    MightTeardrop { start_vector: Vec2 },
    NotTeardrop,
    NotStarted,
}

impl<'a> SegmentCollector<'a> {
    /// Construct a new segment collector.
    ///
    /// # Parameters
    /// - `store_segment_to`: the Vec to store the segments into. User of the API is responsible
    ///   for allocating the Vec as needed. This vec will be immediately cleared in this method.
    pub fn new(store_segment_to: &'a mut Vec<Segment>, len_per_pixel: f32) -> Self {
        store_segment_to.clear();
        Self {
            segs: store_segment_to,
            current_subpath_start: Vec2::default(),
            current_subpath_edge_count: 0,
            start_seg_at_index: 0,
            current_pos: Vec2::default(),
            last_vector_end: Vec2::default(),
            color: [true, false, true],
            check_teardrop_state: CheckTeardropState::NotStarted,
            bound: None,
            len_per_pixel,
        }
    }

    /// Emit a command to begin a new subpath at (x, y).
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.current_subpath_start = vec2(x, y);
        self.check_teardrop_state = CheckTeardropState::NotStarted;
        self.current_subpath_edge_count = 0;
        self.start_seg_at_index = self.segs.len();
        self.color = [true, false, true];
    }

    /// Emit a line segment from the current point to (x, y).
    pub fn line_to(&mut self, x: f32, y: f32) {
        let pos = vec2(x, y);
        let vector = pos - self.current_pos;
        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector,
            };
        }
        if super::math_curve::is_corner(self.last_vector_end, vector) {
            cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.segs.push(Segment {
            from: self.current_pos,
            to: pos,
            color: self.color,
        });
        self.current_pos = pos;
        self.last_vector_end = vector;
        self.current_subpath_edge_count += 1;
    }

    /// Emit a quadratic bezier segment from the current point with a control
    /// point at (cx0, cy0) and ending at (x, y).
    pub fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let p0 = self.current_pos;
        let p1 = vec2(cx0, cy0);
        let p2 = vec2(x, y);

        let vector_at_start = (p1 - p0).normalize();
        let vector_at_end = (p2 - p1).normalize();
        if super::math_curve::is_corner(self.last_vector_end, vector_at_start) {
            cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.last_vector_end = vector_at_end;

        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector_at_start,
            };
        }

        if super::math_curve::are_very_close_points(p0, p2) {
            let mid = p0.midpoint(p2);

            self.segs.push(Segment {
                from: p0,
                to: mid,
                color: self.color,
            });
            // This is definitely a corner
            cycle_color(&mut self.color);
            self.segs.push(Segment {
                from: mid,
                to: p2,
                color: self.color,
            });
        } else {
            super::math_curve::flatten_quad(
                [p0, p1, p2],
                self.len_per_pixel,
                &mut self.segs,
                &|from: Vec2, to: Vec2| Segment {
                    from,
                    to,
                    color: self.color,
                },
            );
        }

        self.current_pos = p2;
        self.current_subpath_edge_count += 1;
    }

    /// Emit a cubic bezier segment from the current point with control
    /// points at (cx0, cy0) and (cx1, cy1) and ending at (x, y).
    pub fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        let p0 = self.current_pos;
        let p1 = vec2(cx0, cy0);
        let p2 = vec2(cx1, cy1);
        let p3 = vec2(x, y);

        let vector_at_start = (p1 - p0).normalize();
        let vector_at_end = (p3 - p2).normalize();
        if super::math_curve::is_corner(self.last_vector_end, vector_at_start) {
            cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.last_vector_end = vector_at_end;

        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector_at_start,
            };
        }

        if super::math_curve::are_very_close_points(p0, p3) {
            let (p11, p21, pm, p12, p22) = super::math_curve::split_cube(p0, p1, p2, p3);
            super::math_curve::flatten_cube(
                [p0, p11, p21, pm],
                self.len_per_pixel,
                &mut self.segs,
                &|from: Vec2, to: Vec2| Segment {
                    from,
                    to,
                    color: self.color,
                },
            );
            if super::math_curve::is_corner(vector_at_end, vector_at_start) {
                cycle_color(&mut self.color);
                self.check_teardrop_state = CheckTeardropState::NotTeardrop;
            }
            super::math_curve::flatten_cube(
                [pm, p12, p22, p3],
                self.len_per_pixel,
                &mut self.segs,
                &|from: Vec2, to: Vec2| Segment {
                    from,
                    to,
                    color: self.color,
                },
            );
        } else {
            super::math_curve::flatten_cube(
                [p0, p1, p2, p3],
                self.len_per_pixel,
                &mut self.segs,
                &|from: Vec2, to: Vec2| Segment {
                    from,
                    to,
                    color: self.color,
                },
            );
        }

        self.current_pos = p3;
        self.current_subpath_edge_count += 1;
    }

    /// Emit a command to close the current subpath.
    pub fn close(&mut self) {
        let p = self.current_subpath_start;
        if !super::math_curve::are_very_close_points(self.current_pos, p) {
            self.line_to(p.x, p.y);
        }
        self.last_vector_end = p - self.current_pos;
        self.current_pos = p;

        if let CheckTeardropState::MightTeardrop { start_vector } = self.check_teardrop_state {
            if super::math_curve::is_corner(self.last_vector_end, start_vector) {
                cycle_color(&mut self.color);
                let midindex = self.segs.len().midpoint(self.start_seg_at_index) / 2;
                for seg in &mut self.segs[midindex..] {
                    seg.color = self.color;
                }
                self.current_subpath_edge_count += 1;
            }
        }

        if self.current_subpath_edge_count == 0 {
            for seg in &mut self.segs[self.start_seg_at_index..] {
                seg.color = [true, true, true];
            }
        }
    }

    pub fn finish(self) -> SegmentCollectionResult {
        SegmentCollectionResult {
            bound: self.bound,
            num_segments_collected: self.segs.len(),
        }
    }
}

#[cfg(test)]
mod test {
    // test that we're actually assigning the colors correctly
}

// Algorithm 6, Chlumsky's paper
fn cycle_color(color: &mut [bool; 3]) {
    *color = match color {
        [true, true, false] => [false, true, true],
        _ => [true, true, false],
    }
}
