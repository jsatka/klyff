mod font;
mod generator;
mod gpu;
mod math_curve;
mod math_segment;
mod msdf;
mod polygon_clipping;
mod segment;
mod segment_soa;

pub use font::{OutlineProvider, ReadGlyphOutlineError};
pub use generator::{AtlasRegionSize, MsdfGenerator, MsdfPixelFormat};
pub use math_segment::Aabb;
pub use msdf::median;
pub use segment::SegmentCollector;

#[cfg(feature = "skrifa")]
pub use font::SkrifaOutlineProvider;
#[cfg(feature = "skrifa")]
pub use skrifa;

#[cfg(feature = "wgpu")]
pub use gpu::{AtlasRegion as GpuAtlasRegion, MtsdfGpuWriter};

// TODO: TOP LEVEL DOC
// - How to use
//   - CPU
//   - GPU
// - Feature flags
// - Non-font / non-skrifa
