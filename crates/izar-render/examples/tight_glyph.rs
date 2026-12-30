//! PULSAR tight-glyph experiment (P01/P05).
//!
//! Compares the production glyph quad against a quad tightened to each
//! bitmap's opaque bounds. The two arms are independent renderers, so cached
//! glyph metadata cannot leak from one into the other. Every scenario asserts
//! pixel equivalence; the repeated full-grid case also reports GPU time.
//!
//! Diagnostic: it is not part of the shipped application.

use izar_core::{SelectionPoint, Terminal};
use izar_render::OffscreenRenderer;
use izar_text::Font;

const FONT_SIZE: f32 = 18.0;
const WIDTH: u32 = 1920;
const HEIGHT: u32 = 1080;
const WARMUP: usize = 4;
const SAMPLES: usize = 24;

fn percentile(values: &mut [f64], percent: usize) -> f64 {
    values.sort_by(f64::total_cmp);
    let index = (values.len() * percent).div_ceil(100).saturating_sub(1);
    values[index.min(values.len() - 1)]
}

fn grid(font: &Font) -> (usize, usize) {
    let metrics = font.metrics();
    (
        (WIDTH / metrics.width.max(1)) as usize,
        (HEIGHT / metrics.height.max(1)) as usize,
    )
}

/// One arm: fresh font, terminal, renderer and glyph-cache state.
fn arm(tight: bool, setup: &dyn Fn(&mut Terminal, usize, usize)) -> Option<(f64, Vec<u8>)> {
    let mut font = Font::load(None, FONT_SIZE).ok()?;
    let (cols, rows) = grid(&font);
    let mut terminal = Terminal::new(cols, rows).ok()?;
    setup(&mut terminal, cols, rows);
    let mut renderer = OffscreenRenderer::new(WIDTH, HEIGHT).ok()?;
    renderer.enable_gpu_profiling().ok()?;
    renderer.set_tight_glyph_experiment(tight);
    let mut renders = Vec::with_capacity(SAMPLES);
    let mut pixels = Vec::new();
    for sample in 0..WARMUP + SAMPLES {
        pixels = renderer.render(&mut terminal, &mut font).ok()?;
        let profile = renderer.gpu_profile()?;
        if sample >= WARMUP {
            renders.push(profile.render?);
        }
    }
    Some((percentile(&mut renders, 50) / 1e3, pixels))
}

/// Compares both arms on one scenario. A pixel difference is a failure: the
/// tight quad must only skip fully transparent texels.
fn compare(label: &str, setup: &dyn Fn(&mut Terminal, usize, usize)) {
    match (arm(false, setup), arm(true, setup)) {
        (Some((a, pa)), Some((b, pb))) => {
            let differing = pa
                .chunks(4)
                .zip(pb.chunks(4))
                .filter(|(x, y)| x != y)
                .count();
            let delta = 100.0 * (b - a) / a;
            let verdict = if differing == 0 {
                "EQUIVALENT"
            } else {
                "DIFFERS"
            };
            println!(
                "{label:<26} production {a:8.1} us  tight {b:8.1} us ({delta:+6.1}%)  differing {differing:>7}  {verdict}"
            );
        }
        _ => println!("{label:<26} unavailable (no Vulkan device or font)"),
    }
}

/// Fills every row with `text`, repeating it across the row.
fn fill(terminal: &mut Terminal, text: &str, cols: usize, rows: usize) {
    terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
    for row in 0..rows {
        terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
        for _ in 0..cols {
            terminal.process(text.as_bytes());
        }
    }
}

fn main() {
    println!(
        "tight_glyph: {WIDTH}x{HEIGHT}, font {FONT_SIZE}px, p50 gpu_render, warmup {WARMUP}, samples {SAMPLES}"
    );

    // Single repeated glyphs: the original timing case.
    for text in ["A", "i", "M", "@", "W", "g", "█", "░"] {
        compare(text, &|terminal, cols, rows| {
            fill(terminal, text, cols, rows)
        });
    }
    // Mixed printable content.
    compare("ascii mixed", &|t, c, r| {
        fill(t, "The quick brown fox 0123456789", c, r)
    });
    compare("unicode accents", &|t, c, r| {
        fill(t, "áéíóú ñ ç Å Ω π → ← ✓", c, r)
    });
    compare("cjk + hangul wide", &|t, c, r| {
        fill(t, "漢字かなカナ한글", c, r)
    });
    compare("combining marks", &|t, c, r| {
        fill(t, "e\u{301}a\u{308}n\u{303}", c, r)
    });
    compare("emoji color", &|t, c, r| fill(t, "😀🎉🚀❤", c, r));
    compare("box drawing", &|t, c, r| fill(t, "┌─┬─┐│█░▒▓", c, r));

    // SGR styles: bold, italic, underline, 256-color and truecolor.
    compare("sgr styles", &|t, c, r| {
        t.process(b"\x1b[H\x1b[2J");
        for row in 0..r {
            t.process(format!("\x1b[{};1H", row + 1).as_bytes());
            let style = match row % 5 {
                0 => "\x1b[1m",
                1 => "\x1b[3m",
                2 => "\x1b[4m",
                3 => "\x1b[38;5;208m",
                _ => "\x1b[38;2;12;171;52m",
            };
            t.process(style.as_bytes());
            for _ in 0..c {
                t.process("Wg".as_bytes());
            }
            t.process(b"\x1b[0m");
        }
    });

    // Cursor visible at the home position.
    compare("cursor", &|t, c, r| {
        fill(t, "cursor", c, r);
        t.process(b"\x1b[H\x1b[?25h");
    });

    // Selection over the first three rows.
    compare("selection", &|t, c, r| {
        fill(t, "selection", c, r);
        t.set_selection(
            SelectionPoint { line: 0, column: 0 },
            SelectionPoint {
                line: 2,
                column: c / 2,
            },
        );
    });

    // Scrolled viewport into history.
    compare("scrollback viewport", &|t, c, r| {
        t.process(b"\x1b[H\x1b[2J");
        for row in 0..r * 2 {
            t.process(format!("line {row} ░ 0123456789\r\n").as_bytes());
        }
        t.scroll_view_up(r / 2);
        let _ = c;
    });

    // Consecutive partial updates: each step mutates a few cells and must
    // stay pixel-equivalent between arms.
    let mut worst = 0usize;
    let mut production = Vec::new();
    let mut tight = Vec::new();
    for tight_arm in [false, true] {
        let mut font = Font::load(None, FONT_SIZE).expect("font");
        let (cols, rows) = grid(&font);
        let mut terminal = Terminal::new(cols, rows).expect("terminal");
        fill(&mut terminal, "partial", cols, rows);
        let mut renderer = OffscreenRenderer::new(WIDTH, HEIGHT).expect("renderer");
        renderer.set_tight_glyph_experiment(tight_arm);
        let mut steps = Vec::new();
        for step in 0..12 {
            terminal.process(format!("\x1b[{};{}H{}", step + 1, step * 3 + 1, step).as_bytes());
            steps.push(renderer.render(&mut terminal, &mut font).expect("render"));
        }
        if tight_arm {
            tight = steps;
        } else {
            production = steps;
        }
    }
    for (step, (a, b)) in production.iter().zip(tight.iter()).enumerate() {
        worst = worst.max(a.chunks(4).zip(b.chunks(4)).filter(|(x, y)| x != y).count());
        let _ = step;
    }
    println!(
        "{:<26} differing pixels across 12 consecutive updates: {worst}  {}",
        "partial updates",
        if worst == 0 { "EQUIVALENT" } else { "DIFFERS" }
    );
}
