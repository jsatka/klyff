use crate::{Color, Rect, Text, atlas};

/// A text with styling.
pub struct StyledText {
    pub(crate) text: Text,
    pub(crate) style: TextStyle,
    /// Screen-space rectangle used to normalise gradient positions.  Vertex positions are mapped
    /// so that the rect's top-left corner is `(0, 0)` and its bottom-right corner is `(1, 1)`.
    ///
    /// When `None`, `text.region` is used instead.  Set this explicitly when multiple
    /// `StyledText` objects should share a single gradient that spans all of them.
    pub(crate) gradient_region: Option<Rect>,
}

impl StyledText {
    pub fn new(text: Text, style: TextStyle) -> Self {
        let padding = style_padding(&style);
        let mut text = text;
        text.custom_padding = padding;
        Self {
            text,
            style,
            gradient_region: None,
        }
    }

    pub fn with_gradient_region(mut self, region: Option<Rect>) -> Self {
        self.gradient_region = region;
        self
    }

    pub fn text(&self) -> &Text {
        &self.text
    }

    pub fn style(&self) -> &TextStyle {
        &self.style
    }

    pub fn gradient_region(&self) -> Option<Rect> {
        self.gradient_region
    }

    pub fn text_mut(&mut self) -> &mut Text {
        &mut self.text
    }

    pub fn set_style(&mut self, style: TextStyle) {
        self.text.custom_padding = style_padding(&style);
        self.style = style;
    }

    pub fn gradient_region_mut(&mut self) -> &mut Option<Rect> {
        &mut self.gradient_region
    }
}

impl From<StyledText> for Text {
    fn from(s: StyledText) -> Text {
        s.text
    }
}

impl From<Text> for StyledText {
    fn from(t: Text) -> StyledText {
        StyledText {
            text: t,
            style: TextStyle::default(),
            gradient_region: None,
        }
    }
}

// fixme: All fields are non-public and must be mutated by accessor functions
// fixme: builder style api constructor.
pub struct TextStyle {
    pub color: Color,
    pub gradient: Gradient,
    pub stroke_out: Outline,
    pub stroke_in: Outline,
    pub glow_out: Glow,
    pub glow_in: Glow,
    pub shadow: Shadow,
}
impl TextStyle {
    /// Rescale 
    pub(crate) fn rescale_dist_for_shader(&self) -> &TextStyle {
        todo!()
    }
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color: Color::WHITE,
            gradient: Gradient::default(),
            stroke_out: Outline::default(),
            stroke_in: Outline::default(),
            glow_out: Glow::default(),
            glow_in: Glow::default(),
            shadow: Shadow::default(),
        }
    }
}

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

/// Compute the atlas padding (in texels) required to render all outer effects in `style`.
///
/// Outer effects (stroke_out, glow_out, shadow) extend beyond the glyph boundary, so the
/// MSDF atlas needs enough border to encode those distances.  The conversion assumes
/// font_size ≈ atlas ppem, giving padding_texels ≈ outer_extent_screen_pixels.  When the
/// calculated value does not exceed the atlas default, `None` is returned so the atlas uses
/// its own default.
fn style_padding(style: &TextStyle) -> Option<(usize, usize)> {
    let shadow_extent = style.shadow.size + style.shadow.direction.length();
    let outer = style.stroke_out.width
        .max(style.glow_out.size)
        .max(shadow_extent)
        .max(0.0);
    let needed = (outer.ceil() as usize).max(atlas::DEFAULT_PADDING);
    (needed > atlas::DEFAULT_PADDING).then_some((needed, needed))
}
