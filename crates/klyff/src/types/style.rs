use crate::Color;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Outline {
    pub color: Color,
    pub gradient: Gradient,
    pub width: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Glow {
    pub color: Color,
    pub spread: f32,
    pub size: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Shadow {
    pub color: Color,
    pub direction: glam::Vec2,
    pub spread: f32,
    pub size: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Gradient {
    pub second_color: Color,
    pub direction: glam::Vec2,
}
