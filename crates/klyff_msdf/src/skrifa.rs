#[cfg(feature = "skrifa")]
use crate::{FontProvider, ReadGlyphOutlineError, SegmentCollector};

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
    type DrawSettings = (skrifa::prelude::Size, skrifa::prelude::LocationRef<'a>);
    type ReadFontError = skrifa::outline::DrawError;

    fn collect_outline<'collect>(
        &mut self,
        id: Self::GlyphId,
        (size, location): &Self::DrawSettings,
        collector: &mut SegmentCollector<'collect>,
    ) -> Result<(), ReadGlyphOutlineError<Self::ReadFontError>> {
        use skrifa::{MetadataProvider, raw::TableProvider};

        let outlines = self.font.outline_glyphs();
        let font = &self.font;

        let Some(glyph) = outlines.get(id) else {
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
                skrifa::outline::DrawSettings::unhinted(*size, *location),
                collector,
            )
            .map_err(ReadGlyphOutlineError::Other)?;

        Ok(())
    }

    fn length_per_em(&mut self, _id: Self::GlyphId, (size, location): &Self::DrawSettings) -> f32 {
        use skrifa::MetadataProvider;

        self.font.metrics(*size, *location).units_per_em as f32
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
