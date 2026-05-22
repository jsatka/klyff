use cosmic_text::{AttrsOwned, Shaping};

use super::{Rect, TextStyle};

/// A glyph that has been processed during [`crate::MeshEncoder::encode`] and is available for
/// [`crate::EffectEncoder`]s to iterate over in a second pass.
#[derive(Clone, Copy)]
#[non_exhaustive]
pub struct DecodedGlyph {
    pub em_size: f32,
    /// Identifier of the [`Text`] this glyph was produced from. Mirrors [`Text::id`].
    pub text_id: u64,
    /// Per-attr-block metadata propagated from the source `cosmic_text::Attrs::metadata(..)`.
    /// Identifies which attr block within a text the glyph belongs to. Index `0` selects
    /// [`StyledText::first_style`], `N >= 1` selects [`StyledText::other_style`]`[N-1]`.
    pub metadata: usize,
    pub glyph_index_in_text: usize,
    pub total_glyphs_in_text: usize,
    pub glyph_rect: Rect,
    pub text_rect: Rect,
}

pub type GlyphMap = Box<dyn Fn(&mut DecodedGlyph)>;

/// A low-level view of a text laid out into a [`cosmic_text::Buffer`], suitable for
/// [`crate::MeshEncoder::encode`].
///
/// Borrows its buffer from an owner (typically a [`StyledText`]). Identifies the text with `id`
/// (text-level) and propagates per-attr [`cosmic_text::Attrs::metadata`] onto each
/// [`DecodedGlyph::metadata`] for downstream style routing.
#[derive(Clone, Copy)]
pub struct Text<'a> {
    pub id: u64,
    pub text_buffer: &'a cosmic_text::Buffer,
    pub region: Rect,
    pub scale: f32,
    pub custom_padding: Option<(usize, usize)>,
    pub per_glyph_transform: Option<&'a dyn Fn(&mut DecodedGlyph)>,
}
