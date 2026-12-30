//! QUASAR Q4: flat-attribute dense backgrounds versus the production path.
//!
//! For the same content, renders both background strategies offscreen on
//! RADV, compares their readbacks pixel for pixel, and reports the GPU
//! render span of each. The dense path is selected by the production
//! heuristic (more than a quarter of cells painted).
//!
//! `cargo run -p izar-render --release --example bg_flat_ab`

use izar_core::Terminal;
use izar_render::OffscreenRenderer;
use izar_text::Font;

const FONT_SIZE: f32 = 18.0;
const WARMUP: usize = 8;
const SAMPLES: usize = 40;
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    let index = (values.len() * percent).div_ceil(100).saturating_sub(1);
    values[index.min(values.len() - 1)]
}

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

fn timed(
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
        "bg_flat_ab: {WIDTH}x{HEIGHT}, {cols}x{rows} cells, font {FONT_SIZE}px, p50 gpu_render"
    );
    // The production heuristic switches to dense above 25% coverage. Below
    // it, a flat renderer still forces dense shading, which shows what the
    // flat path would cost if it were selected earlier.
    for painted in [0usize, 1, 5, 10, 15, 20, 25, 30, 40, 50, 75, 100] {
        let mut terminals: Vec<Terminal> = ["prod", "flat"]
            .iter()
            .map(|_| {
                let mut terminal = Terminal::new(cols, rows).unwrap();
                fill(&mut terminal, cols, rows, painted);
                terminal
            })
            .collect();
        let mut base = OffscreenRenderer::new(WIDTH, HEIGHT).unwrap();
        base.enable_gpu_profiling().unwrap();
        let mut flat = OffscreenRenderer::new(WIDTH, HEIGHT).unwrap();
        flat.enable_gpu_profiling().unwrap();
        flat.set_dense_background_experiment(true, true).unwrap();

        let base_pixels = base.render(&mut terminals[0], &mut font).unwrap();
        let flat_pixels = flat.render(&mut terminals[1], &mut font).unwrap();
        let differing = base_pixels
            .as_chunks::<4>()
            .0
            .iter()
            .zip(flat_pixels.as_chunks::<4>().0)
            .filter(|(a, b)| a != b)
            .count();
        let base_time = timed(&mut base, &mut terminals[0], &mut font);
        let flat_time = timed(&mut flat, &mut terminals[1], &mut font);
        println!(
            "B{painted:>3}% painted  production={:>8.1} us  flat(dense)={:>8.1} us  differing={differing}",
            base_time.unwrap_or(f64::NAN) / 1e3,
            flat_time.unwrap_or(f64::NAN) / 1e3,
        );
    }
}
