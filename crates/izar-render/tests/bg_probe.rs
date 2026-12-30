// GPU-timestamp probe for the background fragment path (FINAL LIGHT M2).
//
// Renders the same dense grid many times on an offscreen target and reports
// the median/min GPU frame time from the existing timestamp instrumentation.
// It is a measurement harness, not a correctness test: it prints a skip when
// no Vulkan device is available, like the other offscreen tests.
//
// Run with: cargo test --release -p izar-render --test bg_probe -- --nocapture

use std::time::Instant;

use izar_core::Terminal;
use izar_render::OffscreenRenderer;
use izar_text::Font;

fn font(size: f32) -> Option<Font> {
    for name in [
        "DejaVu Sans Mono",
        "Liberation Mono",
        "Noto Sans Mono",
        "monospace",
    ] {
        if let Ok(f) = Font::load_with_family(name, size) {
            return Some(f);
        }
    }
    None
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(|a, b| a.partial_cmp(b).unwrap());
    values[values.len() / 2]
}

fn probe(label: &str, cols: u16, rows: u16) {
    let Some(mut f) = font(14.0) else {
        println!("skip {label}: no monospace font");
        return;
    };
    let mut terminal = Terminal::new(cols as usize, rows as usize).expect("terminal");
    // Dense, coloured text: every cell has a distinct non-default background
    // so the background pass takes the dense path and cannot skip work, and
    // the glyphs are all cached after the warm-up renders.
    let mut line = String::new();
    for row in 0..rows {
        line.clear();
        for col in 0..cols {
            let color = 16 + ((row as usize + col as usize) % 216);
            line.push_str(&format!("\x1b[48;5;{color}m\x1b[38;5;{color}mX"));
        }
        terminal.process(line.as_bytes());
        terminal.process(b"\r\n");
    }
    let metrics = f.metrics();
    let width = cols as u32 * metrics.width + 8;
    let height = rows as u32 * metrics.height + 8;
    let mut renderer = match OffscreenRenderer::new(width, height) {
        Ok(r) => r,
        Err(e) => {
            println!("skip {label}: {e}");
            return;
        }
    };
    if let Err(e) = renderer.enable_gpu_profiling() {
        println!("skip {label}: {e}");
        return;
    }
    // Warm the atlas and pipelines.
    for _ in 0..5 {
        let _ = renderer.render(&mut terminal, &mut f);
    }
    let metrics = f.metrics();
    let cell_h = metrics.height;
    let min = |values: &[f64]| values.iter().copied().fold(f64::INFINITY, f64::min);
    let timing = |renderer: &OffscreenRenderer| {
        renderer
            .gpu_profile()
            .and_then(|t| t.frame)
            .map(|ns| ns / 1e6)
    };
    // Isolate the fragment path with damaged bands (every row has a
    // non-default background and its glyphs are already in the atlas):
    // readback, barriers and both draws still run, only the band's fragments
    // are shaded. Alternating band heights keep warm-up drift out of the
    // comparison between the two.
    let mut small = Vec::new();
    let mut large = Vec::new();
    for _ in 0..60 {
        renderer.set_damage(Some((0, 0, width, cell_h)));
        let _ = renderer.render(&mut terminal, &mut f);
        small.extend(timing(&renderer));
        renderer.set_damage(Some((0, 0, width, cell_h * 8)));
        let _ = renderer.render(&mut terminal, &mut f);
        large.extend(timing(&renderer));
    }
    renderer.set_damage(None);
    let mut gpu = Vec::new();
    let mut cpu = Vec::new();
    for _ in 0..60 {
        let start = Instant::now();
        let _ = renderer.render(&mut terminal, &mut f);
        cpu.push(start.elapsed().as_secs_f64() * 1e3);
        gpu.extend(timing(&renderer));
    }
    println!(
        "{label} {cols}x{rows}: full gpu median {:.3} (min {:.3}); 1-row band median {:.3} (min {:.3}); 8-row band median {:.3} (min {:.3}); per extra row ~{:.3} ms; cpu render median {:.3} ms",
        median(gpu.clone()),
        min(&gpu),
        median(small.clone()),
        min(&small),
        median(large.clone()),
        min(&large),
        (median(large.clone()) - median(small.clone())) / 7.0,
        median(cpu),
    );
}

#[test]
fn background_fragment_gpu_probe() {
    probe("1080p-ish", 239, 63);
    probe("120x40", 120, 40);
}
