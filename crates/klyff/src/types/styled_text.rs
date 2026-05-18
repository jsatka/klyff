use crate::DecodedGlyph;

use super::{Rect, Text, TextStyle};

/// A text with styling.
///
/// Note that styles that are not enabled in [`crate::Features`] are ignored.
pub struct StyledText {
    pub(crate) text: Text,
    pub(crate) style: TextStyle,
    /// Screen-space rectangle used to normalise gradient positions.  Vertex positions are mapped
    /// so that the rect's top-left corner is `(0, 0)` and its bottom-right corner is `(1, 1)`.
    ///
    /// When `None`, `text.region` is used instead.  Set this explicitly when multiple
    /// `StyledText` objects should share a single gradient that spans all of them.
    pub(crate) gradient_region: Option<Rect>,
    pub(crate) per_glyph_styling: Option<GlyphStyleMap>,
}

pub type GlyphStyleMap = Box<dyn Fn(DecodedGlyph, TextStyle) -> TextStyle>;

impl StyledText {
    /// Creates a new styled text.
    pub fn new(text: Text, style: TextStyle) -> Self {
        let padding = style_padding(&style);
        let mut text = text;
        text.custom_padding = padding;
        Self {
            text,
            style,
            gradient_region: None,
            per_glyph_styling: None,
        }
    }

    /// Sets the gradient region of the text.
    ///
    /// If set to none, the gradient region is interpreted as the glyph's region itself, i.e. each
    /// text has the full gradient range.
    ///
    /// If you want the same smooth gradient over multiple text instances, define the gradient
    /// region as the bounding box of all of them.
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

    /// Modify the style of this text.
    ///
    /// Unlike other fields, direct &mut access is disallowed, since internally this keeps track of
    /// the custom atlas padding necessary for the styling.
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
            per_glyph_styling: None,
        }
    }
}

/// Compute the atlas padding (in texels) required to render all outer effects in `style`.
///
/// Outer effects (stroke_out, glow_out, shadow) extend beyond the glyph boundary, so the
/// MSDF atlas needs enough border to encode those distances. The conversion assumes
/// font_size ≈ atlas ppem, giving padding_texels ≈ outer_extent_screen_pixels. When the
/// calculated value does not exceed the atlas default, `None` is returned so the atlas uses
/// its own default.
fn style_padding(style: &TextStyle) -> Option<(usize, usize)> {
    let needed = f32::max(
        style.stroke_out.width + style.glow_out.width,
        style.shadow.additional_width,
    )
    .ceil() as usize;
    (needed > crate::atlas::DEFAULT_PADDING).then_some((needed, needed))
}
