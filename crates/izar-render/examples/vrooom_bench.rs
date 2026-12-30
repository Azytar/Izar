//! Experimental driver-evaluation benchmark for RADV, Lavapipe, and VROOOM.
//!
//! Times renderer creation, the first frame (driver shader/JIT compile),
//! steady-state frames, a scroll workload, and renderer recreation at new
//! sizes. Frame times are wall-clock spans of `OffscreenRenderer::render`,
//! which includes the deterministic readback copy, so they overstate live
//! present latency equally on every driver. The final frame is hashed and
//! can be dumped raw for byte-for-byte cross-driver comparison.
//!
//! The driver is selected only by the caller's `VK_DRIVER_FILES`; this
//! program never changes global Vulkan configuration.
//! Usage: `vrooom_bench [--frames N] [--cols N] [--rows N] [--load KIND] [--dump PATH]`

use izar_core::Terminal;
use izar_render::OffscreenRenderer;
use izar_text::Font;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::time::Instant;

const FONT_SIZE: f32 = 18.0;

struct Config {
    frames: usize,
    dump: Option<String>,
    cols: usize,
    rows: usize,
    load: String,
    do_resize: bool,
}

fn parse_config() -> Result<Config, String> {
    let mut config = Config {
        frames: 120,
        dump: None,
        cols: 160,
        rows: 48,
        load: "ascii".into(),
        do_resize: true,
    };
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--frames" => {
                let value = args.next().ok_or("--frames needs a value")?;
                config.frames = value
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --frames: {value}"))?;
            }
            "--cols" => {
                config.cols = args
                    .next()
                    .ok_or("--cols needs a value")?
                    .parse()
                    .map_err(|_| "invalid --cols")?;
            }
            "--rows" => {
                config.rows = args
                    .next()
                    .ok_or("--rows needs a value")?
                    .parse()
                    .map_err(|_| "invalid --rows")?;
            }
            "--load" => {
                config.load = args.next().ok_or("--load needs a value")?;
            }
            "--no-resize" => config.do_resize = false,
            "--dump" => {
                config.dump = Some(args.next().ok_or("--dump needs a path")?);
            }
            other => return Err(format!("unknown argument: {other}")),
        }
    }
    if config.frames == 0 || config.cols == 0 || config.rows == 0 {
        return Err("--frames/--cols/--rows must be nonzero".into());
    }
    if !matches!(
        config.load.as_str(),
        "ascii" | "empty" | "unicode" | "emoji" | "alpha"
    ) {
        return Err(format!("unknown load: {}", config.load));
    }
    Ok(config)
}

fn percentile(values: &[f64], percent: usize) -> f64 {
    if values.is_empty() {
        return f64::NAN;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let index = (sorted.len() * percent).div_ceil(100).saturating_sub(1);
    sorted[index.min(sorted.len() - 1)]
}

fn status_value(key: &str) -> Option<u64> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|line| {
        let rest = line.strip_prefix(key)?;
        rest.trim().split_ascii_whitespace().next()?.parse().ok()
    })
}

fn fill(terminal: &mut Terminal, cols: usize, rows: usize, load: &str) {
    terminal.process(b"\x1b[?25l\x1b[H\x1b[2J");
    if load == "alpha" {
        terminal.process(b"\x1b[38;5;240m");
    }
    for row in 0..rows {
        terminal.process(format!("\x1b[{};1H", row + 1).as_bytes());
        let mut col = 0usize;
        while col < cols {
            let text: &str = match load {
                "empty" => " ",
                "unicode" => {
                    let units = ["\u{754c}", "\u{00e9}", "\u{0416}", "\u{3042}"];
                    let unit = units[(row + col) % units.len()];
                    if unit.chars().next().is_some_and(|c| c.len_utf8() > 1) && (row + col) % 2 == 1
                    {
                        col += 1;
                        unit
                    } else {
                        unit
                    }
                }
                "emoji" => {
                    if col + 1 < cols {
                        col += 1;
                        "\u{1f600}"
                    } else {
                        " "
                    }
                }
                _ => {
                    let ch = b"M888[\\] AaBb".as_slice()[col % 12] as char;
                    match ch {
                        '\\' => "\\\\",
                        other => {
                            let _ = other;
                            "M"
                        }
                    }
                }
            };
            if load == "ascii" {
                let ch = b"M888[\\] AaBb".as_slice()[col % 12] as char;
                terminal.process(format!("{ch}").as_bytes());
            } else {
                terminal.process(text.as_bytes());
            }
            col += 1;
        }
    }
    if load == "alpha" {
        terminal.process(b"\x1b[2m");
    }
}

fn main() {
    if let Err(error) = run() {
        eprintln!("vrooom_bench: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let config = parse_config()?;
    let mut font = Font::load(None, FONT_SIZE)?;
    let metrics = font.metrics();
    let cols = config.cols;
    let rows = config.rows;
    let width = metrics.width * cols as u32;
    let height = metrics.height * rows as u32;

    let init_start = Instant::now();
    let mut renderer = OffscreenRenderer::new(width, height)?;
    let init_ms = init_start.elapsed().as_secs_f64() * 1e3;

    let mut terminal = Terminal::new(cols, rows).map_err(|error| format!("terminal: {error:?}"))?;
    fill(&mut terminal, cols, rows, &config.load);

    let mut times_ms: Vec<f64> = Vec::with_capacity(config.frames);
    let mut first_ms = 0.0f64;
    let mut last_frame: Vec<u8> = Vec::new();
    for frame in 0..config.frames {
        let start = Instant::now();
        last_frame = renderer.render(&mut terminal, &mut font)?;
        let elapsed = start.elapsed().as_secs_f64() * 1e3;
        if frame == 0 {
            first_ms = elapsed;
        } else {
            times_ms.push(elapsed);
        }
    }

    // Scroll workload: mutate the grid every frame, then render hot.
    let mut scroll_ms: Vec<f64> = Vec::with_capacity(config.frames / 2);
    for frame in 0..config.frames / 2 {
        terminal.process(format!("\r\nscroll line {frame} {} ", "x".repeat(cols)).as_bytes());
        let start = Instant::now();
        last_frame = renderer.render(&mut terminal, &mut font)?;
        scroll_ms.push(start.elapsed().as_secs_f64() * 1e3);
    }

    // Resize workload: renderer recreation at three further sizes.
    let mut resize_ms: Vec<f64> = Vec::new();
    let resize_sizes: Vec<(u32, u32)> = if config.do_resize {
        vec![
            (width / 2, height / 2),
            (width * 3 / 2, height),
            (width, height * 2),
        ]
    } else {
        Vec::new()
    };
    for (w, h) in resize_sizes {
        let start = Instant::now();
        let mut resized = OffscreenRenderer::new(w, h)?;
        let pixels = resized.render(&mut terminal, &mut font)?;
        if pixels.is_empty() {
            return Err("resized render returned no pixels".into());
        }
        resize_ms.push(start.elapsed().as_secs_f64() * 1e3);
        drop(resized);
    }

    let mut hasher = DefaultHasher::new();
    last_frame.hash(&mut hasher);
    let frame_hash = format!("{:016x}", hasher.finish());
    if let Some(path) = &config.dump {
        std::fs::write(path, &last_frame).map_err(|error| format!("dump {path}: {error}"))?;
    }

    let frame_bytes = last_frame.len() as u64;
    println!(
        "{{\"init_ms\":{init_ms:.3},\"first_frame_ms\":{first_ms:.3},\
\"static_p50_ms\":{:.3},\"static_p95_ms\":{:.3},\"static_p99_ms\":{:.3},\
\"scroll_p50_ms\":{:.3},\"scroll_p95_ms\":{:.3},\
\"resize_create_first_ms\":{:?},\
\"width\":{width},\"height\":{height},\"cols\":{cols},\"rows\":{rows},\
\"frames\":{},\"load\":\"{}\",\"frame_bytes\":{},\"frame_hash\":\"{}\",\
\"rss_kib\":{},\"threads\":{}}}",
        percentile(&times_ms, 50),
        percentile(&times_ms, 95),
        percentile(&times_ms, 99),
        percentile(&scroll_ms, 50),
        percentile(&scroll_ms, 95),
        resize_ms,
        config.frames,
        config.load,
        frame_bytes,
        frame_hash,
        status_value("VmRSS:").unwrap_or(0),
        status_value("Threads:").unwrap_or(0),
    );
    Ok(())
}
