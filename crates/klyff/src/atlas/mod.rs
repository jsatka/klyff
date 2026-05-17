mod atlas;
mod atlas_retrieve;
mod cache;
mod size;

pub use atlas::{TextureAtlas, TextureAtlasDescriptor};
pub use atlas_retrieve::{AtlasRegion, CachedGlyph, FontData, GlyphKey, WriteGlyphError};
pub use size::AtlasSize;

/// The default pixel per 1em scaling of glyphs in texture atlas.
pub const DEFAULT_PPEM: f32 = 50.;

/// The default padding for each glyph in texture atlas.
pub const DEFAULT_PADDING: usize = 5;

/// Minimum atlas texture size that can be constructed.
pub const MIN_TEXTURE_SIZE: u32 = 256;

/// Unused texels reserved between adjacent glyph allocations, these pixels are never written to.
/// Avoids artifacts around the border of each glyph rect.
const ATLAS_GUTTER: usize = 1;
