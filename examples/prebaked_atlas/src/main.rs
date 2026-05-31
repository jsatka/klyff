//! Pre-baking the glyph atlas.
//!
//! Generating MSDF glyphs is not free: every glyph has to be rasterized into a distance field on
//! the GPU the first time it is seen. For a known, fixed character set you can pay that cost ahead
//! of time, and persist the result with the `serde` feature:
//!
//! - [`TextureAtlas::bake`] reads the populated atlas back from the GPU into a serializable
//!   [`BakedAtlas`].
//! - [`TextureAtlas::from_baked`] reconstructs the atlas from that snapshot without regenerating a
//!   single glyph.
//!
//! This example bakes the entire printable ASCII set in Open Sans into a file in the user's cache
//! directory. On the first run it finds no baked atlas, so it generates and saves one. On every
//! run after that it loads the pre-baked atlas straight from disk.
//!
//! Run it twice to see the difference:
//! ```text
//! cargo run -p prebaked_atlas              # first run: bakes and saves
//! cargo run -p prebaked_atlas              # second run: loads the baked atlas
//! cargo run -p prebaked_atlas -- --rebake  # force regeneration
//! ```

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use klyff::atlas::skrifa::MetadataProvider;
use klyff::{
    AtlasSize, BakedAtlas, EncoderContext, FontData, GlyphKey, TextureAtlas, TextureAtlasDescriptor,
};
use pollster::FutureExt as _;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info"))
        .filter(Some("wgpu_hal"), log::LevelFilter::Warn)
        .init();

    let force_rebake = std::env::args().any(|arg| arg == "--rebake");

    let event_loop = EventLoop::new().unwrap();
    event_loop
        .run_app(&mut App {
            force_rebake,
            state: None,
        })
        .unwrap();
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

struct App {
    force_rebake: bool,
    state: Option<State>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("klyff – pre-baked atlas"))
                .unwrap(),
        );
        self.state = Some(State::new(window, self.force_rebake).block_on());
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        let Some(state) = self.state.as_mut() else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => state.resize(size),
            WindowEvent::RedrawRequested => {
                state.window.request_redraw();
                match state.render() {
                    Ok(()) => {}
                    Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                        let size = state.window.inner_size();
                        state.resize(size);
                    }
                    Err(wgpu::SurfaceError::OutOfMemory | wgpu::SurfaceError::Other) => {
                        event_loop.exit();
                    }
                    Err(wgpu::SurfaceError::Timeout) => {}
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------------
// GPU state
// ---------------------------------------------------------------------------

struct State {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,

    text_renderer: klyff::TextRenderer,
    atlas: klyff::TextureAtlas,
    font_system: klyff::cosmic_text::FontSystem,
    text: klyff::StyledText,

    // What happened at startup, surfaced on screen.
    used_baked: bool,
    load_millis: f64,
}

impl State {
    async fn new(window: Arc<Window>, force_rebake: bool) -> Self {
        let size = window.inner_size();

        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::PRIMARY,
            ..Default::default()
        });

        let surface = instance.create_surface(Arc::clone(&window)).unwrap();

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::None,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .unwrap();

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .unwrap();

        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| f.is_srgb())
            .copied()
            .unwrap_or(surface_caps.formats[0]);

        let surface_config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &surface_config);

        let mut text_renderer = klyff::TextRenderer::new(&device, surface_format);
        let mut font_system = {
            // Only Open Sans is loaded, so the bake/load font translation (keyed by PostScript name) is
            // unambiguous.
            let mut db = klyff::fontdb::Database::new();
            db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
            klyff::cosmic_text::FontSystem::new_with_locale_and_db("en-US".to_string(), db)
        };

        // Load the pre-baked atlas if we have one, otherwise generate and persist it.
        // Both branches are timed so the cost can be compared on screen.
        let paths = CachePaths::resolve();
        log::info!("baked atlas directory: {}", paths.dir.display());
        let (mut atlas, used_baked, elapsed) = load_or_bake_atlas(
            &device,
            &queue,
            &mut text_renderer,
            &mut font_system,
            &paths,
            force_rebake,
        );
        let load_millis = elapsed.as_secs_f64() * 1000.0;
        log::info!(
            "atlas ready in {load_millis:.2} ms ({})",
            if used_baked {
                "loaded from disk"
            } else {
                "generated this run"
            }
        );

        // Freezes the atlas. From now on the atlas serves cached glyphs but never generates, allocates,
        // evicts or grows.
        atlas.freeze();

        let text = build_text(
            &mut font_system,
            size.width as f32,
            size.height as f32,
            used_baked,
            load_millis,
        );

        Self {
            window,
            device,
            queue,
            surface,
            surface_config,
            text_renderer,
            atlas,
            font_system,
            text,
            used_baked,
            load_millis,
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width.max(1);
        self.surface_config.height = size.height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
        self.text = build_text(
            &mut self.font_system,
            size.width as f32,
            size.height as f32,
            self.used_baked,
            self.load_millis,
        );
    }

    fn render(&mut self) -> Result<(), wgpu::SurfaceError> {
        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("render encoder"),
            });

        self.text_renderer.prepare(
            EncoderContext {
                atlas: &mut self.atlas,
                device: &self.device,
                queue: &self.queue,
                cmd_encoder: &mut encoder,
                font_system: &mut self.font_system,
            },
            (self.surface_config.width, self.surface_config.height),
            std::slice::from_ref(&self.text),
        );

        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("render pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: 0.07,
                            g: 0.07,
                            b: 0.09,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            self.text_renderer.render(&mut pass, &self.atlas);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Atlas pre-baking
// ---------------------------------------------------------------------------

const ATLAS_SIZE: u32 = 1024;

/// Load the baked atlas from `path` if it exists and is valid, otherwise generate the ASCII
/// atlas, save it to `path`, and return it. The returned [`Duration`] is the time spent on
/// whichever path was taken, and the `bool` is `true` when the baked atlas was loaded from disk.
fn load_or_bake_atlas(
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
    // `BakedAtlas`'s fields are public precisely so the texture can be stored on its own.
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
        .get_font(face_id, klyff::fontdb::Weight::NORMAL)
        .unwrap();
    let font_data = FontData::new(font, face_index);

    for printable_ascii in (0x20u8..=0x7e).map(|b| b as char) {
        let glyph_id = font_data
            .skrifa()
            .expect("valid font data")
            .charmap()
            .map(printable_ascii)
            .expect("character is in font");
        // Font size is only relevant for rasterized glyphs. We can use whatever.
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
    //
    // Baking the atlas returns both the metadata (packing state + glyph cache) - which implements serde,
    // and the atlas content as raw pixels.
    //
    // You can serialize both of these however you want. Here, the metadata is serialized with
    // serde_json and the binary blob is written as is into a .bin file.
    fn save_baked_atlas(
        baked: &BakedAtlas,
        paths: &CachePaths,
    ) -> Result<(), Box<dyn std::error::Error>> {
        std::fs::write(&paths.meta, serde_json::to_vec(&baked.state)?)?;
        std::fs::write(&paths.pixels, &baked.texture_data)?;
        Ok(())
    }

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

struct CachePaths {
    dir: PathBuf,
    meta: PathBuf,
    pixels: PathBuf,
}
impl CachePaths {
    /// Persistent, per-user location for the baked atlas files.
    ///
    /// Uses the platform cache directory (`%LOCALAPPDATA%` on Windows, `$XDG_CACHE_HOME` or
    /// `~/.cache` elsewhere), falling back to the temp dir. Kept dependency-free on purpose.
    pub fn resolve() -> Self {
        let base = if cfg!(windows) {
            std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
        } else {
            std::env::var_os("XDG_CACHE_HOME")
                .map(PathBuf::from)
                .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        }
        .unwrap_or_else(std::env::temp_dir);

        let dir = base.join("klyff").join("prebaked_atlas_example");
        let _ = std::fs::create_dir_all(&dir);
        CachePaths {
            meta: dir.join("ascii_open_sans_atlas.meta.json"),
            pixels: dir.join("ascii_open_sans_atlas.pixels.bin"),
            dir,
        }
    }
}

// ---------------------------------------------------------------------------
// Text setup
// ---------------------------------------------------------------------------

/// On-screen report plus a showcase line rendered out of the (frozen) atlas. Every character used
/// here is part of the baked ASCII set, so nothing needs runtime generation.
fn build_text(
    font_system: &mut klyff::cosmic_text::FontSystem,
    width: f32,
    height: f32,
    used_baked: bool,
    load_millis: f64,
) -> klyff::StyledText {
    use klyff::cosmic_text::{Attrs, Family, Metrics};

    let status = if used_baked {
        "Loaded the pre-baked atlas from disk.".to_string()
    } else {
        "No baked atlas found - generated and saved it this run.\nRun again to load it from disk."
            .to_string()
    };

    let body = format!(
        "Klyff pre-baked atlas demo\nOpen Sans, full printable ASCII set.\n\n\
        {status}\n\n\
        Atlas ready in {load_millis:.2} ms.\n\n\
        Glyphs that are not baked in the atlas are ignored: こんにちは！",
    );

    use klyff::cosmic_text::FeatureTag;
    // Standard ligatures (liga), contextual ligatures (clig), and discretionary ligatures (dlig).
    let mut features = klyff::cosmic_text::FontFeatures::new();
    features.disable(FeatureTag::new(b"liga"));
    features.disable(FeatureTag::new(b"clig"));
    features.disable(FeatureTag::new(b"dlig"));

    let attrs = Attrs::new()
        .family(Family::Name("Open Sans"))
        .font_features(features);
    klyff::StyledTextBuilder::new(
        klyff::Rect::from_xywh(
            40.0,
            40.0,
            (width - 80.0).max(1.0),
            (height - 80.0).max(1.0),
        ),
        font_system,
        Metrics::new(30.0, 40.0),
    )
    .push_text(&body, &attrs, klyff::TextStyle::default())
    .finish(font_system, &attrs)
}
