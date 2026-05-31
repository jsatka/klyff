//! Atlas pre-baking and loading utilities.
//!
//! This module handles:
//! - Loading a previously baked atlas from disk
//! - Generating and persisting a new atlas with all printable ASCII glyphs
//! - Managing cache paths for the baked atlas files

use std::path::PathBuf;
use std::time::{Duration, Instant};

use klyff::atlas::skrifa::MetadataProvider;
use klyff::{
    AtlasSize, BakedAtlas, FontData, GlyphKey, TextureAtlas, TextureAtlasDescriptor, fontdb,
};

const ATLAS_SIZE: u32 = 1024;

/// Load the baked atlas from `path` if it exists and is valid, otherwise generate the ASCII
/// atlas, save it to `path`, and return it.
///
/// The returned [`Duration`] is the time spent on whichever path was taken, and the `bool`
/// is `true` when the baked atlas was loaded from disk.
pub fn load_or_bake_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut klyff::TextRenderer,
    font_system: &mut klyff::cosmic_text::FontSystem,
    paths: &CachePaths,
    force_rebake: bool,
) -> (TextureAtlas, bool, Duration) {
    if !force_rebake && paths.meta.exists() && paths.pixels.exists() {
        let start = Instant::now();
        match load_baked_atlas(device, queue, font_system, paths) {
            Ok(atlas) => return (atlas, true, start.elapsed()),
            Err(e) => log::warn!(
                "failed to load baked atlas from {} ({e}); regenerating",
                paths.dir.display()
            ),
        }
    }

    let start = Instant::now();
    let atlas = bake_ascii_atlas(device, queue, renderer, font_system, paths);
    (atlas, false, start.elapsed())
}

/// Read a [`BakedAtlas`] off disk and reconstruct the [`TextureAtlas`] from it.
///
/// The two halves are stored separately (see [`bake_ascii_atlas`]): the small metadata as JSON,
/// the atlas's content as binary blob.
fn load_baked_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    font_system: &mut klyff::cosmic_text::FontSystem,
    paths: &CachePaths,
) -> Result<TextureAtlas, Box<dyn std::error::Error>> {
    let state = serde_json::from_slice(&std::fs::read(&paths.meta)?)?;
    let texture_data = std::fs::read(&paths.pixels)?;
    let baked = BakedAtlas {
        texture_data,
        state,
    };
    let atlas = TextureAtlas::from_baked(device, queue, font_system.db(), baked)?;
    Ok(atlas)
}

/// Generate every printable ASCII glyph into a fresh atlas, then bake and persist it.
fn bake_ascii_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut klyff::TextRenderer,
    font_system: &mut klyff::cosmic_text::FontSystem,
    paths: &CachePaths,
) -> TextureAtlas {
    let mut descriptor = TextureAtlasDescriptor {
        initial_size: AtlasSize::SingleLayer {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
        },
        max_size: Some(AtlasSize::SingleLayer {
            width: ATLAS_SIZE,
            height: ATLAS_SIZE,
        }),
        ..Default::default()
    };
    descriptor.allow_grow = false;
    let mut atlas = TextureAtlas::new(device, descriptor);

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("atlas pre-bake generation"),
    });

    let face = font_system
        .db()
        .faces()
        .find(|face| face.post_script_name.contains("OpenSans"))
        .expect("can find Open Sans font");
    let face_id = face.id;
    let face_index = face.index;
    let font = font_system
        .get_font(face_id, fontdb::Weight::NORMAL)
        .unwrap();
    let font_data = FontData::new(font, face_index);

    for printable_ascii in (0x20u8..=0x7e).map(|b| b as char) {
        let glyph_id = font_data
            .skrifa()
            .expect("valid font data")
            .charmap()
            .map(printable_ascii)
            .expect("character is in font");
        let glyph = GlyphKey::new(face_id, 40.0, glyph_id.to_u32() as u16);
        atlas
            .retrieve_or_generate_glyph(
                glyph,
                &font_data,
                renderer.msdf_generator(),
                None,
                (device, queue, &mut encoder),
            )
            .expect("can generate glyph");
    }

    // Important: If you do not call this, then on a rebaking run, the saved atlas will be empty,
    // resulting in subsequent non-rebaking run showing empty glyphs.
    atlas.write_glyphs(device, queue, &mut encoder);

    // Submit and wait so the glyphs are actually written into the texture before we read it back.
    queue.submit(std::iter::once(encoder.finish()));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("poll device for glyph generation");

    // Read the populated atlas back and persist it.
    match atlas.bake(device, queue, font_system.db()) {
        Ok(baked) => {
            if let Err(e) = save_baked_atlas(&baked, paths) {
                log::error!("failed to write baked atlas: {e}");
            } else {
                log::info!(
                    "baked atlas written to {} ({:.1} MiB pixels + {} B metadata)",
                    paths.dir.display(),
                    baked.texture_data.len() as f64 / (1024.0 * 1024.0),
                    serde_json::to_vec(&baked.state)
                        .map(|v| v.len())
                        .unwrap_or(0),
                );
            }
        }
        Err(e) => log::error!("failed to bake atlas: {e}"),
    }

    atlas
}

fn save_baked_atlas(
    baked: &BakedAtlas,
    paths: &CachePaths,
) -> Result<(), Box<dyn std::error::Error>> {
    std::fs::write(&paths.meta, serde_json::to_vec(&baked.state)?)?;
    std::fs::write(&paths.pixels, &baked.texture_data)?;
    Ok(())
}

/// Paths to the cached baked atlas files.
pub struct CachePaths {
    pub dir: PathBuf,
    pub meta: PathBuf,
    pub pixels: PathBuf,
}

impl CachePaths {
    /// Location for the baked atlas files within the project's target directory.
    pub fn resolve() -> Self {
        let dir = PathBuf::from("target/tmp/prebaked_atlas_example");
        let _ = std::fs::create_dir_all(&dir);
        CachePaths {
            meta: dir.join("ascii_open_sans_atlas.meta.json"),
            pixels: dir.join("ascii_open_sans_atlas.pixels.bin"),
            dir,
        }
    }
}
