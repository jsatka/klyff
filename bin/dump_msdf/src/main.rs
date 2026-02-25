use image::GenericImage;
use klyff_msdf::{
    FontProvider, GlyphRect, MsdfGenerator, SkrifaFontProvider, TextureWriter, median,
};
use skrifa::MetadataProvider;

struct MsdfTexture {
    ppem: f32,
    data: Vec<u8>,
    rect: klyff_msdf::GlyphRect,
}
impl MsdfTexture {
    fn clear(&mut self) {
        self.data.clear();
        self.rect = GlyphRect::default();
    }
}

impl TextureWriter for MsdfTexture {
    fn pixels_per_em(&self) -> f32 {
        self.ppem
    }

    fn allocate_glyph(&mut self, width: usize, height: usize) -> klyff_msdf::GlyphRect {
        klyff_msdf::GlyphRect {
            min_x: 0,
            min_y: 0,
            max_x: width + 20,
            max_y: height + 20,
            padding_x: 10,
            padding_y: 10,
        }
    }

    fn write_to_texture(&mut self, data: &[u8], rect: klyff_msdf::GlyphRect) {
        self.data = data.to_vec();
        self.rect = rect;
    }
}

use std::path::PathBuf;
xflags::xflags! {
    cmd dump {
        optional -f,--from from_glyphid: u32
        optional -t,--to to_glyphid: u32
        repeated font_paths: PathBuf
        required -o,--out output_path: PathBuf
    }
}
fn main() {
    let flag = Dump::from_env_or_exit();
    for font_path in flag.font_paths {
        let name = font_path
            .file_stem()
            .and_then(|x| x.to_str())
            .unwrap_or("unknown");
        let font_bytes = match std::fs::read(&font_path) {
            Ok(x) => x,
            Err(e) => {
                eprintln!("Could not read font file: {e}");
                return;
            }
        };

        test_render_with_font(name, &font_bytes, &flag.out, flag.from, flag.to);
    }
}

fn test_render_with_font(
    name: &str,
    font_data: &[u8],
    output: &std::path::Path,
    from: Option<u32>,
    to: Option<u32>,
) {
    let font_ref = skrifa::FontRef::new(font_data).expect("Can read font");
    let skrifa_provider = SkrifaFontProvider::new(font_ref.clone());

    const PPEM: f32 = 100.;
    let mut generator = MsdfGenerator::new();

    let mut msdf_writer = MsdfTexture {
        ppem: PPEM,
        data: vec![],
        rect: klyff_msdf::GlyphRect::default(),
    };
    let mut mtsdf_writer = MsdfTexture {
        ppem: PPEM,
        data: vec![],
        rect: klyff_msdf::GlyphRect::default(),
    };

    let mut swash_context = swash::scale::ScaleContext::new();
    let mut swash_scaler = swash_context
        .builder(swash::FontRef::from_index(font_data, 0).expect("Can read font"))
        .size(PPEM)
        .build();
    let sources = [swash::scale::Source::Outline];

    for (glyph_id, _) in font_ref.outline_glyphs().iter() {
        if from.is_some_and(|from| glyph_id.to_u32() < from)
            || to.is_some_and(|to| glyph_id.to_u32() > to)
        {
            continue;
        }

        let Some(swash_image) = swash::scale::Render::new(&sources)
            .format(swash::zeno::Format::Alpha)
            .render(&mut swash_scaler, glyph_id.to_u32() as u16)
        else {
            continue;
        };
        let em_size = skrifa_provider.length_per_em(glyph_id, &());

        assert!(
            matches!(swash_image.content, swash::scale::image::Content::Mask),
            "Swash should rasterize to 8-bit mask bitmap"
        );

        msdf_writer.clear();
        match generator.generate_msdf(&skrifa_provider, glyph_id, (), &mut msdf_writer) {
            Ok(_) => {}
            Err(klyff_msdf::ReadGlyphOutlineError::ShouldRasterize) => {}
            Err(klyff_msdf::ReadGlyphOutlineError::NotFound) => {
                panic!("Glyph not found for {glyph_id}");
            }
            Err(klyff_msdf::ReadGlyphOutlineError::Other(e)) => {
                panic!("Error encountered with glyph {glyph_id}: {e}");
            }
        }

        mtsdf_writer.clear();
        match generator.generate_mtsdf(&skrifa_provider, glyph_id, (), &mut mtsdf_writer) {
            Ok(_) => {}
            Err(klyff_msdf::ReadGlyphOutlineError::ShouldRasterize) => {}
            Err(klyff_msdf::ReadGlyphOutlineError::NotFound) => {
                panic!("Glyph not found for {glyph_id}");
            }
            Err(klyff_msdf::ReadGlyphOutlineError::Other(e)) => {
                panic!("Error encountered with glyph {glyph_id}: {e}");
            }
        }

        let rect = msdf_writer.rect;
        let width = rect.max_x - rect.min_x;
        let height = rect.max_y - rect.min_y;
        let inner_width = swash_image.placement.width as usize;
        let inner_height = swash_image.placement.height as usize;

        let mut contour_image = image::RgbImage::new(width as u32, height as u32);
        generator
            .dbg_contour()
            .for_each(|(fromx, fromy, tox, toy, c)| {
                line_wu(
                    (fromx as f32, fromy as f32),
                    (tox as f32, toy as f32),
                    c,
                    |x, y, c| {
                        if x >= width as u32 || y >= height as u32 {
                            return;
                        }
                        contour_image.put_pixel(x, height as u32 - y - 1, image::Rgb(c))
                    },
                );
            });

        let msdf_source_image = image::RgbImage::from_raw(
            width as u32,
            height as u32,
            std::mem::take(&mut msdf_writer.data),
        )
        .expect("Valid image data");
        if msdf_source_image.width() == 0 || msdf_source_image.height() == 0 {
            continue;
        }
        let mtsdf_source_image = image::RgbaImage::from_raw(
            width as u32,
            height as u32,
            std::mem::take(&mut mtsdf_writer.data),
        )
        .expect("Valid image data");
        if mtsdf_source_image.width() == 0 || mtsdf_source_image.height() == 0 {
            continue;
        }

        let msdf_image = {
            let mut data = vec![0; inner_width * inner_height];
            for (j, y) in (rect.min_y + rect.padding_y..rect.max_y - rect.padding_y).enumerate() {
                for (i, x) in (rect.min_x + rect.padding_x..rect.max_x - rect.padding_x).enumerate()
                {
                    let [r, g, b] = image::imageops::sample_bilinear(
                        &msdf_source_image,
                        (x as f32 + 0.5) / (width as f32),
                        (y as f32 + 0.5) / (height as f32),
                    )
                    .expect("Valid pixel")
                    .0;
                    let m = median(r, g, b);
                    data[j * inner_width + i] = dist_to_color(m, em_size);
                }
            }

            to_dyn_image(data, inner_width as u32, inner_height as u32)
        };

        let (mtsdf_pseudo_image, mtsdf_true_image) = {
            let mut pseudo = vec![0; inner_width * inner_height];
            let mut true_dist = vec![0; inner_width * inner_height];
            for (j, y) in (rect.min_y + rect.padding_y..rect.max_y - rect.padding_y).enumerate() {
                for (i, x) in (rect.min_x + rect.padding_x..rect.max_x - rect.padding_x).enumerate()
                {
                    let [r, g, b, a] = image::imageops::sample_bilinear(
                        &mtsdf_source_image,
                        (x as f32 + 0.5) / (width as f32),
                        (y as f32 + 0.5) / (height as f32),
                    )
                    .expect("Valid pixel")
                    .0;
                    let m = median(r, g, b);

                    pseudo[j * inner_width + i] = dist_to_color(m, em_size);
                    true_dist[j * inner_width + i] = dist_to_color(a, em_size);
                }
            }

            (
                to_dyn_image(pseudo, inner_width as u32, inner_height as u32),
                to_dyn_image(true_dist, inner_width as u32, inner_height as u32),
            )
        };
        let swash_data = swash_image.data;
        let swash_image = to_dyn_image(
            swash_data,
            swash_image.placement.width,
            swash_image.placement.height,
        );

        // compare the data with some tolerance
        dump_image(
            output,
            name,
            glyph_id.to_u32(),
            &[
                image::DynamicImage::ImageRgb8(contour_image),
                image::DynamicImage::ImageRgb8(msdf_source_image),
                image::DynamicImage::ImageRgba8(mtsdf_source_image),
                msdf_image,
                mtsdf_pseudo_image,
                mtsdf_true_image,
                swash_image,
            ],
        );
    }
}

fn dist_to_color(m: u8, em_size: f32) -> u8 {
    let dist = ((m as f32) / 255. - 0.5) * (em_size * 0.25);
    let w = (dist / (em_size * 0.006)).clamp(-1., 1.);
    ((w + 1.) / 2. * 255.) as u8
}

fn to_dyn_image(data: Vec<u8>, width: u32, height: u32) -> image::DynamicImage {
    image::DynamicImage::ImageLuma8(
        image::GrayImage::from_raw(width, height, data).expect("Valid image data"),
    )
}

fn dump_image(output: &std::path::Path, name: &str, id: u32, images: &[image::DynamicImage]) {
    let width = images.iter().map(|x| x.width()).sum::<u32>();
    let height = images.iter().map(|x| x.height()).max().expect("Not empty");

    let mut canvas = image::RgbaImage::new(width, height);
    let mut x_offset = 0;
    for img in images {
        canvas
            .copy_from(&img.to_rgba8(), x_offset, 0)
            .expect("Size should be correct");
        x_offset += img.width()
    }

    let output_path = output.join(format!("{}_{}.png", name, id));
    std::fs::create_dir_all(output_path.parent().expect("Valid path")).expect("Valid path");
    canvas.save(&output_path).expect("Failed to save image");
}

pub fn line_wu(
    (mut x0, mut y0): (f32, f32),
    (mut x1, mut y1): (f32, f32),
    c: [u8; 3],
    mut put_pixel: impl FnMut(u32, u32, [u8; 3]),
) {
    let mut plot = |x: f32, y: f32, a: f32| {
        if x < 0. || y < 0. {
            return;
        };
        let x = x.floor() as u32;
        let y = y.floor() as u32;
        put_pixel(
            x,
            y,
            [
                (c[0] as f32 * a) as u8,
                (c[1] as f32 * a) as u8,
                (c[2] as f32 * a) as u8,
            ],
        )
    };

    let steep = (y1 - y0).abs() > (x1 - x0).abs();
    if steep {
        std::mem::swap(&mut x0, &mut y0);
        std::mem::swap(&mut x1, &mut y1);
    }
    if x0 > x1 {
        std::mem::swap(&mut x0, &mut x1);
        std::mem::swap(&mut y0, &mut y1);
    }

    let dx = x1 - x0;
    let dy = y1 - y0;
    let gradient = if dx < 1e-6 { 1.0 } else { dy / dx };

    let xend = x0.floor();
    let yend = y0 + gradient * (xend - x0);
    let xgap = 1. - (x0 - xend);
    let xpxl1 = xend;
    let ypxl1 = yend.floor();

    if steep {
        plot(ypxl1, xpxl1, (1. - yend.fract()) * xgap);
        plot(ypxl1 + 1., xpxl1, yend.fract() * xgap);
    } else {
        plot(xpxl1, ypxl1, (1. - yend.fract()) * xgap);
        plot(xpxl1, ypxl1 + 1., yend.fract() * xgap);
    }
    let mut intery = yend + gradient;

    let xend = x1.floor();
    let yend = y1 + gradient * (xend - x1);
    let xgap = 1. - (xend - x1);
    let xpxl2 = xend;
    let ypxl2 = yend.floor();

    if steep {
        plot(ypxl2, xpxl2, (1. - yend.fract()) * xgap);
        plot(ypxl2 + 1., xpxl2, yend.fract() * xgap);
    } else {
        plot(xpxl2, ypxl2, (1. - yend.fract()) * xgap);
        plot(xpxl2, ypxl2 + 1., yend.fract() * xgap);
    }

    if steep {
        let mut x = xpxl1 + 1.;
        while x <= xpxl2 - 1. {
            plot(intery.floor(), x, 1. - intery.fract());
            plot(intery.floor() + 1., x, intery.fract());
            x += 1.;
            intery += gradient;
        }
    } else {
        let mut x = xpxl1 + 1.;
        while x <= xpxl2 - 1. {
            plot(x, intery.floor(), 1. - intery.fract());
            plot(x, intery.floor() + 1., intery.fract());
            x += 1.;
            intery += gradient;
        }
    }
}
