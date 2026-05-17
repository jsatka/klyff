use std::sync::Arc;

use klyff::Features;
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
    stencil_view: wgpu::TextureView,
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

        let text_resources = klyff::TextRenderer::with_multipass_styling(
            Features::all(),
            &device,
            surface_format,
            wgpu::TextureFormat::Stencil8,
        );
        let atlas = klyff::TextureAtlas::new(&device, klyff::TextureAtlasDescriptor::default());

        let mut font_system = klyff::cosmic_text::FontSystem::new();
        let text = build_text(&mut font_system, size.width as f32, size.height as f32);

        let stencil_view = make_stencil_view(&device, surface_config.width, surface_config.height);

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
            stencil_view,
        }
    }

    fn resize(&mut self, size: PhysicalSize<u32>) {
        self.surface_config.width = size.width.max(1);
        self.surface_config.height = size.height.max(1);
        self.surface.configure(&self.device, &self.surface_config);
        self.text = build_text(&mut self.font_system, size.width as f32, size.height as f32);
        self.stencil_view = make_stencil_view(
            &self.device,
            self.surface_config.width,
            self.surface_config.height,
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

        self.text_resources.prepare(
            &mut self.atlas,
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
                depth_stencil_attachment: Some({
                    let texture_view: &wgpu::TextureView = &self.stencil_view;
                    wgpu::RenderPassDepthStencilAttachment {
                        view: texture_view,
                        depth_ops: None,
                        stencil_ops: Some(wgpu::Operations {
                            load: wgpu::LoadOp::Clear(0),
                            store: wgpu::StoreOp::Discard,
                        }),
                    }
                }),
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

fn make_stencil_view(device: &wgpu::Device, width: u32, height: u32) -> wgpu::TextureView {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("klyff stencil texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Stencil8,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    tex.create_view(&wgpu::TextureViewDescriptor::default())
}

// ---------------------------------------------------------------------------
// Text setup
// ---------------------------------------------------------------------------

fn build_text(
    font_system: &mut klyff::cosmic_text::FontSystem,
    width: f32,
    height: f32,
) -> klyff::StyledText {
    use klyff::cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};

    let metrics = Metrics::new(72.0, 90.0);
    let mut buffer = Buffer::new(font_system, metrics);
    buffer.set_size(font_system, Some(width), Some(height));
    buffer.set_text(
        font_system,
        "klyff text rendering",
        &Attrs::new().family(Family::SansSerif),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(font_system, false);

    let text = klyff::Text::new(
        0,
        buffer,
        klyff::Rect::from_xywh(40.0, 40.0, width - 80.0, height - 80.0),
    );
    let style = klyff::TextStyle {
        // White-to-gold vertical gradient on the fill.
        color: klyff::Color::WHITE,
        gradient: klyff::Gradient {
            second_color: klyff::Color::from_hex(0xFFCC33),
            direction: glam::vec2(0.0, 1.0),
        },
        // Red outer stroke with a slight orange gradient.
        stroke_out: klyff::Outline {
            color: klyff::Color::from_rgb(0.9, 0.1, 0.1),
            gradient: klyff::Gradient {
                second_color: klyff::Color::from_rgb(1.0, 0.4, 0.0),
                direction: glam::vec2(0.0, 1.0),
            },
            width: 3.0,
            roundness: 0.5,
        },
        // Thin dark inner stroke for crispness.
        stroke_in: klyff::Outline {
            color: klyff::Color::from_rgb(0.1, 0.05, 0.0),
            gradient: klyff::Gradient::default(),
            width: 1.0,
            roundness: 0.5,
        },
        // Soft cyan outer glow.
        glow_out: klyff::Glow {
            color: klyff::Color::from_rgba(0.0, 0.8, 1.0, 0.6),
            size: 3.0,
            spread: 0.0,
            roundness: 0.5,
        },
        // Warm inner glow.
        glow_in: klyff::Glow {
            color: klyff::Color::from_rgba(0.0, 0.8, 0.0, 0.6),
            size: 3.0,
            spread: 0.0,
            roundness: 0.5,
        },
        // Soft drop shadow offset down-right.
        shadow: klyff::Shadow {
            color: klyff::Color::from_rgba(0.0, 0.0, 0.0, 0.0),
            direction: glam::vec2(3.0, 3.0),
            size: 0.0,
            spread: 0.0,
            roundness: 0.5,
        },
    };
    klyff::StyledText::new(text, style)
}
