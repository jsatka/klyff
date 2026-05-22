use cosmic_text::{AttrsOwned, Shaping};

use super::{DecodedGlyph, GlyphMap, Rect, Text, TextStyle};

pub type GlyphStyleMap = Box<dyn Fn(DecodedGlyph, TextStyle) -> TextStyle>;

/// A styled text. Construct one with [`StyledTextBuilder`]
///
/// Each text object may have different styling per span, each span is assigned a metadata
/// index which is propagated through `cosmic_text` attrs onto every [`DecodedGlyph::metadata`]
/// produced from this text. Use [`StyledText::style_at`] to resolve a metadata value back to its
/// [`TextStyle`].
///
/// Note that styles not enabled in [`crate::Features`] are ignored at render time.
pub struct StyledText {
    pub(crate) buf: cosmic_text::Buffer,
    pub(crate) first_style: TextStyle,
    pub(crate) other_style: Vec<TextStyle>,
    pub region: Rect,
    pub scale: f32,
    pub custom_padding: Option<(usize, usize)>,
    pub per_glyph_transform: Option<GlyphMap>,
    /// Screen-space rectangle used to normalise gradient positions. Vertex positions are mapped
    /// so that the rect's top-left corner is `(0, 0)` and its bottom-right corner is `(1, 1)`.
    ///
    /// When `None`, [`StyledText::region`] is used instead. Set this explicitly when multiple
    /// `StyledText` objects should share a single gradient that spans all of them.
    pub gradient_region: Option<Rect>,
    pub per_glyph_styling: Option<GlyphStyleMap>,
}

impl StyledText {
    /// Borrow this styled text as a low-level [`Text`] for [`crate::MeshEncoder::encode`].
    ///
    /// `id` is supplied by the caller (e.g. [`crate::TextRenderer::prepare`] passes the
    /// enumeration index) and surfaces on every produced [`DecodedGlyph::text_id`].
    pub fn as_text(&self, id: u64) -> Text<'_> {
        Text {
            id,
            text_buffer: &self.buf,
            region: self.region,
            scale: self.scale,
            custom_padding: self.custom_padding,
            per_glyph_transform: self.per_glyph_transform.as_deref(),
        }
    }

    /// Resolve a `metadata` value back to its [`TextStyle`].
    pub fn style_at(&self, metadata: usize) -> &TextStyle {
        if metadata == 0 {
            &self.first_style
        } else {
            self.other_style
                .get(metadata - 1)
                .unwrap_or(&self.first_style)
        }
    }

    pub fn styles(&self) -> impl Iterator<Item = &TextStyle> {
        std::iter::once(&self.first_style).chain(self.other_style.iter())
    }

    pub fn buffer(&self) -> &cosmic_text::Buffer {
        &self.buf
    }
}

// TODO: implement more conversion into StyledText

// TODO: This allocates two vecs. Avoidable?
/// Builder for [`StyledText`].
///
/// Spans are pushed via [`StyledTextBuilder::push_text`] (always allocates a new style slot) or
/// [`StyledTextBuilder::push_text_compact`] (reuses an existing slot when the [`TextStyle`]
/// already exists). The first span seeds `first_style`; subsequent unique spans append to
/// `other_style`.
pub struct StyledTextBuilder {
    inner: StyledText,
    spans: Vec<(String, AttrsOwned)>,
    /// All styles indexed by metadata. Split into `first_style` + `other_style` on `finish`.
    styles: Vec<TextStyle>,
}

impl StyledTextBuilder {
    pub fn new(
        region: Rect,
        font_system: &mut cosmic_text::FontSystem,
        metrics: cosmic_text::Metrics,
    ) -> Self {
        let mut buf = cosmic_text::Buffer::new(font_system, metrics);
        buf.set_size(font_system, Some(region.width()), Some(region.height()));
        Self {
            inner: StyledText {
                buf,
                first_style: TextStyle::default(),
                other_style: Vec::new(),
                region,
                scale: 1.0,
                custom_padding: None,
                per_glyph_transform: None,
                gradient_region: None,
                per_glyph_styling: None,
            },
            spans: Vec::new(),
            styles: Vec::new(),
        }
    }

    pub fn scale(mut self, scale: f32) -> Self {
        self.inner.scale = scale;
        self
    }

    pub fn with_gradient_region(mut self, region: Option<Rect>) -> Self {
        self.inner.gradient_region = region;
        self
    }

    pub fn with_per_glyph_styling(mut self, map: Option<GlyphStyleMap>) -> Self {
        self.inner.per_glyph_styling = map;
        self
    }

    pub fn with_per_glyph_transform(mut self, map: Option<GlyphMap>) -> Self {
        self.inner.per_glyph_transform = map;
        self
    }

    /// Append `content` as a new span with its own style slot.
    ///
    /// The span's `cosmic_text::Attrs::metadata` is set to the new style's index, so glyphs from
    /// this span will surface that metadata value on [`DecodedGlyph::metadata`].
    pub fn push_text(
        mut self,
        content: &str,
        attrs: &cosmic_text::Attrs<'_>,
        style: TextStyle,
    ) -> Self {
        let metadata = self.styles.len();
        self.styles.push(style);
        let mut owned = AttrsOwned::new(attrs);
        owned.metadata = metadata;
        self.spans.push((content.to_owned(), owned));
        self
    }

    /// Append `content`, reusing an existing style slot if one with the same [`TextStyle`] is
    /// already present; otherwise behaves like [`StyledTextBuilder::push_text`].
    pub fn push_text_compact(
        mut self,
        content: &str,
        attrs: &cosmic_text::Attrs<'_>,
        style: TextStyle,
    ) -> Self {
        let metadata = match self.styles.iter().position(|s| *s == style) {
            Some(idx) => idx,
            None => {
                let idx = self.styles.len();
                self.styles.push(style);
                idx
            }
        };
        let mut owned = AttrsOwned::new(attrs);
        owned.metadata = metadata;
        self.spans.push((content.to_owned(), owned));
        self
    }

    /// Reserved for future custom-glyph support — currently unimplemented.
    pub fn push_custom_glyph(self, _id: u64) -> Self {
        todo!("custom glyphs are not yet supported")
    }

    /// Finalise the buffer (rich-text layout + shape) and return the [`StyledText`].
    pub fn finish(
        mut self,
        font_system: &mut cosmic_text::FontSystem,
        default_attrs: &cosmic_text::Attrs<'_>,
    ) -> StyledText {
        // Split styles into (first_style, other_style).
        if let Some(first) = self.styles.first().copied() {
            self.inner.first_style = first;
            self.inner.other_style = self.styles[1..].to_vec();
        }

        // Atlas padding must cover the largest outer extent across all styles in the text.
        self.inner.custom_padding = self
            .styles
            .iter()
            .filter_map(style_padding)
            .max_by_key(|(x, _)| *x);

        let owned_default = AttrsOwned::new(default_attrs);
        let spans = self.spans.iter().map(|(s, a)| (s.as_str(), a.as_attrs()));
        self.inner.buf.set_rich_text(
            font_system,
            spans,
            &owned_default.as_attrs(),
            Shaping::Advanced,
            None,
        );
        self.inner.buf.shape_until_scroll(font_system, false);
        self.inner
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
