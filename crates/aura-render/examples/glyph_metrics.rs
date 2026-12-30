//! PULSAR glyph metrics probe (P01).
//!
//! Prints the rasterized bitmap extent of representative glyphs and the
//! resulting exact fragment count for a full 1080p grid. Each text quad is
//! sized to the bitmap, so fragments = bitmap width * height per instance.

use aura_text::Font;

fn main() {
    let mut font = Font::load(None, 18.0).expect("font");
    let metrics = font.metrics();
    let cols = 1920 / metrics.width.max(1);
    let rows = 1080 / metrics.height.max(1);
    println!(
        "cell {}x{} grid {cols}x{rows}",
        metrics.width, metrics.height
    );
    for ch in [' ', 'i', 'l', 'A', 'M', '@', 'W', '█', '░', '─', '│', '·'] {
        let (_, info, _) = font.glyph(ch, false, false).expect("glyph");
        let area = (info.size[0] * info.size[1]) as u64;
        println!(
            "{ch:?} bitmap {:.0}x{:.0} bearing {:?} advance {:.1} -> {} frags/cell, {} total",
            info.size[0],
            info.size[1],
            info.bearing,
            info.advance,
            area,
            area * u64::from(cols) * u64::from(rows)
        );
    }
}
