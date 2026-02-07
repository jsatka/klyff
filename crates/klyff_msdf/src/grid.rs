//! Grid partition method for retrieving closest segment.

use super::math_segment::{Aabb, Segment, orthogonality, unsigned_dist_point_to_segment_sqr};
use glam::{Vec2, vec2};

const GRID_DIM: usize = 8;

pub(crate) struct Grid {
    content: [Vec<usize>; 3],
    cells: Box<[[usize; GRID_DIM * GRID_DIM]; 3]>,
    segments_min_dist: Vec<f32>,
    segments_max_dist: Vec<f32>,
}

impl Grid {
    /// Creates a grid.
    ///
    /// Users are reuse the same instance of this type instead of creating a new instance every
    /// time.
    pub(crate) fn new() -> Self {
        Self {
            content: std::array::from_fn(|_| vec![]),
            cells: Box::new(std::array::from_fn(|_| [0; GRID_DIM * GRID_DIM])),
            segments_min_dist: vec![],
            segments_max_dist: vec![],
        }
    }

    /// Populate the grids with candidates for each cell.
    ///
    /// # Parameters:
    /// - `segs`: All line segments.
    /// - `bound`: The region containing the segments.
    pub(crate) fn rebuild_for_segments(&mut self, segs: &mut [Segment], bound: &Aabb) {
        self.content.iter_mut().for_each(|x| {
            x.clear();
            x.reserve(8 * GRID_DIM * GRID_DIM);
        });
        self.cells
            .iter_mut()
            .flat_map(|x| x.iter_mut())
            .for_each(|x| *x = 0);
        self.segments_min_dist.clear();
        self.segments_max_dist.clear();
        self.segments_min_dist.reserve_exact(segs.len());
        self.segments_max_dist.reserve_exact(segs.len());

        for i in 0..GRID_DIM * GRID_DIM {
            for col in 0..3 {
                self.cells[col][i] = self.content[col].len();
            }
            let gridx = i % GRID_DIM;
            let gridy = i / GRID_DIM;
            let Some(grid_aabb) = grid_aabb(gridx, gridy, bound) else {
                continue;
            };

            let mut bound_dist_lower = [f32::INFINITY; 3];
            let mut bound_dist_upper = [f32::INFINITY; 3];
            for seg in segs.iter() {
                for col in 0..3 {
                    if !seg.color[col] {
                        continue;
                    }
                    let (min_dist, max_dist) =
                        signed_dist_bound_of_seg_to_aabb_sqr(seg, &grid_aabb);
                    self.segments_min_dist.push(min_dist);
                    self.segments_max_dist.push(max_dist);
                    bound_dist_lower[col] = bound_dist_lower[col].min(min_dist);
                    bound_dist_upper[col] = bound_dist_upper[col].min(max_dist);
                }
            }

            for (seg_index, seg) in segs.iter().enumerate() {
                for col in 0..3 {
                    if !seg.color[col] {
                        continue;
                    }
                    if range_overlap(
                        self.segments_min_dist[seg_index]..=self.segments_max_dist[seg_index],
                        bound_dist_lower[col]..=bound_dist_upper[col],
                    ) {
                        self.content[col].push(seg_index);
                    }
                }
            }
        }
    }

    /// Retrieve the candidates that's possibly closest to the point.
    pub(crate) fn candidates_for_pos(&self, pos: Vec2, bound: &Aabb, color: usize) -> &[usize] {
        assert!(color < 3);
        let grid_index = grid_index(pos, bound);
        let index_from = self.cells[color][grid_index];
        let index_to = self.cells[color]
            .get(grid_index + 1)
            .copied()
            .unwrap_or(self.content[color].len());

        assert!(
            index_to >= index_from,
            "Range {index_from} {index_to} is invalid"
        );
        &self.content[color][index_from..index_to]
    }
}

/// The minimum and maximum distance between any point on the region to a line segment.
pub(crate) fn signed_dist_bound_of_seg_to_aabb_sqr(seg: &Segment, aabb: &Aabb) -> (f32, f32) {
    let dists = [
        unsigned_dist_point_to_segment_sqr(aabb.min, seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(aabb.max, seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(aabb.minx_maxy(), seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(aabb.maxx_miny(), seg.from, seg.to),
        signed_dist_point_to_aabb_with_dir_sqr(seg.from, aabb, seg.from, seg.to),
        signed_dist_point_to_aabb_with_dir_sqr(seg.to, aabb, seg.from, seg.to),
    ];
    let min_dist = *dists
        .iter()
        .min_by(|x, y| x.total_cmp(y))
        .expect("Not empty");
    let max_dist = *dists
        .iter()
        .max_by(|x, y| x.total_cmp(y))
        .expect("Not empty");
    (min_dist, max_dist)
}

/// Find closest point to an AABB circumfrence to the line segment, and get the distance to it.
fn signed_dist_point_to_aabb_with_dir_sqr(pos: Vec2, aabb: &Aabb, from: Vec2, to: Vec2) -> f32 {
    let closest_pos = {
        let clampx = pos.x.clamp(aabb.min.x, aabb.max.x);
        let clampy = pos.y.clamp(aabb.min.y, aabb.max.y);
        if clampx != pos.x || clampy != pos.y {
            vec2(pos.x, pos.y)
        } else {
            // point is inside rect, project to nearest face
            let dl = pos.x - aabb.min.x;
            let dr = aabb.max.x - pos.x;
            let dt = pos.y - aabb.min.y;
            let db = aabb.max.y - pos.y;
            let min = dl.min(dr).min(dt).min(db);
            if min == dl {
                vec2(aabb.min.x, pos.y)
            } else if min == dr {
                vec2(aabb.max.x, pos.y)
            } else if min == dt {
                vec2(pos.x, aabb.min.y)
            } else {
                vec2(pos.x, aabb.max.y)
            }
        }
    };
    unsigned_dist_point_to_segment_sqr(closest_pos, from, to)
}

/// Given a grid cell identified by x and y indices, and the overall bound, find the region
/// belonging to the grid cell.
///
/// If the boundary has zero width and/or height, then the first column/row will consume the whole
/// width/height and subsequent column/row will return [`None`]
pub(crate) fn grid_aabb(gridx: usize, gridy: usize, bound: &Aabb) -> Option<Aabb> {
    let bound_size = bound.max - bound.min;

    let xrange = if bound_size.x <= 1e-6 {
        if gridx != 0 {
            None
        } else {
            Some((bound.min.x, bound.max.x))
        }
    } else {
        let tfrom = gridx as f32 / GRID_DIM as f32;
        let tto = (gridx + 1) as f32 / GRID_DIM as f32;
        let xfrom = bound.min.x + (bound.max.x - bound.min.x) * tfrom;
        let xto = bound.min.x + (bound.max.x - bound.min.x) * tto;
        Some((xfrom, xto))
    };

    let yrange = if bound_size.y <= 1e-6 {
        if gridy != 0 {
            None
        } else {
            Some((bound.min.y, bound.max.y))
        }
    } else {
        let tfrom = gridy as f32 / GRID_DIM as f32;
        let tto = (gridy + 1) as f32 / GRID_DIM as f32;
        let yfrom = bound.min.y + (bound.max.y - bound.min.y) * tfrom;
        let yto = bound.min.y + (bound.max.y - bound.min.y) * tto;
        Some((yfrom, yto))
    };

    if let Some((xfrom, xto)) = xrange
        && let Some((yfrom, yto)) = yrange
    {
        Some(Aabb {
            min: vec2(xfrom, yfrom),
            max: vec2(xto, yto),
        })
    } else {
        None
    }
}

/// Which index to the grid a position belongs to in the boundary.
pub(crate) fn grid_index(pos: Vec2, bound: &Aabb) -> usize {
    let bound_size = bound.max - bound.min;
    let tx = if bound_size.x <= 1e-6 {
        0.
    } else {
        (pos.x - bound.min.x) / (bound.max.x - bound.min.x)
    };
    let ty = if bound_size.y <= 1e-6 {
        0.
    } else {
        (pos.y - bound.min.y) / (bound.max.y - bound.min.y)
    };

    let gridx = (tx * GRID_DIM as f32).floor() as usize;
    let gridy = (ty * GRID_DIM as f32).floor() as usize;
    let gridx = gridx.min(GRID_DIM - 1);
    let gridy = gridy.min(GRID_DIM - 1);
    gridy * GRID_DIM + gridx
}

fn range_overlap(r1: std::ops::RangeInclusive<f32>, r2: std::ops::RangeInclusive<f32>) -> bool {
    r1.end() >= r2.start() && r1.start() <= r2.end()
}

/// Find the closest segment of each color channel with grid partition of a single channel.
///
/// When two segments have approximately equal distance to the point, the segment with higher [`orthogonality`]
/// are priotized, according to 2.4 of Chlumsky's paper
///
/// # Returns
/// - Tuple of smallest distance, and indices to the corresponding segment. If the channel has no segment, then
/// the index is None and distance is [`f32::INFINITY`]
pub(crate) fn grid_find_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    bound: &Aabb,
    col: usize,
) -> (f32, Option<usize>) {
    let mut best_dist = f32::INFINITY;
    let mut best_ortho = f32::MIN;
    let mut best_seg = None;

    let candidates = grid.candidates_for_pos(pos, &bound, col);
    for candidate in candidates {
        let seg = &segs[*candidate];
        let dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        let ortho = orthogonality(pos, seg.from, seg.to);
        let less = dist <= best_dist - 1e-6;
        let equal = (dist - best_dist).abs() < 1e-6;
        if less || (equal && ortho > best_ortho) {
            best_dist = dist;
            best_ortho = ortho;
            best_seg = Some(*candidate);
        }
    }
    (best_dist, best_seg)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::math_segment::{Segment, bound_of_segments};
    use proptest::prelude::*;

    #[test]
    fn grid_aabb_0width() {
        let aabb = Aabb {
            min: vec2(0., 0.),
            max: vec2(0., 100.),
        };

        for gridy in 0..GRID_DIM {
            let leftmost_aabb = grid_aabb(0, gridy, &aabb).expect("Leftmost col is valid");
            assert!(leftmost_aabb.min.x == aabb.min.x);
            assert!(leftmost_aabb.max.x == aabb.max.x);

            for gridx in 1..GRID_DIM {
                assert!(
                    grid_aabb(gridx, gridy, &aabb).is_none(),
                    "Non leftmost col is invalid"
                );
            }
        }
    }

    #[test]
    fn grid_aabb_0height() {
        let aabb = Aabb {
            min: vec2(0., 0.),
            max: vec2(100., 0.),
        };

        for gridx in 0..GRID_DIM {
            let topmost_aabb = grid_aabb(gridx, 0, &aabb).expect("Topmost row is valid");
            assert!(topmost_aabb.min.y == aabb.min.y);
            assert!(topmost_aabb.max.y == aabb.max.y);

            for gridy in 1..GRID_DIM {
                assert!(
                    grid_aabb(gridx, gridy, &aabb).is_none(),
                    "Non topmost row is invalid"
                );
            }
        }
    }

    #[test]
    fn grid_aabb_0size() {
        let aabb = Aabb {
            min: vec2(0., 0.),
            max: vec2(0., 0.),
        };

        for gridx in 0..GRID_DIM {
            for gridy in 0..GRID_DIM {
                let grid_aabb = grid_aabb(gridx, gridy, &aabb);
                if gridx == 0 && gridy == 0 {
                    let only_aabb =
                        grid_aabb.expect("The first cell is valid and contains the whole bound");
                    assert!(
                        only_aabb.min == aabb.min && only_aabb.max == aabb.max,
                        "The first cell contains the whole bound"
                    );
                } else {
                    assert!(grid_aabb.is_none());
                }
            }
        }
    }

    proptest! {
        #[test]
        fn grid_index_to_grid_aabb(
            aabb in Segment::arbitrary().prop_map(Aabb::from_segment),
            tx in 0.0f32..=1.0f32,
            ty in 0.0f32..=1.0f32,
        ) {
            test_grid_index_to_grid_aabb(aabb, tx, ty);
        }
    }
    fn test_grid_index_to_grid_aabb(aabb: Aabb, tx: f32, ty: f32) {
        let pos = vec2(
            aabb.min.x + (aabb.max.x - aabb.min.x) * tx,
            aabb.min.y + (aabb.max.y - aabb.min.y) * ty,
        );
        let index = grid_index(pos, &aabb);
        let gridx = index % GRID_DIM;
        let gridy = index / GRID_DIM;
        let grid_aabb =
            grid_aabb(gridx, gridy, &aabb).expect("Position must produce valid grid aabb");
        assert!(
            grid_aabb.contains_pos(pos),
            "Divided grid aabb must contains the point that it was generated from"
        );
    }

    proptest! {
        #[test]
        fn all_pos_in_aabb_within_calculated_dist_bound(
            aabb in Segment::arbitrary().prop_map(Aabb::from_segment),
            seg in Segment::arbitrary(),
        ) {
            test_all_pos_in_aabb_within_calculated_dist_bound(aabb, seg)
        }
    }
    fn test_all_pos_in_aabb_within_calculated_dist_bound(aabb: Aabb, seg: Segment) {
        let (min_dist, max_dist) = signed_dist_bound_of_seg_to_aabb_sqr(&seg, &aabb);
        let aabb_size = aabb.max - aabb.min;
        let mut dists = [[0.; 11]; 11];

        let mut err = false;
        for x in 0..=10 {
            for y in 0..=10 {
                let p = vec2(
                    aabb.min.x + aabb_size.x * x as f32 / 10.,
                    aabb.min.y + aabb_size.y * y as f32 / 10.,
                );
                let dist = unsigned_dist_point_to_segment_sqr(p, seg.from, seg.to);
                dists[x][y] = dist;
                if dist < min_dist - 1e-2 || dist > max_dist + 1e-2 {
                    err = true;
                }
            }
        }

        if err {
            let mut s = "".to_string();
            let mut failed_dists = vec![];
            for y in 0..=10 {
                for x in 0..=10 {
                    let dist = dists[x][y];
                    s.push_str(&format!("{dist:<12},"));
                    failed_dists.push((x, y, dist))
                }
                s.push('\n');
            }
            panic!(
                "Distance check failed. The following are not in range: [{min_dist}, {max_dist}]
{failed_dists:?}

Failure at: 
{s}"
            );
        }
    }

    fn arb_positions() -> impl Strategy<Value = glam::Vec2> {
        let pos_range = -100.0..=100.0f32;
        (pos_range.clone(), pos_range).prop_map(|(x, y)| glam::vec2(x, y))
    }

    proptest! {
        #[test]
        fn find_nearest_segment(segments in Segment::arbitrary_vec(64..256), pos in arb_positions()) {
            test_find_nearest_segment(segments, pos)
        }
    }

    fn test_find_nearest_segment(mut segments: Vec<Segment>, pos: glam::Vec2) {
        let aabb = bound_of_segments(&segments);
        let mut grid = Grid::new();
        grid.rebuild_for_segments(&mut segments, &aabb);

        for col in 0..3 {
            let closest_seg = {
                let (best_dist, best_seg) =
                    grid_find_closest_seg(pos, &segments, &grid, &aabb, col);
                best_seg.map(|seg| (seg, best_dist))
            };

            let actual_closest_seg = {
                let mut min_seg = None;
                let mut min_dist = f32::INFINITY;
                for (i, seg) in segments.iter().enumerate() {
                    if !seg.color[col] {
                        continue;
                    }
                    let d = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
                    if d < min_dist {
                        min_dist = d;
                        min_seg = Some((i, d));
                    }
                }
                min_seg
            };

            let closest_seg_index = closest_seg.map(|x| x.0);
            let actual_closest_seg_index = actual_closest_seg.map(|x| x.0);
            let closest_seg_dist = closest_seg.map(|x| x.1);
            let actual_closest_seg_dist = actual_closest_seg.map(|x| x.1);
            assert_eq!(
                closest_seg_dist, actual_closest_seg_dist,
                "Actual closest edge is at {actual_closest_seg_index:?} (d = {actual_closest_seg_dist:?}), \
while calculation yield {closest_seg_index:?} (d = {closest_seg_dist:?})"
            );
        }
    }
}
