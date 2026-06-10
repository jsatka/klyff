# Klyff text rendering

<img src="https://img.shields.io/badge/min%20rust-1.91-green.svg" alt="Minimum Rust Version">
<br>
<a href="https://docs.rs/klyff"><img src="https://docs.rs/klyff/badge.svg" alt="docs.rs"></a>
<a href="https://crates.io/crates/klyff"><img src="https://img.shields.io/crates/v/klyff.svg?label=klyff" alt="crates.io"></a>
<br>
<a href="https://docs.rs/klyff_msdf"><img src="https://docs.rs/klyff_msdf/badge.svg" alt="docs.rs"></a>
<a href="https://crates.io/crates/klyff_msdf"><img src="https://img.shields.io/crates/v/klyff_msdf.svg?label=klyff_msdf" alt="crates.io"></a>

Klyff is a text rendering library designed for games with high customization needs, built on [cosmic_text](https://crates.io/crates/cosmic_text) and [wgpu](https://crates.io/crates/wgpu). 

It uses a technique called MSDF (Multi-channel Signed Distance Field), which supports infinite scaling while still retaining sharp corners (as opposed to SDF). MSDF generation is reimplemented in 100% pure Rust, instead of binding to the original [msdfgen](https://github.com/Chlumsky/msdfgen) C++ library.

## Features

- **MSDF-based rendering** - Glyphs scale infinitely without losing sharpness
- **Rich text styling** - Supports outline, glow (inner/outer), and shadow effects
- **Gradient support** - Linear gradients for text fill and effects
- **GPU-accelerated MSDF generation** - Generate distance fields directly on the GPU with wgpu
- **Rasterized glyph fallback** - Colored emoji and bitmap glyphs render correctly
- **Custom glyphs** - Inject application-defined glyphs into text layout
- **Atlas baking** - Pre-generate glyph atlases offline for faster startup
- **Pure Rust** - No C/C++ dependencies for MSDF generation

## Crates

- `klyff` - The main text renderer with high-level and low-level APIs
- `klyff_msdf` - Pure Rust MSDF generation with optional GPU acceleration

## Quick Start

```rust
use klyff::{
    EncoderContext, Rect, StyledTextBuilder, TextRenderer, TextStyle, TextureAtlas,
    TextureAtlasDescriptor,
    cosmic_text::{Attrs, Family, FontSystem, Metrics},
};

// One-time setup
let mut renderer = TextRenderer::new(&device, surface_format);
let mut atlas = TextureAtlas::new(&device, TextureAtlasDescriptor::default());

// Build styled text
let attrs = Attrs::new().family(Family::Name("Open Sans"));
let mut text_builder = StyledTextBuilder::new(
    Rect::from_xywh(0.0, 0.0, 800.0, 600.0),
    &mut font_system,
    Metrics::new(48.0, 60.0));
text_builder.push_text("Hello, world!", &attrs, TextStyle::default());
let text = text_builder.finish(&mut font_system, &attrs);

// Per frame: prepare and render
renderer.prepare(
    EncoderContext {
        atlas: &mut atlas,
        device: &device,
        queue: &queue,
        cmd_encoder: &mut encoder,
        font_system: &mut font_system
    },
    (width, height),
    std::slice::from_ref(&text),
);

let mut pass = encoder.begin_render_pass(&render_pass_descriptor);
renderer.render(&mut pass, &atlas);
```

## Examples

Check out the [examples](./examples) directory:

- `hello_world` - Basic text rendering setup
- `all_features` - Demonstrates styling (outlines, glows, shadows, gradients)
- `custom_pipeline` - Using the low-level API with custom shaders
- `prebaked_atlas` - Offline atlas generation for faster startup

Run an example:
```sh
cargo run -p hello_world
```

## API Layers

### High-level API

Use `TextRenderer` and `StyledText` for quick setup with built-in styling support. Each styling effect (shadow, outline, glow) is rendered as a separate draw call in back-to-front order.

### Low-level API

For custom shaders or advanced use cases:

- `MeshEncoder` - Decodes text into vertex/index buffers and records per-glyph metadata
- `MaterialEncoder` - Produces per-glyph material data (colors, distance ranges, offsets)
- `MsdfTextPipeline` / `RasterizedTextPipeline` - Built-in render pipelines

## License

All source code is licensed under the MIT License.

This repository uses font assets for testing purposes, each under its own license:
- [Allkin](./fonts/LICENSE_Allkin.txt)
- [NotoColorEmoji](./fonts/LICENSE_NotoColorEmoji.txt)
- [NotoSansSC](./fonts/LICENSE_NotoSansSC.txt)
- [OpenSans](./fonts/LICENSE_OpenSans.txt)

These assets are not included in the distributed libraries.
