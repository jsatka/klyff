mod bvh;
mod font;
mod generator;
mod math_curve;
mod math_segment;
mod msdf;
mod polygon_clipping;
mod segment;

pub use font::{FontProvider, ReadGlyphOutlineError};
pub use generator::{AtlasRegionSize, MsdfGenerator};
pub use math_segment::Aabb;
pub use msdf::median;
pub use segment::SegmentCollector;

#[cfg(feature = "skrifa")]
pub use font::SkrifaFontProvider;
#[cfg(feature = "skrifa")]
pub use skrifa;
