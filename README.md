# Klyff text rendering

Klyff is a text rendering library designed for games with high customization needs, built on [cosmic_text](https://crates.io/crates/cosmic_text) and [wgpu](https://crates.io/crates/wgpu). 
It uses a technique called MSDF, which supports infinite scaling while still retaining sharp corners (as opposed to SDF). MSDF generation is reimplemented in 100% pure rust, as opposed to binding to the original [msdfgen](https://github.com/Chlumsky/msdfgen) C++ library.

## About

Klyff provides two crates: 
- `klyff_msdf`: A pure rust reimplementation of MSDF generation, with an option to generated and write to atlas directly on the GPU.
- `klyff`: Customizable text renderer, supporting many different text effects such as glow, outline, shadow. Provides a low level API and high level API to support different text rendering needs.

## Examples
(example code)

Check out the [examples](./examples) for the full setup

## License

All source codes are licensed under MIT License.

This repository uses font assets for testing purposes, each under its own license:
- [Allkin](./fonts/LICENSE_Allkin.txt)
- [NotoColorEmoji](./fonts/LICENSE_NotoColorEmoji.txt)
- [NotoSansSC](./fonts/LICENSE_NotoSansSC.txt)
- [OpenSans](./fonts/LICENSE_OpenSans.txt)

These assets are not included in the distributed libraries.
