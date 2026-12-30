//! Long-running adversarial stress for a Vulkan driver (selected only by
//! the caller's `VK_DRIVER_FILES`): repeated renderer creation/destruction
//! at cycling sizes, continuous scroll workload, periodic RSS/PSS/USS
//! sampling. Emits one JSON line per sample plus a final summary line
//! with a least-squares RSS slope (KiB/s) computed after warmup.
//! Usage: `vrooom_stress [--seconds N] [--frames-per-cycle N]`

use izar_core::Terminal;
use izar_render::OffscreenRenderer;
use izar_text::Font;
use std::time::{Duration, Instant};

fn mem_kib() -> (u64, u64, u64, u64) {
    let mut rss = 0u64;
    let mut pss = 0u64;
    let mut privsum = 0u64;
    let mut hwm = 0u64;
    if let Ok(rollup) = std::fs::read_to_string("/proc/self/smaps_rollup") {
        for line in rollup.lines() {
            let mut parts = line.split_ascii_whitespace();
            let (Some(key), Some(value)) = (parts.next(), parts.next()) else {
                continue;
            };
            let parsed: u64 = value.parse().unwrap_or(0);
            match key {
                "Rss:" => rss = parsed,
                "Pss:" => pss = parsed,
                "Private_Clean:" | "Private_Dirty:" => privsum += parsed,
                _ => {}
            }
        }
    }
    if let Ok(status) = std::fs::read_to_string("/proc/self/status") {
        for line in status.lines() {
            if let Some(rest) = line.strip_prefix("VmHWM:") {
                hwm = rest
                    .split_ascii_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
            }
        }
    }
    (rss, pss, privsum, hwm)
}

fn parse_arg(name: &str, default: u64) -> Result<u64, String> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == name {
            let value = args.next().ok_or_else(|| format!("{name} needs a value"))?;
            return value
                .parse()
                .map_err(|_| format!("invalid {name}: {value}"));
        }
    }
    Ok(default)
}

fn main() {
    if let Err(error) = run() {
        eprintln!("vrooom_stress: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let seconds = parse_arg("--seconds", 600)?;
    let frames_per_cycle = parse_arg("--frames-per-cycle", 200)? as usize;
    let deadline = Instant::now() + Duration::from_secs(seconds);
    let mut font = Font::load(None, 18.0)?;
    let metrics = font.metrics();
    let sizes: [(usize, usize); 4] = [(174, 41), (116, 27), (58, 18), (232, 55)];

    let mut samples: Vec<(f64, u64)> = Vec::new();
    let start_all = Instant::now();
    let mut total_frames: usize = 0;
    let mut recreations: usize = 0;
    let mut errors: usize = 0;
    let mut last_sample = Instant::now() - Duration::from_secs(10);

    'outer: while Instant::now() < deadline {
        let (cols, rows) = sizes[recreations % sizes.len()];
        let width = metrics.width * cols as u32;
        let height = metrics.height * rows as u32;
        let renderer_result = OffscreenRenderer::new(width, height);
        let mut renderer = match renderer_result {
            Ok(renderer) => renderer,
            Err(error) => {
                errors += 1;
                eprintln!("create failed (cycle {recreations}): {error}");
                if errors > 3 {
                    return Err("too many renderer creation failures".into());
                }
                std::thread::sleep(Duration::from_millis(200));
                continue 'outer;
            }
        };
        recreations += 1;
        let mut terminal = Terminal::new(cols, rows).map_err(|e| format!("terminal: {e:?}"))?;
        terminal.process(b"stress");
        for frame in 0..frames_per_cycle {
            if Instant::now() >= deadline {
                break 'outer;
            }
            terminal.process(format!("\r\nstress {frame} {}", "y".repeat(cols / 2)).as_bytes());
            match renderer.render(&mut terminal, &mut font) {
                Ok(pixels) => {
                    if pixels.is_empty() || pixels.iter().take(64).all(|&b| b == 0) {
                        return Err("render returned blank frame".into());
                    }
                    total_frames += 1;
                }
                Err(error) => {
                    errors += 1;
                    eprintln!("render failed: {error}");
                    break;
                }
            }
            if last_sample.elapsed() >= Duration::from_secs(5) {
                last_sample = Instant::now();
                let (rss, pss, uss, hwm) = mem_kib();
                let t = start_all.elapsed().as_secs_f64();
                samples.push((t, rss));
                println!(
                    "{{\"t_s\":{t:.1},\"rss_kib\":{rss},\"pss_kib\":{pss},\"uss_private_kib\":{uss},\"hwm_kib\":{hwm},\"frames\":{total_frames},\"recreations\":{recreations},\"errors\":{errors}}}",
                    t = t,
                );
            }
        }
        drop(renderer);
    }

    // Least-squares slope over samples after a 30 s warmup allowance.
    let warm: Vec<(f64, u64)> = samples
        .iter()
        .copied()
        .filter(|(t, _)| *t >= 30.0)
        .collect();
    let slope = |data: &[(f64, u64)]| -> f64 {
        if data.len() < 2 {
            return 0.0;
        }
        let n = data.len() as f64;
        let (sx, sy): (f64, f64) = data
            .iter()
            .fold((0.0, 0.0), |(sx, sy), (x, y)| (sx + x, sy + *y as f64));
        let (sxx, sxy): (f64, f64) = data.iter().fold((0.0, 0.0), |(sxx, sxy), (x, y)| {
            (sxx + x * x, sxy + x * *y as f64)
        });
        let denom = n * sxx - sx * sx;
        if denom == 0.0 {
            0.0
        } else {
            (n * sxy - sx * sy) / denom
        }
    };
    let (rss, pss, uss, hwm) = mem_kib();
    println!(
        "{{\"summary\":true,\"seconds\":{},\"frames\":{},\"recreations\":{},\"errors\":{},\"rss_kib\":{},\"pss_kib\":{},\"uss_private_kib\":{},\"hwm_kib\":{},\"rss_slope_kib_per_s_after30s\":{:.3},\"samples\":{}}}",
        start_all.elapsed().as_secs(),
        total_frames,
        recreations,
        errors,
        rss,
        pss,
        uss,
        hwm,
        slope(&warm),
        samples.len(),
    );
    Ok(())
}
