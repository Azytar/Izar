//! PULSAR geometry autopsy (P01/P04).
//!
//! Varies only how many fragments a glyph quad produces while the terminal
//! content, grid and glyph set stay fixed: `set_glyph_offset` shifts the quad
//! so most of it falls outside the grid viewport (which is scissored), and
//! `set_cell_spacing` grows the cell so the same quad covers a smaller share of
//! it. Instance count and vertex work do not change in either family.
//!
//! Run on the reference hardware:
//! `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/radeon_icd.json cargo run -p aura-render --release --example geometry_autopsy`

use aura_core::Terminal;
use aura_render::OffscreenRenderer;
use aura_text::Font;

const FONT_SIZE: f32 = 18.0;
const WARMUP: usize = 8;
const SAMPLES: usize = 60;
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let index = (values.len() * percent).div_ceil(100).saturating_sub(1);
    values[index.min(values.len() - 1)]
}

fn fill(terminal: &mut Terminal, text: &str, cols: usize, rows: usize) {
    terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
    for row in 0..rows {
        terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
        for _ in 0..cols {
            terminal.process(text.as_bytes());
        }
    }
}

fn measure(
    renderer: &mut OffscreenRenderer,
    terminal: &mut Terminal,
    font: &mut Font,
) -> Option<f64> {
    // The first render after a geometry change may re-upload; warm it up.
    for _ in 0..WARMUP {
        renderer.render(terminal, font).ok()?;
    }
    let mut renders = Vec::with_capacity(SAMPLES);
    for _ in 0..SAMPLES {
        renderer.render(terminal, font).ok()?;
        let profile = renderer.gpu_profile()?;
        renders.push(profile.render?);
    }
    Some(percentile(&mut renders, 50) / 1e3)
}

fn main() {
    let Ok(mut font) = Font::load(None, FONT_SIZE) else {
        eprintln!("no font");
        return;
    };
    let metrics = font.metrics();
    let cols = (WIDTH / metrics.width.max(1)) as usize;
    let rows = (HEIGHT / metrics.height.max(1)) as usize;
    let Ok(mut terminal) = Terminal::new(cols, rows) else {
        return;
    };
    fill(&mut terminal, "A", cols, rows);
    let Ok(mut renderer) = OffscreenRenderer::new(WIDTH, HEIGHT) else {
        return;
    };
    if renderer.enable_gpu_profiling().is_err() {
        return;
    }
    println!(
        "geometry_autopsy: {WIDTH}x{HEIGHT} {cols}x{rows} cells, full 'A' grid, p50 gpu_render"
    );
    println!("-- offset family: quad shifted up by N pixels (scissor clips) --");
    for offset in [0i32, 2, 4, 6, 8, 10, 12, 14, 18] {
        renderer.set_glyph_offset(0, offset);
        if let Some(value) = measure(&mut renderer, &mut terminal, &mut font) {
            println!("offset_y {offset:>2}px  gpu_render={value:>9.1} us");
        }
    }
    renderer.set_glyph_offset(0, 0);
    println!("-- spacing family: cell grows, glyph quad fixed --");
    for spacing in [0i32, 2, 4, 8, 16, 32] {
        renderer.set_cell_spacing(spacing, spacing);
        if let Some(value) = measure(&mut renderer, &mut terminal, &mut font) {
            println!("cell spacing +{spacing:>2}px  gpu_render={value:>9.1} us");
        }
    }
}
