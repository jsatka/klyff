use std::sync::Arc;

use pollster::FutureExt as _;
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalSize,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, EventLoop},
    window::{Window, WindowId},
};

fn main() {
    env_logger::init();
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
                .create_window(
                    Window::default_attributes().with_title("klyff – all features"),
                )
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
    text_resources: klyff::TextResources,
    font_system: klyff::cosmic_text::FontSystem,
    text: klyff::Text,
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
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &surface_config);

        let text_resources = klyff::TextResources::with_all_features(
            &device,
            surface_format,
            klyff::TextureAtlasDescriptor::default(),
        );

        let mut font_system = klyff::cosmic_text::FontSystem::new();
        let text = build_text(&mut font_system, size.width as f32, size.height as f32);

        Self {
            window,
            device,
            queue,
            surface,
            surface_config,
            text_resources,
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

        self.text_resources.prepare(
            &self.device,
            &self.queue,
            &mut encoder,
            &mut self.font_system,
            (self.surface_config.width, self.surface_config.height),
            std::iter::once(&self.text),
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

            self.text_resources.render(&mut pass);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Text setup
// ---------------------------------------------------------------------------

fn build_text(
    font_system: &mut klyff::cosmic_text::FontSystem,
    width: f32,
    height: f32,
) -> klyff::Text {
    use klyff::cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};

    let metrics = Metrics::new(72.0, 90.0);
    let mut buffer = Buffer::new(font_system, metrics);
    buffer.set_size(font_system, Some(width), Some(height));
    buffer.set_text(
        font_system,
        "klyff",
        &Attrs::new().family(Family::SansSerif),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(font_system, false);

    let font_id = klyff::FontId(
        font_system
            .db()
            .faces()
            .next()
            .expect("no system fonts found")
            .id,
    );

    klyff::Text {
        text_buffer: buffer,
        region: klyff::Rect {
            min: glam::vec2(40.0, 40.0),
            max: glam::vec2(width - 40.0, height - 40.0),
        },
        scale: 1.0,
        style: klyff::TextStyle {
            font: font_id,
            // White-to-gold vertical gradient on the fill.
            color: klyff::Color(glam::vec4(1.0, 1.0, 1.0, 1.0)),
            gradient: klyff::Gradient {
                second_color: klyff::Color(glam::vec4(1.0, 0.8, 0.2, 1.0)),
                direction: glam::vec2(0.0, 1.0),
            },
            // Red outer stroke with a slight orange gradient.
            stroke_out: klyff::Outline {
                color: klyff::Color(glam::vec4(0.9, 0.1, 0.1, 1.0)),
                gradient: klyff::Gradient {
                    second_color: klyff::Color(glam::vec4(1.0, 0.4, 0.0, 1.0)),
                    direction: glam::vec2(0.0, 1.0),
                },
                width: 0.12,
            },
            // Thin dark inner stroke for crispness.
            stroke_in: klyff::Outline {
                color: klyff::Color(glam::vec4(0.1, 0.05, 0.0, 0.8)),
                gradient: klyff::Gradient::default(),
                width: 0.04,
            },
            // Soft cyan outer glow.
            glow_out: klyff::Glow {
                color: klyff::Color(glam::vec4(0.0, 0.8, 1.0, 0.6)),
                size: 0.35,
                spread: 0.0,
            },
            // Warm inner glow.
            glow_in: klyff::Glow {
                color: klyff::Color(glam::vec4(1.0, 0.95, 0.6, 0.4)),
                size: 0.2,
                spread: 0.1,
            },
            // Soft drop shadow offset down-right.
            shadow: klyff::Shadow {
                color: klyff::Color(glam::vec4(0.0, 0.0, 0.0, 0.7)),
                dir: glam::vec2(0.08, 0.08),
                size: 0.25,
                spread: 0.0,
            },
        },
        per_glyph_effect: None,
    }
}
