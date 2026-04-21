//! Integration tests that render text with each feature set enabled and assert
//! no runtime panics occur.

use klyff::{
    Color, Features, Glow, Gradient, Outline, Rect, Shadow, Text, TextRenderer, TextStyle,
    TextureAtlasDescriptor,
};

// ---------------------------------------------------------------------------
// GPU + font setup helpers
// ---------------------------------------------------------------------------

const WIDTH: u32 = 512;
const HEIGHT: u32 = 128;
const SURFACE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

async fn request_device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
    let adapter = instance
        .request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::None,
            compatible_surface: None,
            force_fallback_adapter: false,
        })
        .await
        .ok()?;
    adapter
        .request_device(&wgpu::DeviceDescriptor::default())
        .await
        .ok()
}

fn make_font_system() -> klyff::cosmic_text::FontSystem {
    let mut db = klyff::fontdb::Database::new();
    db.load_font_data(include_bytes!("../../../fonts/OpenSans-Regular.ttf").to_vec());
    klyff::cosmic_text::FontSystem::new_with_locale_and_db("en-US".to_string(), db)
}

fn make_text(font_system: &mut klyff::cosmic_text::FontSystem, style: TextStyle) -> Text {
    use klyff::cosmic_text::{Attrs, Buffer, Family, Metrics, Shaping};

    let metrics = Metrics::new(48.0, 60.0);
    let mut buffer = Buffer::new(font_system, metrics);
    buffer.set_size(font_system, Some(WIDTH as f32), Some(HEIGHT as f32));
    buffer.set_text(
        font_system,
        "klyff",
        &Attrs::new().family(Family::Name("Open Sans")),
        Shaping::Advanced,
        None,
    );
    buffer.shape_until_scroll(font_system, false);

    Text {
        text_buffer: buffer,
        region: Rect::from_xywh(0.0, 0.0, WIDTH as f32, HEIGHT as f32),
        scale: 1.0,
        style,
        per_glyph_effect: None,
        atlas_padding: None,
        gradient_region: None,
    }
}

fn render_frame(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    renderer: &mut TextRenderer,
    font_system: &mut klyff::cosmic_text::FontSystem,
    text: &Text,
    use_stencil: bool,
) {
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("render target"),
        size: wgpu::Extent3d {
            width: WIDTH,
            height: HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: SURFACE_FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&wgpu::TextureViewDescriptor::default());

    let stencil_view = use_stencil.then(|| {
        let tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("klyff stencil texture"),
            size: wgpu::Extent3d {
                width: WIDTH,
                height: HEIGHT,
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
    });

    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());

    renderer.prepare(
        device,
        queue,
        &mut encoder,
        font_system,
        (WIDTH, HEIGHT),
        std::iter::once(text),
    );

    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("render pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                depth_slice: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: stencil_view.as_ref().map(|x| {
                wgpu::RenderPassDepthStencilAttachment {
                    view: x,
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
        renderer.render(&mut pass);
    }

    queue.submit(std::iter::once(encoder.finish()));
    let _ = device.poll(wgpu::PollType::Wait {
        submission_index: None,
        timeout: None,
    });
}

// ---------------------------------------------------------------------------
// Per-feature styles
// ---------------------------------------------------------------------------

fn style_for(features: Features) -> TextStyle {
    TextStyle {
        color: if features.intersects(Features::COLOR | Features::GRADIENT) {
            Color::from_rgb(1.0, 0.5, 0.0)
        } else {
            Color::WHITE
        },
        gradient: Gradient {
            second_color: Color::from_rgb(0.0, 0.5, 1.0),
            direction: glam::vec2(0.0, 1.0),
        },
        stroke_out: Outline {
            color: Color::from_rgb(0.8, 0.0, 0.0),
            gradient: Gradient {
                second_color: Color::from_rgb(1.0, 0.4, 0.0),
                direction: glam::vec2(0.0, 1.0),
            },
            width: 0.1,
        },
        stroke_in: Outline {
            color: Color::from_rgba(0.1, 0.05, 0.0, 0.8),
            gradient: Gradient::default(),
            width: 0.05,
        },
        glow_out: Glow {
            color: Color::from_rgba(0.0, 0.8, 1.0, 0.6),
            size: 0.3,
            spread: 0.0,
        },
        glow_in: Glow {
            color: Color::from_rgba(1.0, 0.95, 0.6, 0.4),
            size: 0.2,
            spread: 0.1,
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.7),
            direction: glam::vec2(0.06, 0.06),
            size: 0.2,
            spread: 0.0,
        },
    }
}

// ---------------------------------------------------------------------------
// Test macro
// ---------------------------------------------------------------------------

macro_rules! render_test {
    ($name:ident, $features:expr) => {
        #[test]
        fn $name() {
            let Some((device, queue)) = pollster::block_on(request_device()) else {
                return;
            };
            let features = $features;
            let mut font_system = make_font_system();
            let text = make_text(&mut font_system, style_for(features));
            let mut renderer = TextRenderer::with_features(
                features,
                &device,
                SURFACE_FORMAT,
                TextureAtlasDescriptor::default(),
            );
            render_frame(
                &device,
                &queue,
                &mut renderer,
                &mut font_system,
                &text,
                false,
            );
        }
    };
}

render_test!(render_empty, Features::empty());
render_test!(render_color, Features::COLOR);
render_test!(render_gradient, Features::GRADIENT);
render_test!(render_stroke_out, Features::STROKE_OUT);
render_test!(
    render_stroke_out_gradient,
    Features::STROKE_OUT | Features::STROKE_OUT_GRADIENT
);
render_test!(render_stroke_in, Features::STROKE_IN);
render_test!(
    render_stroke_in_gradient,
    Features::STROKE_IN | Features::STROKE_IN_GRADIENT
);
render_test!(render_glow_out, Features::GLOW_OUT);
render_test!(render_glow_in, Features::GLOW_IN);
render_test!(render_shadow, Features::SHADOW);
render_test!(render_all, Features::all());

// ---------------------------------------------------------------------------
// Stencil render tests (multi-pass)
// ---------------------------------------------------------------------------

macro_rules! stencil_render_test {
    ($name:ident, $features:expr) => {
        #[test]
        fn $name() {
            let Some((device, queue)) = pollster::block_on(request_device()) else {
                return;
            };
            let features = $features;
            let mut font_system = make_font_system();
            let text = make_text(&mut font_system, style_for(features));
            let mut renderer = TextRenderer::with_stencil_and_features(
                features,
                &device,
                SURFACE_FORMAT,
                TextureAtlasDescriptor::default(),
            );
            render_frame(
                &device,
                &queue,
                &mut renderer,
                &mut font_system,
                &text,
                true,
            );
        }
    };
}

stencil_render_test!(
    render_stroke_out_stencil,
    Features::STROKE_OUT | Features::COLOR
);
stencil_render_test!(
    render_glow_out_stencil,
    Features::GLOW_OUT | Features::COLOR
);
stencil_render_test!(render_shadow_stencil, Features::SHADOW | Features::COLOR);
stencil_render_test!(render_all_stencil, Features::all());
