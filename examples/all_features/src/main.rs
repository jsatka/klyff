use std::sync::Arc;

use klyff::{EncoderContext, Features};
use pollster::FutureExt as _;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

fn main() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let event_loop = EventLoop::new().unwrap();
    event_loop.run_app(&mut App::default()).unwrap();
}

// ---------------------------------------------------------------------------
// App state
// ---------------------------------------------------------------------------

#[derive(Default)]
struct App {
    state: Option<State>,
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }
        let window = Arc::new(
            event_loop
                .create_window(Window::default_attributes().with_title("klyff – all features"))
                .unwrap(),
        );
        self.state = Some(State::new(window).block_on());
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
    text_resources: klyff::TextRenderer,
    atlas: klyff::TextureAtlas,
    font_system: klyff::cosmic_text::FontSystem,
    text: klyff::StyledText,
}

impl State {
    async fn new(window: Arc<Window>) -> Self {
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
            present_mode: wgpu::PresentMode::AutoNoVsync,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &surface_config);

        let text_resources =
            klyff::TextRenderer::with_styling(Features::all(), &device, surface_format);
        let atlas = klyff::TextureAtlas::new(&device, klyff::TextureAtlasDescriptor::default());

        let mut font_system = make_font_system();
        let text = build_text(&mut font_system, size.width as f32, size.height as f32);

        Self {
            window,
            device,
            queue,
            surface,
            surface_config,
            text_resources,
            atlas,
            font_system,
            text,
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width.max(1);
        self.surface_config.height = size.height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
        self.text = build_text(&mut self.font_system, size.width as f32, size.height as f32);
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

        self.text_resources.prepare_with_glyph_transform(
            EncoderContext {
                atlas: &mut self.atlas,
                device: &self.device,
                queue: &self.queue,
                cmd_encoder: &mut encoder,
                font_system: &mut self.font_system,
            },
            (self.surface_config.width, self.surface_config.height),
            std::slice::from_ref(&self.text),
            |glyph, positions| {
                let dy = (glyph.glyph_index_in_text as f32 / 5.0).sin() * 100.0;
                for pos in positions {
                    *pos += glam::vec2(0.0, dy);
                }
            },
            |glyph, style| {
                let dc = (glyph.glyph_index_in_text as f32 / 10.0).cos() * 0.5 + 0.5;
                style.color = klyff::GlyphColoring::Solid(klyff::Color::from_rgba(dc, dc, dc, 1.0));
            },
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
                            r: 0.05,
                            g: 0.05,
                            b: 0.05,
                            a: 1.0,
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });

            self.text_resources.render(&mut pass, &self.atlas);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Text setup
// ---------------------------------------------------------------------------

fn make_font_system() -> klyff::cosmic_text::FontSystem {
    let mut db = klyff::fontdb::Database::new();
    db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
    db.load_font_data(include_bytes!("../../../fonts/Allkin-Regular.ttf").to_vec());
    db.load_font_data(include_bytes!("../../../fonts/NotoColorEmoji.ttf").to_vec());
    klyff::cosmic_text::FontSystem::new_with_locale_and_db("en-US".to_string(), db)
}

fn build_text(
    font_system: &mut klyff::cosmic_text::FontSystem,
    width: f32,
    height: f32,
) -> klyff::StyledText {
    use klyff::cosmic_text::{Attrs, Family, Metrics};

    let default_attrs = Attrs::new().family(Family::Name("Open Sans"));
    let region = klyff::Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0);
    let style = klyff::TextStyle {
        // White-to-gold vertical gradient on the fill.
        color: klyff::GlyphColoring::Gradient {
            primary: klyff::Color::WHITE,
            secondary: klyff::Color::from_hex(0xFFCC33),
            direction: glam::vec2(0.0, 1.0),
        },
        // Red outer stroke with a slight orange gradient.
        stroke_out: klyff::Outline {
            color: klyff::GlyphColoring::Gradient {
                primary: klyff::Color::from_rgb(0.9, 0.1, 0.1),
                secondary: klyff::Color::from_rgb(1.0, 0.4, 0.0),
                direction: glam::vec2(0.0, 1.0),
            },
            width: 3.0,
            roundness: 0.5,
        },
        // Thin dark inner stroke for crispness.
        stroke_in: klyff::Outline {
            color: klyff::GlyphColoring::Solid(klyff::Color::from_rgb(0.1, 0.05, 0.0)),
            width: 1.0,
            roundness: 0.5,
        },
        // Soft cyan outer glow.
        glow_out: klyff::Glow {
            color: klyff::GlyphColoring::Solid(klyff::Color::from_rgba(0.0, 0.8, 1.0, 0.6)),
            width: 3.0,
            spread: 0.0,
            roundness: 0.5,
        },
        // Warm inner glow.
        glow_in: klyff::Glow {
            color: klyff::GlyphColoring::Solid(klyff::Color::from_rgba(0.0, 0.8, 0.0, 0.6)),
            width: 3.0,
            spread: 0.0,
            roundness: 0.5,
        },
        // Soft drop shadow offset down-right.
        shadow: klyff::Shadow {
            color: klyff::GlyphColoring::Solid(klyff::Color::from_rgba(0.0, 0.0, 0.0, 0.5)),
            direction: glam::vec2(3.0, 3.0),
            additional_width: 0.0,
            spread: 0.0,
            roundness: 0.5,
        },
        ..Default::default()
    };
    klyff::StyledTextBuilder::new(region, font_system, Metrics::new(72.0, 90.0))
        .push_text("klyff text rendering 💁👌🎍😍 ", &default_attrs, style)
        .finish(font_system, &default_attrs)
}
