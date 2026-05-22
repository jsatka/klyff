//! End-to-end MSDF generation benchmark across font categories.
//!
//! Run with:
//!   cargo run --release --example bench --features skrifa -p klyff_msdf
//!
//! Measures wall-clock time for the full pipeline: read_glyph -> generate_mtsdf,
//! across alphanumeric, CJK, and icon glyph sets.

use std::time::{Duration, Instant};

use klyff_msdf::{
    AtlasRegionSize, MsdfGenerator, ReadGlyphOutlineError, SkrifaOutlineProvider,
};
use skrifa::{FontRef, MetadataProvider};

const PPEM: f32 = 64.0;
const PADDING_X: usize = 8;
const PADDING_Y: usize = 8;
const WARMUP_ITERS: usize = 1;
const MEASURED_ITERS: usize = 5;

struct Scenario {
    name: &'static str,
    font_label: &'static str,
    font_bytes: &'static [u8],
    chars: Vec<char>,
}

fn main() {
    let alphanumeric: Vec<char> = (0x0021u32..=0x007E)
        .filter_map(char::from_u32)
        .collect();

    // CJK Unified Ideographs sample — stride through the block to get a
    // representative spread of glyph complexity without rendering all 20k.
    let cjk: Vec<char> = (0x4E00u32..=0x9FFF)
        .step_by(64)
        .filter_map(char::from_u32)
        .collect();

    let icons: Vec<char> = [
        0xE000u32, 0xE002, 0xE00B, 0xE035, 0xE062, 0xE0C4, 0xE052, 0xE057, 0xE06F, 0xE07A, 0xE0A1,
        0xE0B5, 0xE100, 0xE150, 0xE200, 0xE2A0, 0xE300, 0xE400,
    ]
    .into_iter()
    .filter_map(char::from_u32)
    .collect();

    let scenarios = [
        Scenario {
            name: "alphanumeric",
            font_label: "OpenSans-Regular",
            font_bytes: include_bytes!("../../../fonts/OpenSans-Regular.ttf"),
            chars: alphanumeric,
        },
        Scenario {
            name: "cjk",
            font_label: "NotoSansSC-Regular",
            font_bytes: include_bytes!("../../../fonts/NotoSansSC-Regular.otf"),
            chars: cjk,
        },
        Scenario {
            name: "icons",
            font_label: "Allkin-Regular",
            font_bytes: include_bytes!("../../../fonts/Allkin-Regular.ttf"),
            chars: icons,
        },
    ];

    println!(
        "ppem={PPEM} padding=({PADDING_X},{PADDING_Y}) warmup={WARMUP_ITERS} iters={MEASURED_ITERS}\n"
    );

    for scenario in &scenarios {
        run_scenario(scenario);
    }
}

fn run_scenario(scenario: &Scenario) {
    let font_ref = FontRef::new(scenario.font_bytes).expect("valid font");
    let charmap = font_ref.charmap();

    let glyphs: Vec<(char, skrifa::GlyphId)> = scenario
        .chars
        .iter()
        .filter_map(|c| charmap.map(*c).map(|gid| (*c, gid)))
        .collect();

    let mut generator = MsdfGenerator::new();

    for _ in 0..WARMUP_ITERS {
        for (_, gid) in &glyphs {
            let _ = render_one(&mut generator, &font_ref, *gid);
        }
    }

    let mut total_glyph_durations: Vec<Duration> = Vec::with_capacity(glyphs.len() * MEASURED_ITERS);
    let mut total_pixels: u64 = 0;
    let mut rendered: u64 = 0;
    let mut skipped: u64 = 0;

    let scenario_start = Instant::now();
    for _ in 0..MEASURED_ITERS {
        for (_, gid) in &glyphs {
            let t0 = Instant::now();
            match render_one(&mut generator, &font_ref, *gid) {
                Some(px) => {
                    total_glyph_durations.push(t0.elapsed());
                    total_pixels += px as u64;
                    rendered += 1;
                }
                None => skipped += 1,
            }
        }
    }
    let total_elapsed = scenario_start.elapsed();

    print_report(
        scenario,
        glyphs.len(),
        rendered,
        skipped,
        &mut total_glyph_durations,
        total_pixels,
        total_elapsed,
    );
}

/// Returns the pixel count of the generated atlas region, or None if skipped.
fn render_one(
    generator: &mut MsdfGenerator,
    font_ref: &FontRef<'_>,
    glyph_id: skrifa::GlyphId,
) -> Option<usize> {
    let provider = SkrifaOutlineProvider::new(font_ref.clone(), glyph_id);
    let mut outline = match generator.read_glyph(&provider) {
        Ok(o) => o,
        Err(ReadGlyphOutlineError::EmptyGlyph)
        | Err(ReadGlyphOutlineError::ShouldRasterize)
        | Err(ReadGlyphOutlineError::NotFound) => return None,
        Err(ReadGlyphOutlineError::Other(_)) => return None,
    };

    let size = AtlasRegionSize {
        inner_width: (outline.width_em() * PPEM).round().max(1.0) as usize,
        inner_height: (outline.height_em() * PPEM).round().max(1.0) as usize,
        padding_x: PADDING_X,
        padding_y: PADDING_Y,
    };
    let px = size.total_width() * size.total_height();
    let bytes = outline.generate_mtsdf(size);
    std::hint::black_box(bytes);
    Some(px)
}

fn print_report(
    scenario: &Scenario,
    glyph_count: usize,
    rendered: u64,
    skipped: u64,
    durations: &mut [Duration],
    total_pixels: u64,
    total_elapsed: Duration,
) {
    durations.sort();
    let count = durations.len() as u64;
    let sum: Duration = durations.iter().sum();
    let avg = if count > 0 { sum / count as u32 } else { Duration::ZERO };
    let median = if count > 0 { durations[durations.len() / 2] } else { Duration::ZERO };
    let p95 = if count > 0 { durations[(durations.len() * 95 / 100).min(durations.len() - 1)] } else { Duration::ZERO };
    let max = durations.last().copied().unwrap_or(Duration::ZERO);
    let min = durations.first().copied().unwrap_or(Duration::ZERO);

    let glyphs_per_sec = if total_elapsed.as_secs_f64() > 0.0 {
        rendered as f64 / total_elapsed.as_secs_f64()
    } else {
        0.0
    };
    let mpix_per_sec = if total_elapsed.as_secs_f64() > 0.0 {
        total_pixels as f64 / 1.0e6 / total_elapsed.as_secs_f64()
    } else {
        0.0
    };
    let avg_pixels = if rendered > 0 { total_pixels / rendered } else { 0 };

    println!("=== {} ===", scenario.name);
    println!("  font:           {}", scenario.font_label);
    println!("  glyphs in set:  {glyph_count}");
    println!("  rendered:       {rendered}  skipped: {skipped}");
    println!("  total elapsed:  {:?}", total_elapsed);
    println!(
        "  per-glyph:      avg={:?}  median={:?}  min={:?}  p95={:?}  max={:?}",
        avg, median, min, p95, max
    );
    println!(
        "  throughput:     {:.1} glyphs/s  {:.2} Mpx/s  (avg {} px/glyph)",
        glyphs_per_sec, mpix_per_sec, avg_pixels
    );
    println!();
}
