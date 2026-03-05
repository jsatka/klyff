use crate::{Aabb, SegmentCollector};

pub enum ReadGlyphOutlineError<Inner> {
    NotFound,
    ShouldRasterize,
    EmptyGlyph,
    Other(Inner),
}

/// Represents font data sources.
pub trait FontProvider {
    /// Identifier of a single glyph.
    type GlyphId: Clone;

    /// Provider-specific error when font data can not be decoded.
    type ReadFontError;

    /// Get the length in font unit corresponding to 1 em.
    ///
    /// # Parameters
    /// - `id`: Identifier of the glyph, may be used if this provider provides more than one font.
    fn length_per_em(&self, id: Self::GlyphId) -> f32;

    /// Collect the outline of a glyph.
    ///
    /// # Parameters
    /// - `id`: Identifier of the glyph to collect the outline of.
    /// - `settings`: Outline settings.
    /// - `collector`: Outline segment collector. For each segment of the outline, call the
    ///   corresponding method of `collector`.
    ///
    /// # Returns
    /// The bounding box of the glyph in font units, if operation is successful.
    ///
    /// # Errors
    /// - Implementors may error if a glyph is not found, if a glyph doesn't have any outline and
    ///   should be rasterized instead, or any other error when reading font data.
    fn collect_outline<'collect>(
        &self,
        id: Self::GlyphId,
        collector: &mut SegmentCollector<'collect>,
    ) -> Result<Aabb, ReadGlyphOutlineError<Self::ReadFontError>>;
}

#[cfg(feature = "skrifa")]
pub struct SkrifaFontProvider<'a> {
    font: skrifa::FontRef<'a>,
}

#[cfg(feature = "skrifa")]
impl<'a> SkrifaFontProvider<'a> {
    pub fn new(font: skrifa::FontRef<'a>) -> Self {
        Self { font }
    }
}

#[cfg(feature = "skrifa")]
impl<'a> FontProvider for SkrifaFontProvider<'a> {
    type GlyphId = skrifa::GlyphId;
    type ReadFontError = skrifa::outline::DrawError;

    fn collect_outline<'collect>(
        &self,
        id: Self::GlyphId,
        collector: &mut SegmentCollector<'collect>,
    ) -> Result<Aabb, ReadGlyphOutlineError<Self::ReadFontError>> {
        use skrifa::{MetadataProvider, raw::TableProvider};

        let outlines = self.font.outline_glyphs();
        let font = &self.font;

        let (Some(glyph), Some(bound)) = (
            outlines.get(id),
            font.glyph_metrics(
                skrifa::prelude::Size::unscaled(),
                skrifa::prelude::LocationRef::default(),
            )
            .bounds(id),
        ) else {
            if let Ok(colr) = font.colr()
                && (colr.v0_base_glyph(id).is_ok_and(|x| x.is_some())
                    || colr.v1_base_glyph(id).is_ok_and(|x| x.is_some()))
            {
                return Err(ReadGlyphOutlineError::ShouldRasterize);
            }
            if let Ok(svg) = font.svg()
                && svg.glyph_data(id).is_ok_and(|x| x.is_some())
            {
                return Err(ReadGlyphOutlineError::ShouldRasterize);
            }
            if font
                .bitmap_strikes()
                .glyph_for_size(skrifa::prelude::Size::unscaled(), id)
                .is_some()
            {
                return Err(ReadGlyphOutlineError::ShouldRasterize);
            }
            return Err(ReadGlyphOutlineError::NotFound);
        };

        glyph
            .draw(
                skrifa::outline::DrawSettings::unhinted(
                    skrifa::prelude::Size::unscaled(),
                    skrifa::prelude::LocationRef::default(),
                ),
                collector,
            )
            .map_err(ReadGlyphOutlineError::Other)?;

        Ok(Aabb::new(
            bound.x_min,
            bound.y_min,
            bound.x_max,
            bound.y_max,
        ))
    }

    fn length_per_em(&self, _id: Self::GlyphId) -> f32 {
        use skrifa::MetadataProvider;

        self.font
            .metrics(
                skrifa::prelude::Size::unscaled(),
                skrifa::prelude::LocationRef::default(),
            )
            .units_per_em as f32
    }
}

#[cfg(feature = "skrifa")]
impl skrifa::outline::OutlinePen for SegmentCollector<'_> {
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
