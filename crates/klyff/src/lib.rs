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
    EncoderContext, GlyphMaterial, MaterialEncoder, MeshEncoder, MsdfTextPipeline,
    RasterizedTextPipeline, ScreenSizeUniform,
};
pub use renderer::TextRenderer;
pub use text::{
    Color, DecodedGlyph, Glow, GlyphColoring, GlyphStyleMap, Outline, Rect, Shadow, StyledText,
    StyledTextBuilder, Text, TextStyle,
};

// TODO: Top level doc
// - High level API
//   - Creation
//   - Features
//   - Note on rasterized text
//   - Styled text
//     - Each features
//     - Low level features
//   - Custom pipeline
//     - Why
//     - Limit, guarantees
//     - How
// - Low level API
//   - Implementation: Layered drawing, GPU vertex layout
//   - Mesh encoder
//   - Material encoder
//     - Why: assign additional styling data for each glyph, decompose into layers
//     - For more customization: roll your own additional vertex buffer similar to this approach
