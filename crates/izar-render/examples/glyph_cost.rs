//! PULSAR glyph pipeline autopsy (P01).
//!
//! Separates the cost of the glyph pass into its scaling components: fixed
//! submission cost, cost per instance (vertex work), and cost per covered
//! fragment (sampling + blending). Each family varies one factor while the
//! others are held constant, so the increments can be attributed.
//!
//! All numbers are render-pass timestamp spans on an offscreen target; they
//! measure GPU work, not visible-frame latency.
//!
//! Run on the reference hardware:
//! `VK_ICD_FILENAMES=/usr/share/vulkan/icd.d/radeon_icd.json cargo run -p izar-render --release --example glyph_cost`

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
    let mut renders = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUP + SAMPLES {
        renderer.render(terminal, font).ok()?;
        let profile = renderer.gpu_profile()?;
        if sample >= WARMUP {
            renders.push(profile.render?);
        }
    }
    Some(percentile(&mut renders, 50) / 1e3)
}

fn run(name: &str, text: &str, font_size: f32) -> Option<f64> {
    let mut font = Font::load(None, font_size).ok()?;
    let metrics = font.metrics();
    let cols = (WIDTH / metrics.width.max(1)) as usize;
    let rows = (HEIGHT / metrics.height.max(1)) as usize;
    let mut terminal = Terminal::new(cols, rows).ok()?;
    fill(&mut terminal, text, cols, rows);
    let mut renderer = OffscreenRenderer::new(WIDTH, HEIGHT).ok()?;
    renderer.enable_gpu_profiling().ok()?;
    let value = measure(&mut renderer, &mut terminal, &mut font)?;
    println!("{name:<40} {cols:>3}x{rows:<3} font {font_size:>4.0}px  gpu_render={value:>9.1} us");
    Some(value)
}

fn main() {
    let _ = Terminal::new(1, 1);
    println!("glyph_cost: {WIDTH}x{HEIGHT}, warmup {WARMUP}, samples {SAMPLES}, p50 gpu_render");
    println!("-- A: same grid, glyph area varies (font size) --");
    for size in [12.0, 18.0, 24.0, 32.0] {
        run("G07 full grid 'A'", "A", size);
    }
    println!("-- B: same grid, coverage varies (content) --");
    run("space (no glyph)", " ", FONT_SIZE);
    run("'i' (thin)", "i", FONT_SIZE);
    run("'A' (letter)", "A", FONT_SIZE);
    run("'M' (wide)", "M", FONT_SIZE);
    run("'@' (dense)", "@", FONT_SIZE);
    run("U+2588 full block", "█", FONT_SIZE);
    run("U+2591 light shade", "░", FONT_SIZE);
    println!("-- C: resolution varies, grid density constant --");
    for (w, h) in [(640, 480), (1280, 720), (1920, 1080)] {
        let Some(mut font) = Font::load(None, FONT_SIZE).ok() else {
            continue;
        };
        let metrics = font.metrics();
        let cols = (w / metrics.width.max(1)) as usize;
        let rows = (h / metrics.height.max(1)) as usize;
        let Ok(mut terminal) = Terminal::new(cols, rows) else {
            continue;
        };
        fill(&mut terminal, "A", cols, rows);
        let Ok(mut renderer) = OffscreenRenderer::new(w, h) else {
            continue;
        };
        if renderer.enable_gpu_profiling().is_err() {
            continue;
        }
        if let Some(value) = measure(&mut renderer, &mut terminal, &mut font) {
            println!(
                "G07 full grid 'A'                         {cols:>3}x{rows:<3} {w}x{h}  gpu_render={value:>9.1} us"
            );
        }
    }
    println!("-- D: damage, full grid --");
    if let Ok(mut font) = Font::load(None, FONT_SIZE) {
        let metrics = font.metrics();
        let cols = (WIDTH / metrics.width.max(1)) as usize;
        let rows = (HEIGHT / metrics.height.max(1)) as usize;
        if let Ok(mut terminal) = Terminal::new(cols, rows)
            && let Ok(mut renderer) = OffscreenRenderer::new(WIDTH, HEIGHT)
            && renderer.enable_gpu_profiling().is_ok()
        {
            fill(&mut terminal, "A", cols, rows);
            let _ = renderer.render(&mut terminal, &mut font);
            for percent in [1u32, 5, 10, 25, 50, 100] {
                let height = (HEIGHT * percent / 100).max(1);
                renderer.set_damage(Some((0, 0, WIDTH, height)));
                if let Some(value) = measure(&mut renderer, &mut terminal, &mut font) {
                    println!("damage {percent:>3}% gpu_render={value:>9.1} us");
                }
            }
        }
    }
}
