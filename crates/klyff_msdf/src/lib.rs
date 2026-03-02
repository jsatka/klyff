mod bvh;
mod generator;
mod math_curve;
mod math_segment;
mod msdf;
mod polygon_clipping;
mod segment;
mod skrifa;
mod traits;

pub use generator::MsdfGenerator;
pub use math_segment::Aabb;
pub use msdf::median;
pub use segment::SegmentCollector;
pub use traits::{FontProvider, GlyphRect, GlyphSize, ReadGlyphOutlineError, TextureWriter};

#[cfg(feature = "skrifa")]
pub use skrifa::SkrifaFontProvider;
