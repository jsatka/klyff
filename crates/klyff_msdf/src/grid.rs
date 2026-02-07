#![expect(dead_code)]

use super::math::{Aabb, Segment};
use crate::math::unsigned_dist_point_to_segment_sqr;
use glam::{Vec2, vec2};

const GRID_DIM: usize = 8;

pub(crate) struct Grid {
    content: [Vec<usize>; 3],
    cells: Box<[[usize; GRID_DIM * GRID_DIM]; 3]>,
    segments_min_dist: Vec<f32>,
    segments_max_dist: Vec<f32>,
}

impl Grid {
    pub fn new() -> Self {
        Self {
            content: std::array::from_fn(|_| vec![]),
            cells: Box::new(std::array::from_fn(|_| [0; GRID_DIM * GRID_DIM])),
            segments_min_dist: vec![],
            segments_max_dist: vec![],
        }
    }

    pub fn rebuild_for_segments(&mut self, segs: &mut [Segment], bound: &Aabb) {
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

        let mut max_length = 0;
        let mut sum_length = 0;
        let mut count = 0;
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
                    let (min_dist, max_dist) = signed_dist_bound_seg_aabb_sqr(seg, &grid_aabb);
                    self.segments_min_dist.push(min_dist);
                    self.segments_max_dist.push(max_dist);
                    bound_dist_lower[col] = bound_dist_lower[col].min(min_dist);
                    bound_dist_upper[col] = bound_dist_upper[col].min(max_dist);
                }
            }

            let mut length = [0; 3];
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
                        length[col] += 1;
                    }
                }
            }
            for l in length {
                max_length = max_length.max(l);
                sum_length += l;
                count += 1;
            }
        }

        panic!(
            "{} max = {}, avg = {}",
            segs.len(),
            max_length,
            sum_length as f32 / count as f32
        );
    }

    pub fn candidates_for_pos(&self, pos: Vec2, bound: &Aabb, color: usize) -> &[usize] {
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

pub(crate) fn signed_dist_bound_seg_aabb_sqr(seg: &Segment, grid_aabb: &Aabb) -> (f32, f32) {
    let dists = [
        unsigned_dist_point_to_segment_sqr(grid_aabb.min, seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(grid_aabb.max, seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(grid_aabb.minx_maxy(), seg.from, seg.to),
        unsigned_dist_point_to_segment_sqr(grid_aabb.maxx_miny(), seg.from, seg.to),
        signed_dist_point_to_aabb_with_dir_sqr(seg.from, grid_aabb, seg.from, seg.to),
        signed_dist_point_to_aabb_with_dir_sqr(seg.to, grid_aabb, seg.from, seg.to),
    ];
    let mut min_dist = *dists
        .iter()
        .min_by(|x, y| x.total_cmp(y))
        .expect("Not empty");
    let mut max_dist = *dists
        .iter()
        .max_by(|x, y| x.total_cmp(y))
        .expect("Not empty");

    if let Some(max_extend_dist) = dist_extend_segment_to_aabb_sqr(grid_aabb, seg.from, seg.to) {
        min_dist = min_dist.min(-max_extend_dist);
        max_dist = max_dist.max(max_extend_dist);
    }
    (min_dist, max_dist)
}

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

fn dist_extend_segment_to_aabb_sqr(aabb: &Aabb, from: Vec2, to: Vec2) -> Option<f32> {
    fn extend_to_x(from: Vec2, to: Vec2, x: f32, yfrom: f32, yto: f32) -> Option<f32> {
        let v = to - from;
        if v.x.abs() < 1e-6 {
            return None;
        }

        let t = (x - from.x) / v.x;
        let pos = from + v * t;
        let res = if pos.y < yfrom - 1e-2 || pos.y > yto + 1e-2 {
            None
        } else if (0.0..=1.0).contains(&t) {
            Some(0.0)
        } else {
            Some(pos.distance_squared(to).min(pos.distance_squared(from)))
        };
        res
    }
    fn extend_to_y(from: Vec2, to: Vec2, y: f32, xfrom: f32, xto: f32) -> Option<f32> {
        let v = to - from;
        if v.y.abs() < 1e-6 {
            return None;
        }

        let t = (y - from.y) / v.y;
        let pos = from + v * t;
        let res = if pos.x < xfrom - 1e-2 || pos.x > xto + 1e-2 {
            None
        } else if (0.0..=1.0).contains(&t) {
            Some(0.0)
        } else {
            Some(pos.distance_squared(to).min(pos.distance_squared(from)))
        };
        res
    }

    [
        extend_to_x(from, to, aabb.min.x, aabb.min.y, aabb.max.y),
        extend_to_x(from, to, aabb.max.x, aabb.min.y, aabb.max.y),
        extend_to_y(from, to, aabb.min.y, aabb.min.x, aabb.max.x),
        extend_to_y(from, to, aabb.max.y, aabb.min.x, aabb.max.x),
    ]
    .into_iter()
    .flatten()
    .max_by(|x, y| x.total_cmp(y))
}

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

pub(crate) fn grid_find_closest_seg(
    pos: Vec2,
    segs: &[Segment],
    grid: &Grid,
    bound: &Aabb,
    col: usize,
) -> (f32, Option<usize>) {
    let mut best_dist = f32::INFINITY;
    let mut best_seg = None;

    let candidates = grid.candidates_for_pos(pos, &bound, col);
    for candidate in candidates {
        let seg = &segs[*candidate];
        let dist = unsigned_dist_point_to_segment_sqr(pos, seg.from, seg.to);
        if dist < best_dist {
            best_dist = dist;
            best_seg = Some(*candidate);
        }
    }
    (best_dist, best_seg)
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::math::Segment;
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
        let (min_dist, max_dist) = signed_dist_bound_seg_aabb_sqr(&seg, &aabb);
        let aabb_size = aabb.max - aabb.min;
        let mut dists = [[0.; 11]; 11];

        let mut err = false;
        for x in 0..=10 {
            for y in 0..=10 {
                let p = vec2(
                    aabb.min.x + aabb_size.x * x as f32 / 10.,
                    aabb.min.y + aabb_size.y * y as f32 / 10.,
                );
                let dist = signed_dist_point_to_segment_sqr(p, seg.from, seg.to);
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
}
