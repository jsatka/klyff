use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Outline {
    color: Option<Color>,
    width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Glow {
    color: Color,
    spread: f32,
    size: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Shadow {
    color: Color,
    dir: glam::Vec2,
    spread: f32,
    size: f32,
}
