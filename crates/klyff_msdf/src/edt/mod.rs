use crate::{Aabb, AtlasRegionSize, math_segment::Segment};

#[derive(Default)]
pub(crate) struct EdtState {
    grid: Vec<i64>,
    seed: Vec<usize>,
    /// Per-cell linked list of every segment whose Bresenham rasterization touched the
    /// cell. `raw_head[cell]` is the first node index (`-1` for empty); each node stores
    /// its segment index in `raw_segs` and the next node in `raw_next`. Walking the list
    /// yields every segment rasterized through the cell.
    /// The propagated `seed` field only keeps a single EDT-winner per cell; this list
    /// preserves every rasterized segment so the per-pixel candidate scan can find
    /// segments that lost the EDT race but are still continuous-space candidates.
    raw_head: Vec<i32>,
    raw_next: Vec<i32>,
    raw_segs: Vec<usize>,
    width: usize,
    height: usize,
    t: Vec<i64>,
    s: Vec<i64>,
}

impl EdtState {
    pub fn new() -> Self {
        Self {
            grid: vec![],
            seed: vec![],
            raw_head: vec![],
            raw_next: vec![],
            raw_segs: vec![],
            width: 0,
            height: 0,
            t: vec![],
            s: vec![],
        }
    }

    fn bresenham_line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, write: usize) {
        let dx = (x1 - x0).abs();
        let dy = (y1 - y0).abs();
        let sx = if x0 < x1 { 1 } else { -1 };
        let sy = if y0 < y1 { 1 } else { -1 };

        let mut x = x0;
        let mut y = y0;
        let mut err = dx - dy;

        loop {
            let cell = self.width * y as usize + x as usize;
            self.seed[cell] = write;
            // Append to the per-cell raw rasterization list (skip if this segment is
            // already the most recently appended at this cell, which happens at the joint
            // between the from->mid and mid->to halves).
            let new_idx = self.raw_segs.len() as i32;
            let head = self.raw_head[cell];
            if head < 0 || self.raw_segs[head as usize] != write {
                self.raw_segs.push(write);
                self.raw_next.push(head);
                self.raw_head[cell] = new_idx;
            }
            if x == x1 && y == y1 {
                break;
            }

            let e2 = 2 * err;

            if e2 > -dy {
                err -= dy;
                x += sx;
            }

            if e2 < dx {
                err += dx;
                y += sy;
            }
        }
    }

    // Meijster distance algorithm
    // https://fab.cba.mit.edu/classes/S62.12/docs/Meijster_distance.pdf
    ///
    /// Only segments whose color mask includes `channel` (0=R, 1=G, 2=B) are seeded.
    /// Run once per channel to support MSDF's per-channel closest-segment lookup.
    pub fn process(
        &mut self,
        segments: &[Segment],
        channel: usize,
        bound: &Aabb,
        size: AtlasRegionSize,
    ) {
        self.width = size.total_width();
        self.height = size.total_height();
        self.grid.clear();
        self.seed.clear();
        self.raw_head.clear();
        self.raw_next.clear();
        self.raw_segs.clear();
        self.grid.resize_with(self.width * self.height, || 0);
        self.seed.resize_with(self.width * self.height, || 0);
        self.raw_head.resize(self.width * self.height, -1);

        // Fill seed grid
        for (i, seg) in segments.into_iter().enumerate() {
            if !seg.has_color(channel) {
                continue;
            }
            let pixel_coord = |v: glam::Vec2| {
                let t = (v - bound.min) / (bound.max - bound.min);
                let px = t.x * size.inner_width as f32 + size.padding_x as f32 - 0.5;
                let py = t.y * size.inner_height as f32 + size.padding_y as f32 - 0.5;
                (px.round() as i32, py.round() as i32)
            };

            // Rasterize the polyline from -> mid -> to. For straight segments mid is the
            // midpoint, so this is just two halves of the chord. For curved beziers it
            // tracks the curve's bulge much better than chord-only rasterization, which
            // matters because EDT-based segment lookup needs at least one seed within the
            // verification neighborhood of every pixel near the segment.
            let (x0, y0) = pixel_coord(seg.from);
            let (xm, ym) = pixel_coord(seg.mid);
            let (x1, y1) = pixel_coord(seg.to);
            self.bresenham_line(x0, y0, xm, ym, i + 1);
            self.bresenham_line(xm, ym, x1, y1, i + 1);
        }

        let inf = (self.width.pow(2) + self.height.pow(2) + 1) as i64;
        let c = |x, y| self.width * y + x;

        // Process column-wise
        for x in 0..self.width {
            let coord = c(x, 0);
            if self.seed[coord] > 0 {
                self.grid[coord] = 0;
            } else {
                self.grid[coord] = inf;
            }

            for y in 1..self.height {
                let coord = c(x, y);
                let above = c(x, y - 1);
                if self.seed[coord] == 0 {
                    self.grid[coord] = self.grid[above].saturating_add(1);
                    self.seed[coord] = self.seed[above];
                }
            }

            for y in (0..self.height - 1).rev() {
                let coord = c(x, y);
                let below = c(x, y + 1);
                if self.grid[coord] > self.grid[below] {
                    self.grid[coord] = self.grid[below].saturating_add(1).min(self.grid[coord]);
                    self.seed[coord] = self.seed[below];
                }
            }
        }

        // Process row-wise
        for y in 0..self.height {
            let mut q = 0i64;
            self.t.clear();
            self.t.resize(self.width, 0);
            self.s.clear();
            self.s.resize(self.width, 0);

            fn f(x: i64, i: i64, g: i64) -> i64 {
                (x - i) * (x - i) + g * g
            }
            fn sep(i: i64, u: i64, gi: i64, gu: i64) -> i64 {
                // Intersection of two upward parabolas; result is floor-divided.
                (u * u - i * i + gu * gu - gi * gi) / (2 * (u - i))
            }

            for u in 1..self.width {
                let gu = self.grid[c(u, y)];
                while q >= 0
                    && f(
                        self.t[q as usize],
                        self.s[q as usize],
                        self.grid[c(self.s[q as usize] as usize, y)],
                    ) > f(self.t[q as usize], u as i64, gu)
                {
                    q -= 1;
                }

                if q < 0 {
                    q = 0;
                    self.s[0] = u as i64;
                } else {
                    let sq = self.s[q as usize];
                    let gsq = self.grid[c(sq as usize, y)];
                    let w = 1 + sep(sq, u as i64, gsq, gu);
                    if w < self.width as i64 {
                        q += 1;
                        self.s[q as usize] = u as i64;
                        self.t[q as usize] = w;
                    }
                }
            }

            for u in (0..self.width).rev() {
                self.seed[c(u, y)] = self.seed[c(self.s[q as usize] as usize, y)];
                if u as i64 == self.t[q as usize] {
                    q -= 1;
                }
            }
        }
    }

    pub fn closest_segment(&self, x: usize, y: usize) -> usize {
        self.seed[self.width * y + x] - 1
    }

    /// Returns true if the cell at `(x, y)` has been assigned a segment.
    /// Use this to guard `closest_segment` against the 0-sentinel underflow when a channel
    /// has no contributing segments anywhere in the grid.
    pub fn has_seed(&self, x: usize, y: usize) -> bool {
        self.seed[self.width * y + x] != 0
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    /// Call `f` once per segment whose Bresenham rasterization touched cell `(x, y)`.
    /// Segment indices are passed in the original `segments` slice's index space
    /// (i.e. already decoded from the +1 internal sentinel).
    pub fn for_each_raw_seed_at(&self, x: usize, y: usize, mut f: impl FnMut(usize)) {
        let mut idx = self.raw_head[self.width * y + x];
        while idx >= 0 {
            let i = idx as usize;
            // raw_segs stores the +1-encoded sentinel; convert back to the caller's
            // 0-based segment index.
            f(self.raw_segs[i] - 1);
            idx = self.raw_next[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math_segment::{
        SegmentColor, bound_of_segments, unsigned_dist_point_to_segment_sqr,
    };
    use glam::{Vec2, vec2};
    use proptest::prelude::*;

    fn seg(from: Vec2, to: Vec2) -> Segment {
        Segment {
            from,
            to,
            mid: from.midpoint(to),
            color: SegmentColor::White,
            prev_angle: None,
        }
    }

    /// Inverse of `pixel_coord` in `process`: maps a pixel center to its world position.
    fn pixel_to_world(px: usize, py: usize, bound: &Aabb, size: AtlasRegionSize) -> Vec2 {
        let tx = (px as f32 - size.padding_x as f32 + 0.5) / size.inner_width as f32;
        let ty = (py as f32 - size.padding_y as f32 + 0.5) / size.inner_height as f32;
        bound.min + (bound.max - bound.min) * vec2(tx, ty)
    }

    #[test]
    fn two_segments_each_pixel_picks_true_closest() {
        // 20x10 atlas, world coords == pixel coords (no padding, 1 unit per pixel).
        let size = AtlasRegionSize {
            inner_width: 20,
            inner_height: 10,
            padding_x: 0,
            padding_y: 0,
        };
        let bound = Aabb::new(0.0, 0.0, 20.0, 10.0);
        let segs = vec![
            seg(vec2(2.0, 1.0), vec2(2.0, 9.0)),
            seg(vec2(18.0, 1.0), vec2(18.0, 9.0)),
        ];

        let mut state = EdtState::new();
        state.process(&segs, 0, &bound, size);

        // Bresenham rasterization can shift seeds by up to ~1 pixel from the true segment, so
        // pixels whose distances to the two segments differ by less than this margin may
        // legitimately resolve either way. Skip them.
        const AMBIGUITY_MARGIN: f32 = 1.5;

        for y in 0..size.total_height() {
            for x in 0..size.total_width() {
                let world = pixel_to_world(x, y, &bound, size);
                let d0 = unsigned_dist_point_to_segment_sqr(world, segs[0].from, segs[0].to).sqrt();
                let d1 = unsigned_dist_point_to_segment_sqr(world, segs[1].from, segs[1].to).sqrt();
                if (d0 - d1).abs() < AMBIGUITY_MARGIN {
                    continue;
                }
                let expected = if d0 < d1 { 0 } else { 1 };
                let got = state.closest_segment(x, y);
                assert_eq!(
                    got, expected,
                    "pixel ({x},{y}) world={world:?}: d0={d0}, d1={d1}, expected seg {expected}, got {got}"
                );
            }
        }
    }

    proptest! {
        /// For any non-empty set of segments, every pixel in the atlas must be assigned to
        /// some segment (i.e. the seed grid is fully filled after the EDT sweep).
        #[test]
        fn every_pixel_has_a_segment(segs in Segment::arbitrary_poly(0.0, 3..8)) {
            let raw = bound_of_segments(&segs);
            // Expand the bound so segment endpoints don't sit on the edge — keeps rasterized
            // seeds comfortably inside the grid.
            let margin = vec2(
                ((raw.max.x - raw.min.x) * 0.1).max(1.0),
                ((raw.max.y - raw.min.y) * 0.1).max(1.0),
            );
            let bound = Aabb { min: raw.min - margin, max: raw.max + margin };
            let size = AtlasRegionSize {
                inner_width: 32,
                inner_height: 32,
                padding_x: 4,
                padding_y: 4,
            };

            let mut state = EdtState::new();
            state.process(&segs, 0, &bound, size);

            for y in 0..size.total_height() {
                for x in 0..size.total_width() {
                    // The raw seed encodes 0 = unassigned, i+1 = segment i.
                    let raw_seed = state.seed[state.width * y + x];
                    prop_assert!(
                        raw_seed > 0,
                        "pixel ({x},{y}) has no segment assigned (seed = 0)"
                    );
                    let idx = state.closest_segment(x, y);
                    prop_assert!(
                        idx < segs.len(),
                        "pixel ({x},{y}) returned out-of-range segment index {idx} (n={})",
                        segs.len()
                    );
                }
            }
        }
    }
}
