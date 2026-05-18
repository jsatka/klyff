use crate::{DecodedGlyph, Rect};

/// A text layout and description of where it is on screen.
///
/// Required as input to lower level API such as [`crate::MeshEncoder`]. Higher level API such as
/// [`crate::TextRenderer`] works with [`crate::StyledText`] instead.
pub struct Text {
    /// Text buffer from cosmic text.
    pub text_buffer: cosmic_text::Buffer,
    /// Region to draw the text in.
    pub region: Rect,
    /// Size scaling of the text object.
    pub scale: f32,
    /// User-supplied identifier. Correlates a [`Text`] with its styling when rendered through
    /// [`TextRenderer`]. Must be unique among the `StyledText`s handed to a single
    /// `prepare` call.
    pub id: u64,
    /// Custom padding in the atlas of each glyph of this text.
    ///
    /// In the glyph atlas, the rectangle region of each glyph is expanded by some padding
    /// compared to the actual glyph's geometry. This adds extra distance information in the
    /// surrounding area of the glyph. Useful for drawing effects like glow or outer stroke.
    pub custom_padding: Option<(usize, usize)>,
    /// Glyph transformation closure, added to support custom effect on each glyph such as text
    /// animation.
    pub per_glyph_transform: Option<GlyphMap>,
}

pub type GlyphMap = Box<dyn Fn(&mut DecodedGlyph)>;

impl Text {
    /// Creates a new instance of [`Text`].
    ///
    /// # Parameters
    /// - `id`: An identifier, all glyphs belonging to this text will receive this id. Allows
    /// downstream to identify which text object each glyphs belong to.
    /// - `text_buffer`: [`cosmic_text::Buffer`] object, defining the text content to draw.
    /// - `region`: The region in screen coordinate (pixel) to draw the text at.
    pub fn new(id: u64, text_buffer: cosmic_text::Buffer, region: Rect) -> Self {
        Self {
            id,
            text_buffer,
            region,
            scale: 1.0,
            custom_padding: None,
            per_glyph_transform: None,
        }
    }

    /// Set the sizing scale of the text. Default is 1.0.
    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    /// Set the custom padding in the atlas of each glyph of this text.
    ///
    /// In the glyph atlas, the rectangle region of each glyph is expanded by some padding
    /// compared to the actual glyph's geometry. This adds extra distance information in the
    /// surrounding area of the glyph. Useful for drawing effects like glow or outer stroke.
    pub fn with_custom_padding(mut self, padding: Option<(usize, usize)>) -> Self {
        self.custom_padding = padding;
        self
    }

    /// Set the glyph transformation closure.
    ///
    /// This is added to support custom effect on each glyph such as text animation.
    pub fn with_per_glyph_transform(mut self, transform: Option<GlyphMap>) -> Self {
        self.per_glyph_transform = transform;
        self
    }
}
