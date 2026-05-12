use crate::{Glyph, Rect};

/// A text layout and description of where it is on screen.
///
/// Required as input to lower level API such as [`MeshEncoder`]. Higher level API such as
/// [`TextRenderer`] works with [`StyledText`] instead.
pub struct Text {
    pub(crate) text_buffer: cosmic_text::Buffer,
    pub(crate) region: Rect,
    pub(crate) scale: f32,
    /// User-supplied identifier. Correlates a [`Text`] with its styling when rendered through
    /// [`TextRenderer`]. Must be unique among the `StyledText`s handed to a single
    /// `prepare` call.
    pub(crate) id: u64,
    pub(crate) custom_padding: Option<(usize, usize)>,
    pub(crate) per_glyph_transform: Option<GlyphMap>,
}

pub type GlyphMap = Box<dyn Fn(Glyph) -> Glyph>;

impl Text {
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

    pub fn with_scale(mut self, scale: f32) -> Self {
        self.scale = scale;
        self
    }

    pub fn with_custom_padding(mut self, padding: Option<(usize, usize)>) -> Self {
        self.custom_padding = padding;
        self
    }

    pub fn with_per_glyph_transform(mut self, transform: Option<GlyphMap>) -> Self {
        self.per_glyph_transform = transform;
        self
    }

    pub fn text_buffer(&self) -> &cosmic_text::Buffer {
        &self.text_buffer
    }

    pub fn region(&self) -> Rect {
        self.region
    }

    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn custom_padding(&self) -> Option<(usize, usize)> {
        self.custom_padding
    }

    pub fn per_glyph_transform(&self) -> Option<&GlyphMap> {
        self.per_glyph_transform.as_ref()
    }

    pub fn text_buffer_mut(&mut self) -> &mut cosmic_text::Buffer {
        &mut self.text_buffer
    }

    pub fn region_mut(&mut self) -> &mut Rect {
        &mut self.region
    }

    pub fn scale_mut(&mut self) -> &mut f32 {
        &mut self.scale
    }

    pub fn id_mut(&mut self) -> &mut u64 {
        &mut self.id
    }

    pub fn custom_padding_mut(&mut self) -> &mut Option<(usize, usize)> {
        &mut self.custom_padding
    }

    pub fn per_glyph_transform_mut(&mut self) -> Option<&mut GlyphMap> {
        self.per_glyph_transform.as_mut()
    }
}
