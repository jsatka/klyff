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
//!
//! See [`text::KlyffState`] for the typical setup/update/render pattern, and [`bake`] for
//! atlas baking utilities.

mod bake;
mod text;

use std::sync::Arc;

use pollster::FutureExt as _;
use text::KlyffState;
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

struct State {
    window: Arc<Window>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    surface: wgpu::Surface<'static>,
    surface_config: wgpu::SurfaceConfiguration,

    klyff: KlyffState,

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

        // Create a temporary renderer and font system for atlas baking.
        // These will be moved into KlyffState after atlas setup.
        let mut text_renderer = klyff::TextRenderer::new(&device, surface_format);
        let mut font_system = KlyffState::make_font_system();

        // Load the pre-baked atlas if we have one, otherwise generate and persist it.
        // Both branches are timed so the cost can be compared on screen.
        let paths = bake::CachePaths::resolve();
        log::info!("baked atlas directory: {}", paths.dir.display());
        let (mut atlas, used_baked, elapsed) = bake::load_or_bake_atlas(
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

        let klyff = KlyffState::setup_with_atlas(
            &device,
            surface_format,
            (size.width, size.height),
            atlas,
            text_renderer,
            font_system,
            used_baked,
            load_millis,
        );

        Self {
            window,
            device,
            queue,
            surface,
            surface_config,
            klyff,
            used_baked,
            load_millis,
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width.max(1);
        self.surface_config.height = size.height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
        self.klyff
            .update((size.width, size.height), self.used_baked, self.load_millis);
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

        self.klyff.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            (self.surface_config.width, self.surface_config.height),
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

            self.klyff.render(&mut pass);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}
