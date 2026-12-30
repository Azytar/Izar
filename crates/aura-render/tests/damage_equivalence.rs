//! PULSAR: a damaged-region repaint must be pixel-identical to a full repaint
//! on the same target, including glyphs, with padding.

use aura_core::Terminal;
use aura_render::OffscreenRenderer;
use aura_text::Font;

fn require_gpu() -> bool {
    match OffscreenRenderer::new(1, 1) {
        Ok(_) => true,
        Err(error) => {
            eprintln!("Vulkan device unavailable: {error}");
            false
        }
    }
}

#[test]
fn damaged_repaint_matches_a_full_repaint_with_padding() {
    if !require_gpu() {
        return;
    }
    let mut font = Font::load(None, 18.0).unwrap();
    let metrics = font.metrics();
    let (columns, rows) = (24, 6);
    let (padding_x, padding_y) = (4, 5);
    let width = metrics.width * columns as u32 + 2 * padding_x;
    let height = metrics.height * rows as u32 + 2 * padding_y;
    let mut terminal = Terminal::new(columns, rows).unwrap();
    terminal.process(b"\x1b[?25l");
    for row in 0..rows {
        terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
        terminal.process("AgjpqW@_".repeat(3).as_bytes());
    }
    let mut full = OffscreenRenderer::new(width, height).unwrap();
    full.set_padding(padding_x, padding_y);
    let reference = full.render(&mut terminal, &mut font).unwrap();

    // Repaint only a middle band of the target, as an incremental update does.
    let mut damaged = OffscreenRenderer::new(width, height).unwrap();
    damaged.set_padding(padding_x, padding_y);
    let _ = damaged.render(&mut terminal, &mut font).unwrap();
    let top = 2 * metrics.height;
    damaged.set_damage(Some((0, top, width, 2 * metrics.height)));
    let repaint = damaged.render(&mut terminal, &mut font).unwrap();

    let mut differing = 0;
    for y in top..top + 2 * metrics.height {
        for x in 0..width {
            let offset = ((y * width + x) * 4) as usize;
            if reference[offset..offset + 4] != repaint[offset..offset + 4] {
                differing += 1;
            }
        }
    }
    assert_eq!(differing, 0, "damaged repaint differs from a full repaint");
}
