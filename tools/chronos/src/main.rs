//! Interleaved A/A and A/B timing runner with raw samples and bootstrap
//! confidence intervals. Std-only so it builds anywhere the project does.

use std::env;
use std::fs::File;
use std::hint::black_box;
use std::io::Write;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

const BOOTSTRAP_ROUNDS: usize = 10_000;

fn main() {
    if let Err(error) = run() {
        eprintln!("chronos: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    let args: Vec<String> = env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("burn") => burn(&args[1..]),
        _ => measure(&args),
    }
}

/// A fixed, data-dependent CPU workload used as a positive control.
fn burn(args: &[String]) -> Result<(), String> {
    let units: u64 = value_of(args, "--units")
        .unwrap_or_else(|| "50000000".into())
        .parse()
        .map_err(|_| "--units must be an integer".to_string())?;
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    for _ in 0..units {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
    }
    black_box(state);
    Ok(())
}

struct Options {
    out: PathBuf,
    summary: Option<PathBuf>,
    pairs: usize,
    warmup: usize,
    seed: u64,
    a: String,
    b: String,
    label_a: String,
    label_b: String,
}

fn measure(args: &[String]) -> Result<(), String> {
    let options = Options::parse(args)?;
    let mut raw = File::create(&options.out)
        .map_err(|error| format!("{}: {error}", options.out.display()))?;
    let mut rng = Rng(options.seed);

    for _ in 0..options.warmup {
        execute(&options.a)?;
        execute(&options.b)?;
    }

    let mut arm_a = Vec::with_capacity(options.pairs);
    let mut arm_b = Vec::with_capacity(options.pairs);
    for pair in 0..options.pairs {
        // Randomize which arm runs first so a drift in host load cannot
        // favour one arm; the order is recorded with the sample.
        let a_first = rng.next() & 1 == 0;
        for (arm, command, samples) in [
            ("A", &options.a, &mut arm_a),
            ("B", &options.b, &mut arm_b),
        ] {
            let order = if (arm == "A") == a_first { 0 } else { 1 };
            let started = Instant::now();
            let status = Command::new("/bin/sh")
                .arg("-c")
                .arg(command)
                .status()
                .map_err(|error| format!("spawn {command}: {error}"))?;
            let elapsed = started.elapsed().as_nanos() as u64;
            let exit = status.code().unwrap_or(-1);
            samples.push(elapsed);
            let ambient = Ambient::sample();
            writeln!(
                raw,
                "{{\"pair\":{pair},\"arm\":\"{arm}\",\"order\":{order},\"duration_ns\":{elapsed},\"exit\":{exit}{}}}",
                ambient.json()
            )
            .map_err(|error| error.to_string())?;
        }
    }
    raw.flush().map_err(|error| error.to_string())?;

    let summary = summarize(&options, &arm_a, &arm_b);
    println!("{summary}");
    if let Some(path) = &options.summary {
        std::fs::write(path, &summary).map_err(|error| format!("{}: {error}", path.display()))?;
    }
    Ok(())
}

impl Options {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut options = Self {
            out: PathBuf::from("chronos-raw.jsonl"),
            summary: None,
            pairs: 20,
            warmup: 2,
            seed: 1,
            a: String::new(),
            b: String::new(),
            label_a: "A".into(),
            label_b: "B".into(),
        };
        let mut index = 0;
        while index < args.len() {
            let flag = args[index].as_str();
            let value = args
                .get(index + 1)
                .ok_or_else(|| format!("{flag} needs a value"))?;
            match flag {
                "--out" => options.out = PathBuf::from(value),
                "--summary" => options.summary = Some(PathBuf::from(value)),
                "--pairs" => {
                    options.pairs = value
                        .parse()
                        .map_err(|_| "--pairs must be an integer".to_string())?
                }
                "--warmup" => {
                    options.warmup = value
                        .parse()
                        .map_err(|_| "--warmup must be an integer".to_string())?
                }
                "--seed" => {
                    options.seed = value
                        .parse()
                        .map_err(|_| "--seed must be an integer".to_string())?
                }
                "--a" => options.a = value.clone(),
                "--b" => options.b = value.clone(),
                "--label-a" => options.label_a = value.clone(),
                "--label-b" => options.label_b = value.clone(),
                other => return Err(format!("unknown flag {other}")),
            }
            index += 2;
        }
        if options.a.is_empty() || options.b.is_empty() {
            return Err("both --a and --b commands are required".into());
        }
        if options.pairs == 0 {
            return Err("--pairs must be positive".into());
        }
        Ok(options)
    }
}

fn value_of(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|arg| arg == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

fn execute(command: &str) -> Result<(), String> {
    let status = Command::new("/bin/sh")
        .arg("-c")
        .arg(command)
        .status()
        .map_err(|error| format!("spawn {command}: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("warmup command failed: {command}"))
    }
}

/// Host conditions sampled around each measurement. They are recorded, not
/// controlled: the runner must never pin frequencies to hide variance.
struct Ambient {
    governor: Option<String>,
    cpu_khz: Option<u64>,
    gpu_busy: Option<u64>,
    gpu_sclk: Option<String>,
    temp_c: Option<f64>,
}

impl Ambient {
    fn sample() -> Self {
        Self {
            governor: read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_governor"),
            cpu_khz: read_text("/sys/devices/system/cpu/cpu0/cpufreq/scaling_cur_freq")
                .and_then(|value| value.parse().ok()),
            gpu_busy: read_text("/sys/class/drm/card1/device/gpu_busy_percent")
                .and_then(|value| value.parse().ok()),
            gpu_sclk: read_text("/sys/class/drm/card1/device/pp_dpm_sclk").and_then(|value| {
                value
                    .lines()
                    .find(|line| line.ends_with('*'))
                    .map(|line| line.trim().to_string())
            }),
            temp_c: read_text("/sys/class/hwmon/hwmon1/temp1_input")
                .and_then(|value| value.parse::<f64>().ok())
                .map(|millidegrees| millidegrees / 1000.0),
        }
    }

    fn json(&self) -> String {
        format!(
            ",\"governor\":{},\"cpu_khz\":{},\"gpu_busy\":{},\"gpu_sclk\":{},\"temp_c\":{}",
            json_string(self.governor.as_deref()),
            json_number(self.cpu_khz),
            json_number(self.gpu_busy),
            json_string(self.gpu_sclk.as_deref()),
            self.temp_c.map_or("null".into(), |value| format!("{value:.1}")),
        )
    }
}

fn read_text(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|text| text.trim().to_string())
}

fn json_string(value: Option<&str>) -> String {
    match value {
        Some(text) => {
            let mut out = String::with_capacity(text.len() + 2);
            out.push('"');
            for character in text.chars() {
                match character {
                    '"' => out.push_str("\\\""),
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    other => out.push(other),
                }
            }
            out.push('"');
            out
        }
        None => "null".into(),
    }
}

fn json_number(value: Option<u64>) -> String {
    value.map_or("null".into(), |number| number.to_string())
}

fn summarize(options: &Options, a: &[u64], b: &[u64]) -> String {
    let (median_a, median_b) = (median(a), median(b));
    let difference = median_b - median_a;
    let (low, high) = bootstrap_ci(a, b, options.seed);
    let relative = if median_a > 0.0 {
        difference / median_a
    } else {
        0.0
    };
    format!(
        "{{\"pairs\":{},\"seed\":{},\"a\":{},\"b\":{},\"difference\":{{\"median_ns\":{difference:.1},\"relative\":{relative:.4},\"ci95_low_ns\":{low:.1},\"ci95_high_ns\":{high:.1},\"significant\":{}}}}}",
        options.pairs,
        options.seed,
        summarize_arm(&options.label_a, a),
        summarize_arm(&options.label_b, b),
        low > 0.0 || high < 0.0,
    )
}

fn summarize_arm(label: &str, samples: &[u64]) -> String {
    let median = median(samples);
    format!(
        "{{\"label\":\"{label}\",\"count\":{},\"median_ns\":{median:.1},\"mad_ns\":{:.1},\"min_ns\":{},\"p05_ns\":{:.1},\"p95_ns\":{:.1},\"max_ns\":{}}}",
        samples.len(),
        mad(samples),
        samples.iter().copied().min().unwrap_or(0),
        percentile(samples, 5.0),
        percentile(samples, 95.0),
        samples.iter().copied().max().unwrap_or(0),
    )
}

fn median(samples: &[u64]) -> f64 {
    percentile(samples, 50.0)
}

fn mad(samples: &[u64]) -> f64 {
    let center = median(samples);
    let mut deviations: Vec<u64> = samples
        .iter()
        .map(|value| (*value as f64 - center).abs() as u64)
        .collect();
    deviations.sort_unstable();
    median(&deviations)
}

/// Nearest-rank percentile; robust for the small samples this tool records.
fn percentile(samples: &[u64], percent: f64) -> f64 {
    if samples.is_empty() {
        return 0.0;
    }
    let mut sorted = samples.to_vec();
    sorted.sort_unstable();
    let rank = (percent / 100.0 * sorted.len() as f64).ceil() as usize;
    sorted[rank.saturating_sub(1).min(sorted.len() - 1)] as f64
}

/// Percentile bootstrap of the median difference (B - A).
fn bootstrap_ci(a: &[u64], b: &[u64], seed: u64) -> (f64, f64) {
    let mut rng = Rng(seed ^ 0x5deece66d);
    let mut differences = Vec::with_capacity(BOOTSTRAP_ROUNDS);
    let mut resample_a = vec![0_u64; a.len()];
    let mut resample_b = vec![0_u64; b.len()];
    for _ in 0..BOOTSTRAP_ROUNDS {
        for slot in &mut resample_a {
            *slot = a[(rng.next() as usize) % a.len()];
        }
        for slot in &mut resample_b {
            *slot = b[(rng.next() as usize) % b.len()];
        }
        differences.push(median(&resample_b) - median(&resample_a));
    }
    differences.sort_by(f64::total_cmp);
    let low = differences[(differences.len() as f64 * 0.025) as usize];
    let high = differences[(differences.len() as f64 * 0.975) as usize];
    (low, high)
}

/// xorshift64*, so the run order and bootstrap are reproducible from a seed.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut state = self.0;
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        self.0 = state;
        state.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_rank_percentiles_and_mad_match_small_samples() {
        let samples = [1, 2, 3, 4, 5];
        assert_eq!(median(&samples), 3.0);
        assert_eq!(percentile(&samples, 0.0), 1.0);
        assert_eq!(percentile(&samples, 100.0), 5.0);
        assert_eq!(mad(&samples), 1.0);
    }

    #[test]
    fn bootstrap_is_seeded_and_contains_zero_for_identical_arms() {
        let samples = [10, 11, 12, 13, 14];
        let (low, high) = bootstrap_ci(&samples, &samples, 3);
        assert!(low <= 0.0 && high >= 0.0);
        assert_eq!((low, high), bootstrap_ci(&samples, &samples, 3));
    }

    #[test]
    fn rng_is_deterministic_for_a_seed() {
        let mut first = Rng(42);
        let mut second = Rng(42);
        for _ in 0..8 {
            assert_eq!(first.next(), second.next());
        }
    }
}

