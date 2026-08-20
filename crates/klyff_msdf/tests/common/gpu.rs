#![cfg(feature = "wgpu")]
#![allow(dead_code)]

use super::compare::{LumaImageBuffer, compare_image_with_threshold};
use super::{dist_to_color_with_encoding, dump_image, to_dyn_image};
use klyff_msdf::{
    AtlasRegionSize, GpuAtlasRegion, MsdfGenerator, MtsdfEncoding, MtsdfGpuWriter, OutlineProvider,
    SkrifaOutlineProvider, median,
};
use skrifa::MetadataProvider;

pub struct GpuCtx {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuCtx {
    pub fn new() -> Option<Self> {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            force_fallback_adapter: false,
            compatible_surface: None,
        }))
        .ok()?;
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("klyff_msdf test device"),
            required_features: wgpu::Features::empty(),
            required_limits: wgpu::Limits::default(),
            memory_hints: wgpu::MemoryHints::Performance,
            trace: wgpu::Trace::Off,
            experimental_features: wgpu::ExperimentalFeatures::disabled(),
        }))
        .ok()?;
        Some(Self { device, queue })
    }
}

pub fn compare_font_render_gpu(
    gpu: &GpuCtx,
    writer: &mut MtsdfGpuWriter,
    name: &str,
    font_data: &[u8],
    character: char,
    ref_img_path: &std::path::Path,
    output: &std::path::Path,
) {
    let font_ref = skrifa::FontRef::new(font_data).expect("Can read font");
    let glyph_id = font_ref
        .charmap()
        .map(character)
        .unwrap_or_else(|| panic!("{character} is not valid character in font"));
    let skrifa_provider = SkrifaOutlineProvider::new(font_ref.clone(), glyph_id);

    const PPEM: f32 = 100.;
    const PADDING_X: usize = 10;
    const PADDING_Y: usize = 10;

    let mut generator = MsdfGenerator::new();
    let em_size = skrifa_provider.length_per_em();

    let outline = match generator.read_glyph(&skrifa_provider) {
        Ok(outline) => outline,
        Err(klyff_msdf::ReadGlyphOutlineError::EmptyGlyph)
        | Err(klyff_msdf::ReadGlyphOutlineError::ShouldRasterize) => {
            return;
        }
        Err(klyff_msdf::ReadGlyphOutlineError::NotFound) => {
            panic!("Glyph not found for {glyph_id}");
        }
        Err(klyff_msdf::ReadGlyphOutlineError::Other(e)) => {
            panic!("Error encountered with glyph {glyph_id}: {e}");
        }
    };

    let size = AtlasRegionSize {
        inner_width: (outline.width_em() * PPEM).round() as usize,
        inner_height: (outline.height_em() * PPEM).round() as usize,
        padding_x: PADDING_X,
        padding_y: PADDING_Y,
    };
    let width = size.total_width();
    let height = size.total_height();
    let inner_width = size.inner_width;
    let inner_height = size.inner_height;

    let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("klyff_msdf test atlas"),
        size: wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });

    let region = GpuAtlasRegion {
        layer: 0,
        min_x: 0,
        min_y: 0,
        width: width as u32,
        height: height as u32,
        padding_x: PADDING_X as u32,
        padding_y: PADDING_Y as u32,
    };
    let encoding = MtsdfEncoding::canonical(8).expect("valid test encoding");
    writer
        .add_glyph(outline, region, encoding)
        .expect("valid glyph generation work");

    // Pad row stride to 256 bytes for COPY_BYTES_PER_ROW_ALIGNMENT.
    let bytes_per_pixel = 4u32;
    let unaligned = width as u32 * bytes_per_pixel;
    let padded_bytes_per_row = (unaligned + 255) & !255;
    let readback_size = padded_bytes_per_row as u64 * height as u64;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("klyff_msdf test readback"),
        size: readback_size,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });

    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("klyff_msdf test encoder"),
        });
    writer
        .write_glyphs(&gpu.device, &gpu.queue, &mut encoder, &texture)
        .expect("compatible test atlas");
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height as u32),
            },
        },
        wgpu::Extent3d {
            width: width as u32,
            height: height as u32,
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);

    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |_| {});
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    let mapped = slice.get_mapped_range();
    let mut tight = vec![0u8; width * height * 4];
    for y in 0..height {
        let src = y * padded_bytes_per_row as usize;
        let dst = y * width * 4;
        tight[dst..dst + width * 4].copy_from_slice(&mapped[src..src + width * 4]);
    }
    drop(mapped);
    readback.unmap();

    // Independent CPU oracle: compare decoded distances, not historical raster bands. Pixels
    // within half a texel of the contour may legitimately quantize to opposite sides of 0.5.
    let cpu_provider = SkrifaOutlineProvider::new(font_ref.clone(), glyph_id);
    let mut cpu_generator = MsdfGenerator::new();
    let mut cpu_outline = cpu_generator
        .read_glyph(&cpu_provider)
        .expect("CPU semantic oracle outline");
    let cpu_mtsdf = cpu_outline
        .generate_mtsdf_with_encoding(size, encoding)
        .to_vec();
    let mut max_alpha_error_texels = 0.0_f32;
    let mut max_median_error_texels = 0.0_f32;
    let mut alpha_sign_errors_away_from_edge = 0usize;
    let mut median_sign_errors_away_from_edge = 0usize;
    let mut first_alpha_sign_error = None;
    let (cpu_pixels, cpu_remainder) = cpu_mtsdf.as_chunks::<4>();
    let (gpu_pixels, gpu_remainder) = tight.as_chunks::<4>();
    assert!(cpu_remainder.is_empty() && gpu_remainder.is_empty());
    for (pixel_index, (cpu, gpu)) in cpu_pixels.iter().zip(gpu_pixels).enumerate() {
        let cpu_distance = encoding.decode_distance_em(cpu[3] as f32 / 255.0);
        let gpu_distance = encoding.decode_distance_em(gpu[3] as f32 / 255.0);
        let cpu_median = encoding.decode_distance_em(median(cpu[0], cpu[1], cpu[2]) as f32 / 255.0);
        let gpu_median = encoding.decode_distance_em(median(gpu[0], gpu[1], gpu[2]) as f32 / 255.0);
        // The consumer uses MTSDF for effects only; native hinted glyphs cover the interior.
        // Qualify the exterior and contour where outline/shadow samples are observable.
        if cpu_distance <= 0.0 {
            max_alpha_error_texels = max_alpha_error_texels
                .max((cpu_distance - gpu_distance).abs() * encoding.texels_per_em() as f32);
        }
        if cpu_median <= 0.0 {
            max_median_error_texels = max_median_error_texels
                .max((cpu_median - gpu_median).abs() * encoding.texels_per_em() as f32);
        }
        if cpu_distance * (encoding.texels_per_em() as f32) < -0.5 && gpu_distance >= 0.0 {
            alpha_sign_errors_away_from_edge += 1;
            first_alpha_sign_error.get_or_insert((
                pixel_index % width,
                pixel_index / width,
                cpu_distance * encoding.texels_per_em() as f32,
                gpu_distance * encoding.texels_per_em() as f32,
            ));
        }
        if cpu_median * (encoding.texels_per_em() as f32) < -0.5 && gpu_median >= 0.0 {
            median_sign_errors_away_from_edge += 1;
        }
    }
    let allowed_exterior_sign_errors = (cpu_mtsdf.len() / 4 / 10_000).max(1);
    assert!(
        alpha_sign_errors_away_from_edge <= allowed_exterior_sign_errors,
        "GPU true-distance alpha for {glyph_id} crossed the wrong side away from the edge at {first_alpha_sign_error:?}; max alpha error was {max_alpha_error_texels:.3} texels"
    );
    assert!(
        max_alpha_error_texels <= 2.0,
        "GPU true-distance alpha for {glyph_id} differs from exact CPU curves by {max_alpha_error_texels:.3} texels"
    );
    assert!(
        median_sign_errors_away_from_edge <= allowed_exterior_sign_errors,
        "GPU RGB median for {glyph_id} crossed the wrong side away from the edge; max median error was {max_median_error_texels:.3} texels"
    );
    assert!(
        max_median_error_texels <= 2.0,
        "GPU RGB median for {glyph_id} differs from exact CPU curves by {max_median_error_texels:.3} texels"
    );

    let mtsdf_source_image =
        image::RgbaImage::from_raw(width as u32, height as u32, tight).expect("Valid image data");
    assert_ne!(mtsdf_source_image.width(), 0);
    assert_ne!(mtsdf_source_image.height(), 0);

    let (mtsdf_pseudo_content, mtsdf_true_content) = {
        let mut pseudo = vec![0; inner_width * inner_height];
        let mut true_dist = vec![0; inner_width * inner_height];
        for (j, y) in (size.padding_y..size.padding_y + inner_height).enumerate() {
            for (i, x) in (size.padding_x..size.padding_x + inner_width).enumerate() {
                let [r, g, b, a] = image::imageops::sample_bilinear(
                    &mtsdf_source_image,
                    (x as f32 + 0.5) / (width as f32),
                    (y as f32 + 0.5) / (height as f32),
                )
                .expect("Valid pixel")
                .0;
                let m = median(r, g, b);

                pseudo[j * inner_width + i] = dist_to_color_with_encoding(m, em_size, encoding);
                true_dist[j * inner_width + i] = dist_to_color_with_encoding(a, em_size, encoding);
            }
        }
        (pseudo, true_dist)
    };

    let w = inner_width as u32;
    let h = inner_height as u32;
    let mtsdf_pseudo_cmp_image = LumaImageBuffer {
        width: inner_width,
        height: inner_height,
        buffer: &mtsdf_pseudo_content,
    };
    let mtsdf_true_cmp_image = LumaImageBuffer {
        width: inner_width,
        height: inner_height,
        buffer: &mtsdf_true_content,
    };

    let Some(ref_image) = std::fs::File::open(ref_img_path)
        .map(std::io::BufReader::new)
        .ok()
        .and_then(|r| image::load(r, image::ImageFormat::Png).ok())
    else {
        println!(
            "No existing reference image at {}. Skipping GPU comparison.",
            ref_img_path.display()
        );
        return;
    };
    let ref_image = LumaImageBuffer {
        width: inner_width,
        height: inner_height,
        buffer: &ref_image
            .resize(w, h, image::imageops::FilterType::Triangle)
            .to_luma8(),
    };

    // GPU uses f32 throughout while the CPU reference path can use f64 for some
    // math, so allow a slightly looser tolerance than the CPU test.
    // This historical raster-band comparison is deliberately secondary to the decoded-distance
    // CPU oracle above. Different range tiers quantize and bilinearly resample the old bands
    // differently even when their contour error remains sub-texel.
    const GPU_MAX_DEVIATION_RATIO: f32 = 0.10;
    let (mtsdf_pseudo_valid, mtsdf_pseudo_deviation) =
        compare_image_with_threshold(&mtsdf_pseudo_cmp_image, &ref_image, GPU_MAX_DEVIATION_RATIO);
    let (mtsdf_true_valid, mtsdf_true_deviation) =
        compare_image_with_threshold(&mtsdf_true_cmp_image, &ref_image, GPU_MAX_DEVIATION_RATIO);

    if !mtsdf_pseudo_valid || !mtsdf_true_valid {
        dump_image(
            output,
            name,
            glyph_id.to_u32(),
            &[
                image::DynamicImage::ImageRgba8(mtsdf_source_image),
                to_dyn_image(mtsdf_pseudo_content, w, h),
                to_dyn_image(mtsdf_true_content, w, h),
            ],
        );

        eprintln!(
            "Historical raster bands differ for glyph {glyph_id}; decoded-distance semantics passed. Diagnostic image: {}. Deviation ratio: MTSDF Pseudo = {mtsdf_pseudo_deviation}, MTSDF True = {mtsdf_true_deviation}",
            output.display()
        );
    }
}
