bitflags::bitflags! {
    /// Text renderer feature flags.
    ///
    /// # Remarks
    /// This struct determines what features to enable during pipeline creation. Each
    /// feature require a separate draw call.
    ///
    /// All styles specified in [`super::TextStyle`] that are not enabled in the feature flags is
    /// ignored.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct Features: u32 {
        const GRADIENT = 1 << 0;
        const STROKE_OUT = 1 << 1;
        const STROKE_OUT_GRADIENT = 1 << 2;
        const STROKE_IN = 1 << 3;
        const STROKE_IN_GRADIENT = 1 << 4;
        const GLOW_OUT = 1 << 5;
        const GLOW_IN = 1 << 6;
        const SHADOW = 1 << 7;
    }
}

impl Features {
    /// Whether any gradient feature is enabled.
    pub fn gradient_enabled(&self) -> bool {
        self.intersects(
            Features::GRADIENT | Features::STROKE_IN_GRADIENT | Features::STROKE_OUT_GRADIENT,
        )
    }

    /// Whether any outer-effect feature is enabled (stroke_out, glow_out, or shadow).
    pub fn has_outer_effects(&self) -> bool {
        self.intersects(Features::STROKE_OUT | Features::GLOW_OUT | Features::SHADOW)
    }
}
