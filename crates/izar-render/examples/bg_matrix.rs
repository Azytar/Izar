//! Background-renderer experiment matrix (QUASAR Q4).
//!
//! Times the GPU render span for a controlled background distribution at a
//! fixed geometry, so alternative background strategies can be compared
//! against the current dense/sparse selection under identical content.
//!
//! Run on the reference hardware:
//! `cargo run -p izar-render --release --example bg_matrix`

use izar_core::Terminal;
use izar_render::OffscreenRenderer;
use izar_text::Font;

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

/// Paints `painted` of every 100 cells with a distinct color.
fn fill(terminal: &mut Terminal, cols: usize, rows: usize, painted: usize) {
    terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
    let mut ordinal = 0usize;
    for row in 0..rows {
        terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
        for col in 0..cols {
            let hits = (ordinal % 100) < painted;
            ordinal += 1;
            if hits {
                let r = (row * 17 + col * 31) % 256;
                let g = (row * 43 + col * 13) % 256;
                let b = (row * 7 + col * 53) % 256;
                terminal.process(format!("\x1b[48;2;{r};{g};{b}m").as_bytes());
                terminal.process(b"A");
                terminal.process(b"\x1b[49m");
            } else {
                terminal.process(b" ");
            }
        }
    }
}

fn measure(
    renderer: &mut OffscreenRenderer,
    terminal: &mut Terminal,
    font: &mut Font,
) -> Option<f64> {
    let mut renders = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUP + SAMPLES {
        renderer.render(terminal, font).ok()?;
        let profile = renderer.gpu_profile()?;
        if sample >= WARMUP {
            renders.push(profile.render?);
        }
    }
    Some(percentile(&mut renders, 50))
}

fn main() {
    let Ok(mut font) = Font::load(None, FONT_SIZE) else {
        eprintln!("no font");
        return;
    };
    let metrics = font.metrics();
    let cols = (WIDTH / metrics.width.max(1)) as usize;
    let rows = (HEIGHT / metrics.height.max(1)) as usize;
    println!(
        "bg_matrix: {WIDTH}x{HEIGHT}, {cols}x{rows} cells, font {FONT_SIZE}px, p50 gpu_render"
    );
    for painted in [0usize, 1, 5, 10, 25, 50, 75, 100] {
        let Ok(mut terminal) = Terminal::new(cols, rows) else {
            continue;
        };
        fill(&mut terminal, cols, rows, painted);
        let Ok(mut renderer) = OffscreenRenderer::new(WIDTH, HEIGHT) else {
            eprintln!("{painted}%: no renderer");
            continue;
        };
        if renderer.enable_gpu_profiling().is_err() {
            eprintln!("{painted}%: no profiling");
            continue;
        }
        match measure(&mut renderer, &mut terminal, &mut font) {
            Some(render) => println!(
                "B{painted:>3}% painted  gpu_render={:>8.1} us",
                render / 1e3
            ),
            None => eprintln!("{painted}%: no timestamps"),
        }
    }
}
