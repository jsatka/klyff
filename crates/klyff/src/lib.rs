pub mod atlas;
mod features;
mod pipelines;
mod renderer;
mod text;

pub use atlas::{
    AtlasRegion, AtlasSize, CachedGlyph, FontData, GlyphKey, TextureAtlas, TextureAtlasDescriptor,
    WriteGlyphError,
};
pub use cosmic_text;
pub use features::Features;
pub use fontdb;
pub use pipelines::{
    EffectEncoder, EncoderContext, GlyphEffect, MeshEncoder, MsdfTextPipeline,
    RasterizedTextPipeline, ScreenSizeUniform,
};
pub use renderer::TextRenderer;
pub use text::{
    Color, DecodedGlyph, Glow, GlyphColoring, GlyphMap, GlyphStyleMap, Outline, Rect, Shadow,
    StyledText, StyledTextBuilder, Text, TextStyle,
};
