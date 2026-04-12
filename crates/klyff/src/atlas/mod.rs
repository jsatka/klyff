mod atlas;
mod atlas_retrieve;
mod cache;
mod size;

pub use atlas::{TextureAtlas, TextureAtlasDescriptor};
pub use atlas_retrieve::{AtlasRegion, CachedGlyph, FontData, GlyphKey, WriteGlyphError};
pub use size::AtlasSize;

const DEFAULT_PPEM: f32 = 50.;
const DEFAULT_PADDING: usize = 5;
const MIN_TEXTURE_SIZE: u32 = 256;
