use std::{collections::HashSet, sync::Arc};

use klyff_msdf::MsdfGenerator;
use skrifa::MetadataProvider;

use crate::{FontId, Rect, cache::Cache};

const DEFAULT_PPEM: f32 = 50.;
const DEFAULT_PADDING: usize = 5;
const MIN_TEXTURE_SIZE: u32 = 256;

/// Dynamic texture atlas that contains computed glyph bitmaps or distance fields.
///
/// Each glyph is stored either a distance field, or rasterized bitmap in the atlas.
pub struct TextureAtlas {
    bind_group: wgpu::BindGroup,

    texture: wgpu::Texture,
    sampler: wgpu::Sampler,
    allocators: Vec<etagere::BucketedAtlasAllocator>,
    cache: Cache<GlyphCacheKey, GlyphCacheValue>,
    empty_glyphs: HashSet<(FontId, skrifa::GlyphId)>,

    current_size: wgpu::Extent3d,
    max_size: wgpu::Extent3d,
    ppem: f32,
    padding_x: usize,
    padding_y: usize,
    allow_grow: bool,
    retain_glyphs_frame_duration: u64,
}
#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
struct GlyphCacheKey {
    font: FontId,
    font_size: Option<u32>,
    id: skrifa::GlyphId,
}
#[derive(Debug, Clone, Copy)]
struct GlyphCacheValue {
    region: AtlasRegion,
    em_size: f32,
    /// Bounding box in em units, relative to the pen origin / baseline.
    /// X: left = pen origin. Y: positive is above baseline (font convention, Y-up).
    bounds_em: Rect,
    alloc_id: etagere::AllocId,
}

/// Size of [`TextureAtlas`].
///
/// The size can either be one single layer with arbitrary size, or multiple layer, each with
/// maximum allowed texture size by the device.
pub enum AtlasSize {
    FirstLayer { width: u32, height: u32 },
    MaxLayerSize { layer_count: u32 },
}

/// Descriptor for how to initialize a [`TextureAtlas`].
#[non_exhaustive]
pub struct TextureAtlasDescriptor {
    /// Initial size of the atlas. Will be clamped to maximum allowed texture size by the device.
    pub initial_size: AtlasSize,
    /// Maximum size the atlas can grow to. Will be clamped to maximum texture size allowed by the device.
    /// If set to None then the maximum size allowed by the device will be used.
    pub max_size: Option<AtlasSize>,
    /// Whether to allow growing the atlas.
    pub allow_grow: bool,
    /// The minimum number of frame to retain an unused glyph before it's removed from atlas.
    /// Glyphs are only removed when the atlas runs out of space, this configuration guarantees
    /// all glyphs are alive for some duration.
    pub retain_glyphs_frame_duration: u64,
}
impl Default for TextureAtlasDescriptor {
    fn default() -> Self {
        Self {
            initial_size: AtlasSize::MaxLayerSize { layer_count: 1 },
            max_size: None,
            allow_grow: true,
            retain_glyphs_frame_duration: 0,
        }
    }
}

#[derive(Debug, Clone, Copy, Hash, PartialEq, Eq)]
pub struct GlyphKey {
    pub font: FontId,
    pub font_size: u32,
    pub id: u16,
}

/// The cached glyph info, directing how to render the glyph.
#[derive(Default, Debug, Clone, Copy)]
pub enum CachedGlyph {
    /// Contains nothing, no need to render at all.
    #[default]
    EmptyGlyph,
    /// Glyph was rasterzied as colored bitmaps.
    Rasterized {
        region: AtlasRegion,
        /// Glyph bounding box in em units, relative to the pen origin / baseline.
        /// X: left = pen origin. Y: positive is above baseline (font convention, Y-up).
        bounds_em: Rect,
    },
    /// Glyph has a distance field.
    DistanceField {
        region: AtlasRegion,
        em_size: f32,
        /// Glyph bounding box in em units, relative to the pen origin / baseline.
        /// X: left = pen origin. Y: positive is above baseline (font convention, Y-up).
        bounds_em: Rect,
    },
}

#[derive(Debug, Clone, Copy)]
pub struct AtlasRegion {
    pub layer: u32,
    pub min_x: u32,
    pub min_y: u32,
    pub width: u32,
    pub height: u32,
    pub padding_x: u32,
    pub padding_y: u32,
}

impl AtlasRegion {
    pub fn inner_x(&self) -> u32 {
        self.min_x + self.padding_x
    }
    pub fn inner_y(&self) -> u32 {
        self.min_y + self.padding_y
    }
    pub fn inner_width(&self) -> u32 {
        self.width - self.padding_x * 2
    }
    pub fn inner_height(&self) -> u32 {
        self.height - self.padding_y * 2
    }
}

pub struct FontData {
    pub font: Arc<cosmic_text::Font>,
    pub face_index: u32,
}

impl FontData {
    fn skrifa(&self) -> Option<skrifa::FontRef<'_>> {
        skrifa::FontRef::from_index(self.font.data(), self.face_index).ok()
    }

    fn swash(&self) -> Option<swash::FontRef<'_>> {
        swash::FontRef::from_index(&self.font.data(), self.face_index as usize)
    }
}

impl TextureAtlas {
    pub fn new(device: &wgpu::Device, descriptor: TextureAtlasDescriptor) -> Self {
        let max_size = device.limits().max_texture_dimension_2d;
        let max_layer_count = device.limits().max_texture_array_layers;
        let size = match descriptor.initial_size {
            AtlasSize::FirstLayer { width, height } => wgpu::Extent3d {
                width: width.clamp(MIN_TEXTURE_SIZE, max_size),
                height: height.clamp(MIN_TEXTURE_SIZE, max_size),
                depth_or_array_layers: 1,
            },
            AtlasSize::MaxLayerSize { layer_count } => wgpu::Extent3d {
                width: max_size,
                height: max_size,
                depth_or_array_layers: layer_count.clamp(1, max_layer_count),
            },
        };
        let allocators = (0..size.depth_or_array_layers)
            .map(|_| {
                etagere::BucketedAtlasAllocator::new(etagere::size2(
                    size.width as i32,
                    size.height as i32,
                ))
            })
            .collect();

        let mut usage = wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING;
        if descriptor.allow_grow {
            usage |= wgpu::TextureUsages::COPY_SRC;
        }
        let (texture, sampler) = create_texture(device, size, usage);
        let bind_group = Self::create_bind_group(device, &texture, &sampler);

        let max_size = descriptor
            .max_size
            .map(|s| match s {
                AtlasSize::FirstLayer { width, height } => wgpu::Extent3d {
                    width: width.clamp(MIN_TEXTURE_SIZE, max_size),
                    height: height.clamp(MIN_TEXTURE_SIZE, max_size),
                    depth_or_array_layers: 1,
                },
                AtlasSize::MaxLayerSize { layer_count } => wgpu::Extent3d {
                    width: max_size,
                    height: max_size,
                    depth_or_array_layers: layer_count.clamp(1, max_layer_count),
                },
            })
            .unwrap_or(wgpu::Extent3d {
                width: max_size,
                height: max_size,
                depth_or_array_layers: max_layer_count,
            });

        Self {
            texture,
            sampler,
            allocators,
            empty_glyphs: Default::default(),
            cache: Cache::new(),
            current_size: size,
            max_size,
            ppem: DEFAULT_PPEM,
            padding_x: DEFAULT_PADDING,
            padding_y: DEFAULT_PADDING,
            allow_grow: descriptor.allow_grow,
            retain_glyphs_frame_duration: descriptor.retain_glyphs_frame_duration,
            bind_group,
        }
    }

    /// Returns the bind group layout that all atlas bind groups must conform to.
    ///
    /// Binding 0 — `texture_2d_array<f32>`: the atlas texture array.
    /// Binding 1 — `sampler`: a filtering sampler for the atlas.
    ///
    /// This layout is the same regardless of atlas size and can therefore be
    /// created once and shared across rendering pipelines.
    pub fn bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("klyff atlas bind group layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        multisampled: false,
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        })
    }

    fn create_bind_group(
        device: &wgpu::Device,
        texture: &wgpu::Texture,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            label: Some("klyff atlas texture view"),
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("klyff atlas bind group"),
            layout: &Self::bind_group_layout(device),
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(&sampler),
                },
            ],
        })
    }

    pub fn start_of_frame(&mut self) {
        self.cache.new_tick();
    }

    pub fn retrieve_or_generate_glyph(
        &mut self,
        key: GlyphKey,
        font: &FontData,
        generator: &mut MsdfGenerator,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<CachedGlyph, WriteGlyphError> {
        if self.empty_glyphs.contains(&(key.font, key.id.into())) {
            return Ok(CachedGlyph::EmptyGlyph);
        }

        let sized_key = GlyphCacheKey {
            font_size: Some(key.font_size),
            font: key.font,
            id: key.id.into(),
        };
        let unsized_key = GlyphCacheKey {
            font_size: None,
            font: key.font,
            id: key.id.into(),
        };

        if let Some(v) = self.cache.get(&unsized_key) {
            return Ok(CachedGlyph::DistanceField {
                region: v.region,
                em_size: v.em_size,
                bounds_em: v.bounds_em,
            });
        }
        if let Some(v) = self.cache.get(&sized_key) {
            return Ok(CachedGlyph::Rasterized {
                region: v.region,
                bounds_em: v.bounds_em,
            });
        }

        let Some(font_ref) = font.skrifa() else {
            return Err(WriteGlyphError::InvalidFontData);
        };

        let em_size = font_ref
            .metrics(
                skrifa::prelude::Size::unscaled(),
                skrifa::prelude::LocationRef::default(),
            )
            .units_per_em as f32;

        match generator.read_glyph(&klyff_msdf::SkrifaOutlineProvider::new(
            font_ref,
            key.id.into(),
        )) {
            Ok(mut outline) => {
                let width_em = outline.width_em();
                let height_em = outline.height_em();
                let bounds_em = Rect {
                    min: glam::vec2(outline.min_x_em(), outline.min_y_em()),
                    max: glam::vec2(
                        outline.min_x_em() + width_em,
                        outline.min_y_em() + height_em,
                    ),
                };
                let inner_width = (width_em * self.ppem).round() as usize;
                let inner_height = (height_em * self.ppem).round() as usize;
                let width = inner_width + self.padding_x * 2;
                let height = inner_height + self.padding_y * 2;

                let (region, alloc_id) = self
                    .try_allocate(
                        device,
                        encoder,
                        (width, height),
                        (self.padding_x, self.padding_y),
                    )
                    .ok_or_else(|| WriteGlyphError::OutOfAtlasSpace)?;
                self.cache.insert(
                    unsized_key,
                    GlyphCacheValue {
                        region,
                        em_size,
                        bounds_em,
                        alloc_id,
                    },
                );

                let bytes = outline.generate_mtsdf(klyff_msdf::AtlasRegionSize {
                    width,
                    height,
                    padding_x: self.padding_x,
                    padding_y: self.padding_y,
                });

                log::trace!(
                    "Atlas: Allocating glyph ID={} at x={}, y={}, w={}, h={}, layer={}",
                    key.id,
                    region.min_x as u32,
                    region.min_y as u32,
                    width as u32,
                    height as u32,
                    region.layer
                );
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: region.min_x as u32,
                            y: region.min_y as u32,
                            z: region.layer,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width as u32 * 4),
                        rows_per_image: Some(height as u32),
                    },
                    wgpu::Extent3d {
                        width: width as u32,
                        height: height as u32,
                        depth_or_array_layers: 1,
                    },
                );

                Ok(CachedGlyph::DistanceField {
                    region,
                    em_size,
                    bounds_em,
                })
            }
            Err(klyff_msdf::ReadGlyphOutlineError::ShouldRasterize) => {
                let Some(swash_ref) = font.swash() else {
                    log::warn!("Glyph {key:?} can not be rasterized: invalid swash font data.");
                    self.empty_glyphs.insert((key.font, key.id.into()));
                    return Ok(CachedGlyph::EmptyGlyph);
                };
                let mut context = swash::scale::ScaleContext::new();
                let Some(image) = context
                    .builder(swash_ref)
                    .size(key.font_size as f32 / 10.)
                    .build()
                    .scale_color_bitmap(key.id, swash::scale::StrikeWith::BestFit)
                else {
                    log::warn!("Glyph {key:?} can not be rasterized.");
                    self.empty_glyphs.insert((key.font, key.id.into()));
                    return Ok(CachedGlyph::EmptyGlyph);
                };
                let width = image.placement.width as usize;
                let height = image.placement.height as usize;
                let rasterize_size = key.font_size as f32 / 10.0;
                let bounds_em = Rect {
                    min: glam::vec2(
                        image.placement.left as f32 / rasterize_size,
                        (image.placement.top as i32 - height as i32) as f32 / rasterize_size,
                    ),
                    max: glam::vec2(
                        (image.placement.left as i32 + width as i32) as f32 / rasterize_size,
                        image.placement.top as f32 / rasterize_size,
                    ),
                };

                let (region, alloc_id) = self
                    .try_allocate(device, encoder, (width, height), (width, height))
                    .ok_or_else(|| WriteGlyphError::OutOfAtlasSpace)?;
                self.cache.insert(
                    unsized_key,
                    GlyphCacheValue {
                        region,
                        em_size,
                        bounds_em,
                        alloc_id,
                    },
                );

                log::trace!(
                    "Atlas: Allocating glyph ID={} at x={}, y={}, w={}, h={}, layer={}",
                    key.id,
                    region.min_x as u32,
                    region.min_y as u32,
                    width as u32,
                    height as u32,
                    region.layer
                );
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &self.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: region.min_x as u32,
                            y: region.min_y as u32,
                            z: region.layer,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &image.data,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width as u32 * 4),
                        rows_per_image: Some(height as u32),
                    },
                    wgpu::Extent3d {
                        width: width as u32,
                        height: height as u32,
                        depth_or_array_layers: 1,
                    },
                );

                Ok(CachedGlyph::Rasterized { region, bounds_em })
            }
            Err(klyff_msdf::ReadGlyphOutlineError::NotFound) => {
                log::warn!("Glyph {key:?} is not found in font");
                self.empty_glyphs.insert((key.font, key.id.into()));
                Ok(CachedGlyph::EmptyGlyph)
            }
            Err(klyff_msdf::ReadGlyphOutlineError::EmptyGlyph) => {
                self.empty_glyphs.insert((key.font, key.id.into()));
                Ok(CachedGlyph::EmptyGlyph)
            }
            Err(klyff_msdf::ReadGlyphOutlineError::Other(e)) => {
                Err(WriteGlyphError::GetOutlineError(e))
            }
        }
    }

    fn try_allocate(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        (width, height): (usize, usize),
        (padding_x, padding_y): (usize, usize),
    ) -> Option<(AtlasRegion, etagere::AllocId)> {
        loop {
            for (layer, allocator) in self.allocators.iter_mut().enumerate() {
                if let Some(allocation) =
                    allocator.allocate(etagere::size2(width as i32, height as i32))
                {
                    return Some((
                        AtlasRegion {
                            layer: layer as u32,
                            min_x: allocation.rectangle.min.x as u32,
                            min_y: allocation.rectangle.min.y as u32,
                            width: width as u32,
                            height: height as u32,
                            padding_x: padding_x as u32,
                            padding_y: padding_y as u32,
                        },
                        allocation.id,
                    ));
                }
            }

            let current_tick = self.cache.current_tick();
            let removable_lru = self
                .cache
                .peek_lru()
                .and_then(|(lru_key, lru_glyph, lru_tick)| {
                    (lru_tick + self.retain_glyphs_frame_duration < current_tick)
                        .then_some((*lru_key, *lru_glyph))
                });

            if let Some((lru_key, v)) = removable_lru {
                self.cache.remove(&lru_key);
                self.allocators[v.region.layer as usize].deallocate(v.alloc_id);
            } else if !self.allow_grow || self.current_size == self.max_size {
                return None;
            } else {
                let usage = self.texture.usage();
                let old_size = self.current_size;
                self.current_size = grow_size(self.current_size, self.max_size);
                log::trace!(
                    "Growing texture size from {old_size:?} to {:?}",
                    self.current_size
                );
                let (new_texture, new_sampler) = create_texture(device, self.current_size, usage);
                let new_bind_group = Self::create_bind_group(device, &new_texture, &new_sampler);

                encoder.copy_texture_to_texture(
                    self.texture.as_image_copy(),
                    new_texture.as_image_copy(),
                    self.texture.size(),
                );

                self.texture = new_texture;
                self.sampler = new_sampler;
                self.bind_group = new_bind_group;
                for allocator in self.allocators.iter_mut() {
                    allocator.grow(etagere::size2(
                        self.current_size.width as i32,
                        self.current_size.height as i32,
                    ));
                }
            }
        }
    }

    pub fn atlas_size(&self) -> (u32, u32) {
        (self.texture.width(), self.texture.height())
    }

    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }
}

fn grow_size(size: wgpu::Extent3d, max_size: wgpu::Extent3d) -> wgpu::Extent3d {
    if size.depth_or_array_layers > 1
        || (size.width == max_size.width && size.height == max_size.height)
    {
        wgpu::Extent3d {
            depth_or_array_layers: (size.depth_or_array_layers + 1)
                .min(max_size.depth_or_array_layers),
            ..max_size
        }
    } else {
        let width = 1 << (f32::log2(size.width as f32).round() as u64 + 1);
        let height = 1 << (f32::log2(size.height as f32).round() as u64 + 1);
        wgpu::Extent3d {
            width: width.min(max_size.width),
            height: height.min(max_size.height),
            depth_or_array_layers: 1,
        }
    }
}

fn create_texture(
    device: &wgpu::Device,
    size: wgpu::Extent3d,
    usage: wgpu::TextureUsages,
) -> (wgpu::Texture, wgpu::Sampler) {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Klyff atlas"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[wgpu::TextureFormat::Rgba8Unorm],
    });

    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Klyff atlas sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (texture, sampler)
}

#[derive(Debug)]
pub enum WriteGlyphError {
    OutOfAtlasSpace,
    InvalidFontData,
    GetOutlineError(skrifa::outline::DrawError),
}

impl std::fmt::Display for WriteGlyphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WriteGlyphError::OutOfAtlasSpace => write!(f, "Atlas has ran out of space"),
            WriteGlyphError::InvalidFontData => write!(f, "Font data could not be parsed"),
            WriteGlyphError::GetOutlineError(draw_error) => {
                write!(f, "Could not read outline of glyph: {draw_error}")
            }
        }
    }
}
impl std::error::Error for WriteGlyphError {}

#[cfg(test)]
mod test {
    use super::grow_size;

    #[test]
    fn grow_width_and_height() {
        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 512,
                    height: 512,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1
            }
        );

        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 450,
                    height: 450,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1
            }
        );

        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 600,
                    height: 600,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 1024,
                height: 1024,
                depth_or_array_layers: 1
            }
        );
    }

    #[test]
    fn grow_to_two_layers() {
        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 2
            }
        );
    }

    #[test]
    fn clamped_to_max_size() {
        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 1040,
                    height: 1040,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1
            }
        );

        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 2000,
                    height: 2000,
                    depth_or_array_layers: 1
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                }
            ),
            wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 1
            }
        );
    }

    #[test]
    fn clamped_to_max_layer() {
        assert_eq!(
            grow_size(
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                },
                wgpu::Extent3d {
                    width: 2048,
                    height: 2048,
                    depth_or_array_layers: 128
                },
            ),
            wgpu::Extent3d {
                width: 2048,
                height: 2048,
                depth_or_array_layers: 128
            },
        );
    }
}
