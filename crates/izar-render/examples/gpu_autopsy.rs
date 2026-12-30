//! GPU timestamp autopsy for the offscreen renderer.
//!
//! Measures the fixed submission cost, the render-pass span and the pixel,
//! glyph and blending contributions. Offscreen results isolate costs; they
//! are not by themselves evidence of visible-window performance.
//!
//! Run on the reference hardware:
//! `cargo run -p izar-render --release --example gpu_autopsy`

use std::time::Instant;

use izar_core::{SelectionPoint, Terminal};
use izar_render::OffscreenRenderer;
use izar_text::Font;

const FONT_SIZE: f32 = 18.0;
const WARMUP: usize = 8;
const SAMPLES: usize = 60;

#[derive(Clone, Copy)]
enum Content {
    Empty,
    Backgrounds,
    OneGlyph,
    Row,
    Grid,
    GridWithBackgrounds,
    Cursor,
    Selection,
}

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    values.sort_by(f64::total_cmp);
    let index = (values.len() * percent).div_ceil(100).saturating_sub(1);
    values[index.min(values.len() - 1)]
}

fn fill_terminal(terminal: &mut Terminal, content: Content, cols: usize, rows: usize) {
    terminal.process(b"\x1b[?25l");
    match content {
        Content::Empty => {}
        Content::OneGlyph => {
            terminal.process(b"A");
        }
        Content::Row => {
            terminal.process("A".repeat(cols).as_bytes());
        }
        Content::Grid => {
            for row in 1..=rows {
                terminal.process(format!("\x1b[{row};1H").as_bytes());
                terminal.process("A".repeat(cols).as_bytes());
            }
        }
        Content::Backgrounds | Content::GridWithBackgrounds => {
            for row in 0..rows {
                terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
                for col in 0..cols {
                    let r = (row * 17 + col * 31) % 256;
                    let g = (row * 43 + col * 13) % 256;
                    let b = (row * 7 + col * 53) % 256;
                    terminal.process(format!("\x1b[48;2;{r};{g};{b}m").as_bytes());
                    let glyph = if matches!(content, Content::GridWithBackgrounds) {
                        "A"
                    } else {
                        " "
                    };
                    terminal.process(glyph.as_bytes());
                }
            }
        }
        Content::Cursor => {
            terminal.process(b"\x1b[?25h");
        }
        Content::Selection => {
            for row in 1..=rows {
                terminal.process(format!("\x1b[{row};1H").as_bytes());
                terminal.process("A".repeat(cols).as_bytes());
            }
            terminal.set_selection(
                SelectionPoint { line: 0, column: 0 },
                SelectionPoint {
                    line: (rows / 2) as u64,
                    column: cols.saturating_sub(1),
                },
            );
        }
    }
}

struct Measurement {
    gpu_frame: f64,
    gpu_render: f64,
    wall: f64,
}

fn measure(
    renderer: &mut OffscreenRenderer,
    terminal: &mut Terminal,
    font: &mut Font,
) -> Option<Measurement> {
    let mut frames = Vec::with_capacity(SAMPLES);
    let mut renders = Vec::with_capacity(SAMPLES);
    let mut walls = Vec::with_capacity(SAMPLES);
    for sample in 0..WARMUP + SAMPLES {
        let started = Instant::now();
        renderer.render(terminal, font).ok()?;
        let wall = started.elapsed().as_secs_f64() * 1e9;
        let profile = renderer.gpu_profile()?;
        if sample >= WARMUP {
            frames.push(profile.frame?);
            renders.push(profile.render?);
            walls.push(wall);
        }
    }
    Some(Measurement {
        gpu_frame: percentile(&mut frames, 50),
        gpu_render: percentile(&mut renders, 50),
        wall: percentile(&mut walls, 50),
    })
}

fn run_case(
    id: &str,
    name: &str,
    width: u32,
    height: u32,
    content: Content,
    font_size: f32,
) -> Option<Measurement> {
    let mut font = match Font::load(None, font_size) {
        Ok(font) => font,
        Err(error) => {
            eprintln!("{id}: font: {error}");
            return None;
        }
    };
    let metrics = font.metrics();
    let cols = (width / metrics.width.max(1)) as usize;
    let rows = (height / metrics.height.max(1)) as usize;
    let mut terminal = match Terminal::new(cols, rows) {
        Ok(terminal) => terminal,
        Err(error) => {
            eprintln!("{id}: terminal: {error:?}");
            return None;
        }
    };
    fill_terminal(&mut terminal, content, cols, rows);
    let mut renderer = match OffscreenRenderer::new(width, height) {
        Ok(renderer) => renderer,
        Err(error) => {
            eprintln!("{id}: renderer: {error}");
            return None;
        }
    };
    if let Err(error) = renderer.enable_gpu_profiling() {
        eprintln!("{id}: profiling: {error}");
        return None;
    }
    let measurement = match measure(&mut renderer, &mut terminal, &mut font) {
        Some(measurement) => measurement,
        None => {
            eprintln!("{id}: no timestamp results (render or profile unavailable)");
            return None;
        }
    };
    println!(
        "{id:>3} {name:<26} {:>4}x{:<4} grid {:>3}x{:<3} gpu_frame={:>8.1} us gpu_render={:>8.1} us wall={:>8.1} us",
        width,
        height,
        cols,
        rows,
        measurement.gpu_frame / 1e3,
        measurement.gpu_render / 1e3,
        measurement.wall / 1e3,
    );
    Some(measurement)
}

fn main() {
    println!("GPU autopsy: font {FONT_SIZE}px, warmup {WARMUP}, samples {SAMPLES}, p50 reported");
    let resolutions = [(640, 480), (1280, 720), (1920, 1080)];
    // Fixed-content family: the same scenario at three resolutions separates
    // the pixel cost from the per-glyph cost.
    for (width, height) in resolutions {
        for (id, name, content) in [
            ("G03", "solid background", Content::Empty),
            ("G04", "cell backgrounds", Content::Backgrounds),
            ("G05", "one glyph", Content::OneGlyph),
            ("G06", "one row of glyphs", Content::Row),
            ("G07", "full glyph grid", Content::Grid),
            (
                "G10",
                "glyphs over backgrounds",
                Content::GridWithBackgrounds,
            ),
            ("G12", "cursor", Content::Cursor),
            ("G13", "selection", Content::Selection),
        ] {
            run_case(id, name, width, height, content, FONT_SIZE);
        }
    }
    // Glyph-count family at 1080p: resolution is fixed, coverage varies.
    println!("-- glyph-count scaling at 1920x1080 --");
    for (id, name, content) in [
        ("G03", "no glyphs", Content::Empty),
        ("G05", "one glyph", Content::OneGlyph),
        ("G06", "one row", Content::Row),
        ("G07", "full grid", Content::Grid),
        ("G10", "grid + backgrounds", Content::GridWithBackgrounds),
    ] {
        run_case(id, name, 1920, 1080, content, FONT_SIZE);
    }
    // Font-size family: same grid extent, more pixels per glyph.
    println!("-- font-size scaling at 1920x1080 --");
    for size in [12.0, 18.0, 24.0, 32.0] {
        run_case("G07", "full glyph grid", 1920, 1080, Content::Grid, size);
    }
    // Damage curve: a persistent target repainted only inside a rectangle.
    // The scissored render still submits every cell instance; the scissor
    // bounds the fragments, which is what a damage engine would save.
    println!("-- damage curve at 1920x1080, full glyph grid --");
    if let Ok(mut font) = Font::load(None, FONT_SIZE)
        && let Ok(mut renderer) = OffscreenRenderer::new(1920, 1080)
        && renderer.enable_gpu_profiling().is_ok()
    {
        let metrics = font.metrics();
        let cols = (1920 / metrics.width.max(1)) as usize;
        let rows = (1080 / metrics.height.max(1)) as usize;
        if let Ok(mut terminal) = Terminal::new(cols, rows) {
            fill_terminal(&mut terminal, Content::Grid, cols, rows);
            let _ = renderer.render(&mut terminal, &mut font);
            for percent in [1u32, 5, 10, 25, 50, 75, 100] {
                let height = (1080 * percent / 100).max(1);
                renderer.set_damage(Some((0, 0, 1920, height)));
                if let Some(measurement) = measure(&mut renderer, &mut terminal, &mut font) {
                    println!(
                        "R1 damage {percent:>3}% ({height:>4} rows) gpu_render={:>8.1} us gpu_frame={:>8.1} us",
                        measurement.gpu_render / 1e3,
                        measurement.gpu_frame / 1e3,
                    );
                }
            }
            // A single cell is the smallest interactive damage.
            renderer.set_damage(Some((
                metrics.width,
                metrics.height,
                metrics.width,
                metrics.height,
            )));
            if let Some(measurement) = measure(&mut renderer, &mut terminal, &mut font) {
                println!(
                    "R1 damage one cell       gpu_render={:>8.1} us gpu_frame={:>8.1} us",
                    measurement.gpu_render / 1e3,
                    measurement.gpu_frame / 1e3,
                );
            }
        }
    }
    // G00: the smallest possible submission bounds the fixed cost.
    println!("-- fixed cost --");
    if let Ok(mut terminal) = Terminal::new(1, 1)
        && let Ok(mut font) = Font::load(None, FONT_SIZE)
        && let Ok(mut renderer) = OffscreenRenderer::new(1, 1)
        && renderer.enable_gpu_profiling().is_ok()
        && let Some(measurement) = measure(&mut renderer, &mut terminal, &mut font)
    {
        println!(
            "G00 minimum submission        gpu_frame={:>8.1} us gpu_render={:>8.1} us wall={:>8.1} us",
            measurement.gpu_frame / 1e3,
            measurement.gpu_render / 1e3,
            measurement.wall / 1e3,
        );
    }
}
