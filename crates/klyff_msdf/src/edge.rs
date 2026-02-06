//! Process incoming outline segments into edges
//! Also colors the edges and assign winding num

use glam::{Vec2, vec2};

pub struct Edge {
    from: Vec2,
    to: Vec2,
    color: [bool; 3],
}

pub struct EdgeCollect<'a> {
    edges: &'a mut Vec<Edge>,
    current_subpath_start: Vec2,
    current_pos: Vec2,
    last_vector_end: Vec2,
    color: [bool; 3],
    check_teardrop_state: CheckTeardropState,
}

#[derive(Clone, Copy)]
enum CheckTeardropState {
    MightTeardrop {
        start_vector: Vec2,
        start_edge_at_index: usize,
    },
    NotTeardrop,
    NotStarted,
}

impl EdgeCollect<'_> {
    /// Emit a command to begin a new subpath at (x, y).
    pub fn move_to(&mut self, x: f32, y: f32) {
        self.current_subpath_start = vec2(x, y);
        self.check_teardrop_state = CheckTeardropState::NotStarted;
    }

    /// Emit a line segment from the current point to (x, y).
    pub fn line_to(&mut self, x: f32, y: f32) {
        let pos = vec2(x, y);
        let vector = pos - self.current_pos;
        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector,
                start_edge_at_index: self.edges.len(),
            };
        }
        if super::math::is_corner(self.last_vector_end, vector) {
            super::math::cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.edges.push(Edge {
            from: self.current_pos,
            to: pos,
            color: self.color,
        });
        self.current_pos = pos;
        self.last_vector_end = vector;
    }

    /// Emit a quadratic bezier segment from the current point with a control
    /// point at (cx0, cy0) and ending at (x, y).
    pub fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        let p0 = self.current_pos;
        let p1 = vec2(cx0, cy0);
        let p2 = vec2(x, y);

        let vector_at_start = (p1 - p0).normalize();
        let vector_at_end = (p2 - p1).normalize();
        if super::math::is_corner(self.last_vector_end, vector_at_start) {
            super::math::cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.last_vector_end = vector_at_end;

        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector_at_start,
                start_edge_at_index: self.edges.len(),
            };
        }

        if super::math::are_very_close_points(p0, p2) {
            let mid = p0.midpoint(p2);

            self.edges.push(Edge {
                from: p0,
                to: mid,
                color: self.color,
            });
            // This is definitely a corner
            super::math::cycle_color(&mut self.color);
            self.edges.push(Edge {
                from: mid,
                to: p2,
                color: self.color,
            });
        } else {
            super::math::flatten_quad(p0, p1, p2, &mut self.edges, |from: Vec2, to: Vec2| Edge {
                from,
                to,
                color: self.color,
            });
        }

        self.current_pos = p2;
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
        if super::math::is_corner(self.last_vector_end, vector_at_start) {
            super::math::cycle_color(&mut self.color);
            self.check_teardrop_state = CheckTeardropState::NotTeardrop;
        }
        self.last_vector_end = vector_at_end;

        if let CheckTeardropState::NotStarted = self.check_teardrop_state {
            self.check_teardrop_state = CheckTeardropState::MightTeardrop {
                start_vector: vector_at_start,
                start_edge_at_index: self.edges.len(),
            };
        }

        if super::math::are_very_close_points(p0, p3) {
            let (p11, p21, pm, p12, p22) = super::math::split_cube(p0, p1, p2, p3);
            super::math::flatten_cube(p0, p11, p21, pm, &mut self.edges, |from: Vec2, to: Vec2| {
                Edge {
                    from,
                    to,
                    color: self.color,
                }
            });
            if super::math::is_corner(vector_at_end, vector_at_start) {
                super::math::cycle_color(&mut self.color);
                self.check_teardrop_state = CheckTeardropState::NotTeardrop;
            }
            super::math::flatten_cube(pm, p12, p22, p3, &mut self.edges, |from: Vec2, to: Vec2| {
                Edge {
                    from,
                    to,
                    color: self.color,
                }
            });
        } else {
            super::math::flatten_cube(p0, p1, p2, p3, &mut self.edges, |from: Vec2, to: Vec2| {
                Edge {
                    from,
                    to,
                    color: self.color,
                }
            });
        }

        self.current_pos = p3;
    }

    /// Emit a command to close the current subpath.
    pub fn close(&mut self) {
        let p = self.current_subpath_start;
        if !super::math::are_very_close_points(self.current_pos, p) {
            self.line_to(p.x, p.y);
        }
        self.last_vector_end = p - self.current_pos;
        self.current_pos = p;

        if let CheckTeardropState::MightTeardrop {
            start_vector,
            start_edge_at_index,
        } = self.check_teardrop_state
        {
            if super::math::is_corner(self.last_vector_end, start_vector) {
                super::math::cycle_color(&mut self.color);
                let midindex = self.edges.len().saturating_sub(start_edge_at_index) / 2;
                for i in midindex..self.edges.len() {
                    self.edges[i].color = self.color;
                }
            }
        }
    }
}

#[cfg(feature = "skrifa")]
impl skrifa::outline::OutlinePen for EdgeCollect<'_> {
    /// Emit a command to begin a new subpath at (x, y).
    fn move_to(&mut self, x: f32, y: f32) {
        self.move_to(x, y);
    }

    /// Emit a line segment from the current point to (x, y).
    fn line_to(&mut self, x: f32, y: f32) {
        self.line_to(x, y);
    }

    /// Emit a quadratic bezier segment from the current point with a control
    /// point at (cx0, cy0) and ending at (x, y).
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.quad_to(cx0, cy0, x, y);
    }

    /// Emit a cubic bezier segment from the current point with control
    /// points at (cx0, cy0) and (cx1, cy1) and ending at (x, y).
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.curve_to(cx0, cy0, cx1, cy1, x, y);
    }

    /// Emit a command to close the current subpath.
    fn close(&mut self) {
        self.close()
    }
}
