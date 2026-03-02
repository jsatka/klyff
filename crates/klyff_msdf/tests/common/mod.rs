mod compare;

use compare::{LumaImageBuffer, compare_image};
use image::GenericImage;
use klyff_msdf::{
    FontProvider, GlyphRect, GlyphSize, MsdfGenerator, SkrifaFontProvider, TextureWriter, median,
};
use skrifa::MetadataProvider;

pub struct MsdfTexture {
    pub ppem: f32,
    pub data: Vec<u8>,
    pub rect: klyff_msdf::GlyphRect,
}
impl MsdfTexture {
    pub fn clear(&mut self) {
        self.data.clear();
        self.rect = GlyphRect::default();
    }
}

impl TextureWriter for MsdfTexture {
    fn allocate_glyph(&mut self, size: GlyphSize) -> klyff_msdf::GlyphRect {
        let width = (size.width_em() * self.ppem).round() as usize;
        let height = (size.height_em() * self.ppem).round() as usize;
        klyff_msdf::GlyphRect {
            min_x: 0,
            min_y: 0,
            max_x: width + 20,
            max_y: height + 20,
            padding_x: 10,
            padding_y: 10,
            atlas_id: 0,
        }
    }

    fn write_to_texture(&mut self, data: &[u8], rect: klyff_msdf::GlyphRect) {
        self.data = data.to_vec();
        self.rect = rect;
    }
}

pub fn compare_font_render(
    name: &str,
    font_data: &[u8],
    character: char,
    ref_img_path: &std::path::Path,
    output: &std::path::Path,
) {
    let font_ref = skrifa::FontRef::new(font_data).expect("Can read font");
    let skrifa_provider = SkrifaFontProvider::new(font_ref.clone());

    let glyph_id = font_ref
        .charmap()
        .map(character)
        .expect(&format!("{character} is not valid character in font"));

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

    msdf_writer.clear();
    let em_size = skrifa_provider.length_per_em(glyph_id, &());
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
    let inner_width = width - rect.padding_x * 2;
    let inner_height = height - rect.padding_y * 2;

    let msdf_source_image = image::RgbImage::from_raw(
        width as u32,
        height as u32,
        std::mem::take(&mut msdf_writer.data),
    )
    .expect("Valid image data");
    assert_ne!(msdf_source_image.width(), 0);
    assert_ne!(msdf_source_image.height(), 0);
    let mtsdf_source_image = image::RgbaImage::from_raw(
        width as u32,
        height as u32,
        std::mem::take(&mut mtsdf_writer.data),
    )
    .expect("Valid image data");
    assert_ne!(mtsdf_source_image.width(), 0);
    assert_ne!(mtsdf_source_image.height(), 0);

    let msdf_content = {
        let mut data = vec![0; inner_width * inner_height];
        for (j, y) in (rect.min_y + rect.padding_y..rect.max_y - rect.padding_y).enumerate() {
            for (i, x) in (rect.min_x + rect.padding_x..rect.max_x - rect.padding_x).enumerate() {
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

        data
    };

    let (mtsdf_pseudo_content, mtsdf_true_content) = {
        let mut pseudo = vec![0; inner_width * inner_height];
        let mut true_dist = vec![0; inner_width * inner_height];
        for (j, y) in (rect.min_y + rect.padding_y..rect.max_y - rect.padding_y).enumerate() {
            for (i, x) in (rect.min_x + rect.padding_x..rect.max_x - rect.padding_x).enumerate() {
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

        (pseudo, true_dist)
    };

    let w = inner_width as u32;
    let h = inner_height as u32;
    let msdf_cmp_image = LumaImageBuffer {
        width: inner_width,
        height: inner_height,
        buffer: &msdf_content,
    };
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

    let Some(ref_image) = std::fs::File::open(&ref_img_path)
        .map(std::io::BufReader::new)
        .ok()
        .and_then(|r| image::load(r, image::ImageFormat::Png).ok())
    else {
        println!("No existing reference image found. Generating a new one.");
        to_dyn_image(msdf_content, w, h)
            .save(&ref_img_path)
            .expect("Failed to save reference image");

        return;
    };
    let ref_image = LumaImageBuffer {
        width: inner_width,
        height: inner_height,
        buffer: &ref_image
            .resize(w, h, image::imageops::FilterType::Triangle)
            .to_luma8()
            .to_vec(),
    };

    let (msdf_valid, msdf_deviation) = compare_image(&msdf_cmp_image, &ref_image);
    let (mtsdf_pseudo_valid, mtsdf_pseudo_deviation) =
        compare_image(&mtsdf_pseudo_cmp_image, &ref_image);
    let (mtsdf_true_valid, mtsdf_true_deviation) = compare_image(&mtsdf_true_cmp_image, &ref_image);

    if !msdf_valid || !mtsdf_pseudo_valid || !mtsdf_true_valid {
        dump_image(
            output,
            name,
            glyph_id.to_u32(),
            &[
                image::DynamicImage::ImageRgb8(msdf_source_image),
                image::DynamicImage::ImageRgba8(mtsdf_source_image),
                to_dyn_image(msdf_content, w, h),
                to_dyn_image(mtsdf_pseudo_content, w, h),
                to_dyn_image(mtsdf_true_content, w, h),
            ],
        );

        panic!(
            "Regression with rendering glyph {glyph_id}. Check dumped images at {}.
Deviation ratio: MSDF = {msdf_deviation}, MTSDF Pseudo = {mtsdf_pseudo_deviation}, MTSDF True = {mtsdf_true_deviation}",
            output.display()
        )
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
