#![cfg(feature = "skrifa")]

mod common;

fn err_output_path(name: &str) -> std::path::PathBuf {
    [std::env!("CARGO_TARGET_TMPDIR"), name]
        .into_iter()
        .collect()
}

fn ref_image_path(name: &str, char_code: u32) -> std::path::PathBuf {
    [
        std::env!("CARGO_MANIFEST_DIR"),
        "tests",
        "ref",
        &format!("{name}_{char_code}.png"),
    ]
    .into_iter()
    .collect()
}

#[test]
fn icon_font() {
    for c in [
        0xE000, 0xE002, 0xE00B, 0xE035, 0xE062, 0xE0C4, 0xE052, 0xE057, 0xE06F,
    ] {
        common::compare_font_render(
            "Allkin",
            include_bytes!("../../../fonts/Allkin-Regular.ttf"),
            char::from_u32(c).expect("valid character code"),
            &ref_image_path("Allkin", c),
            &err_output_path("allkin_error"),
        );
    }
}

#[test]
fn sans_font() {
    let standard = 0x0021..=0x007E;
    let ext_ascii = 0x00A1..=0x017F;
    let special_chars = [
        0x00AE, 0x00D8, 0x004F, 0x00A4, 0x00DF, 0x0118, 0x0163, 0x0468, 0x046e, 0x0466, 0x0496,
        0x047a, 0x05e9, 0x05d0, 0xFFFC, 0xFFFD,
    ];
    let diacritics = 0x1EA0..=0x1EF9;
    for c in standard
        .into_iter()
        .chain(ext_ascii)
        .chain(special_chars)
        .chain(diacritics)
    {
        common::compare_font_render(
            "OpenSans",
            include_bytes!("../../../fonts/OpenSans-Regular.ttf"),
            char::from_u32(c).expect("valid character code"),
            &ref_image_path("OpenSans", c),
            &err_output_path("opensans_error"),
        );
    }
}
