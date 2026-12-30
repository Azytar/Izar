//! PULSAR fragment-workload probe (P01).
//!
//! For a corpus of glyphs, reports the share of each bitmap's area that is
//! fully transparent, i.e. fragments that sample zero coverage and cannot
//! change the image. Informational only.

use izar_text::Font;

fn main() {
    let mut font = Font::load(None, 18.0).expect("font");
    let corpus: Vec<char> = ('!'..='~')
        .chain("─│┌┐└┘├┤┬┴┼█▀▄▌▐░▒▓·…".chars())
        .chain("áéíóúñüç¿¡".chars())
        .collect();
    let mut total_area = 0u64;
    let mut transparent = 0u64;
    let mut empty = 0usize;
    let mut per_glyph = Vec::new();
    for ch in &corpus {
        let (_, info, _) = font.glyph(*ch, false, false).expect("glyph");
        let area = (info.size[0] * info.size[1]) as u64;
        total_area += area;
        if area == 0 {
            empty += 1;
            continue;
        }
        // The atlas mask is the rasterized coverage; count zero texels.
        let x0 = (info.uv_min[0] * 1024.0) as u32;
        let y0 = (info.uv_min[1] * 1024.0) as u32;
        let x1 = (info.uv_max[0] * 1024.0) as u32;
        let y1 = (info.uv_max[1] * 1024.0) as u32;
        let atlas = font.atlas_pixels();
        let mut zero = 0u64;
        for y in y0..y1 {
            for x in x0..x1 {
                if atlas[(y * 1024 + x) as usize] == 0 {
                    zero += 1;
                }
            }
        }
        transparent += zero;
        per_glyph.push((*ch, area, zero));
    }
    per_glyph.sort_by_key(|(_, _, zero)| std::cmp::Reverse(*zero));
    println!(
        "{} distinct glyphs, {} empty, bitmap area {total_area}, transparent {transparent} ({:.1}%)",
        per_glyph.len(),
        empty,
        100.0 * transparent as f64 / total_area as f64
    );
    for (ch, area, zero) in per_glyph.iter().take(12) {
        println!(
            "{ch:?} area {area} transparent {zero} ({:.0}%)",
            100.0 * *zero as f64 / *area as f64
        );
    }
}
