//! Opt-in host intervals; none of these measure display presentation latency.
use std::time::{Duration, Instant};

use izar_render::{GpuFrameTimings, RenderTimings};

const RETAINED: usize = 256;
const NAMES: [&str; 18] = [
    "parse",
    "font_resize",
    "window_resize",
    "zoom_reflow",
    "frame_total",
    "prepare",
    "fence_wait",
    "acquire",
    "upload",
    "record_submit",
    "present_call",
    "surface_rebuild",
    "input_to_present",
    "pty_to_present",
    "gpu_frame",
    "gpu_render",
    "gpu_transfer",
    "pty_read",
];

pub fn flag(name: &str) -> Result<bool, std::io::Error> {
    // IZAR_* is the current name; the AURA_* name from before the rename is
    // still honoured when the IZAR_* one is unset, so existing scripts keep
    // working. IZAR_PERF etc. take precedence when both are set.
    let legacy = legacy_name(name);
    let (name, value): (String, Option<std::ffi::OsString>) = match std::env::var_os(name) {
        Some(value) => (name.to_owned(), Some(value)),
        None => match legacy {
            Some(legacy) => {
                let value = std::env::var_os(&legacy);
                (legacy, value)
            }
            None => (name.to_owned(), None),
        },
    };
    match value {
        None => Ok(false),
        Some(value) if value == "0" => Ok(false),
        Some(value) if value == "1" => Ok(true),
        _ => Err(std::io::Error::other(format!("{name} must be 0 or 1"))),
    }
}

/// The pre-rename AURA_* spelling of an IZAR_* variable.
fn legacy_name(name: &str) -> Option<String> {
    name.strip_prefix("IZAR_")
        .map(|rest| format!("AURA_{rest}"))
}

#[derive(Clone)]
struct Samples {
    values: [Duration; RETAINED],
    count: u64,
    next: usize,
    maximum: Duration,
    total: Duration,
}

impl Default for Samples {
    fn default() -> Self {
        Self {
            values: [Duration::ZERO; RETAINED],
            count: 0,
            next: 0,
            maximum: Duration::ZERO,
            total: Duration::ZERO,
        }
    }
}

impl Samples {
    fn add(&mut self, value: Duration) {
        self.values[self.next] = value;
        self.next = (self.next + 1) % RETAINED;
        self.count = self.count.saturating_add(1);
        self.maximum = self.maximum.max(value);
        self.total += value;
    }

    fn summary(&self) -> Option<(usize, [Duration; 3])> {
        let retained = self.count.min(RETAINED as u64) as usize;
        if retained == 0 {
            return None;
        }
        let mut sorted = self.values;
        sorted[..retained].sort_unstable();
        Some((
            retained,
            [50usize, 95, 99].map(|percentile| sorted[(retained * percentile).div_ceil(100) - 1]),
        ))
    }

    /// The retained ring in insertion order; callers sort if they need to.
    fn values(&self) -> impl Iterator<Item = Duration> + '_ {
        let retained = self.count.min(RETAINED as u64) as usize;
        self.values[..retained].iter().copied()
    }
}

pub struct Perf {
    window_start: Option<Instant>,
    stages: [Samples; NAMES.len()],
    render_calls: u64,
    /// Keep every retained sample instead of only the interval summary.
    samples: bool,
    next_block: u64,
}

impl Perf {
    pub fn new(enabled: bool) -> Self {
        Self {
            window_start: enabled.then(Instant::now),
            stages: std::array::from_fn(|_| Samples::default()),
            render_calls: 0,
            samples: false,
            next_block: 0,
        }
    }
    /// Also prints every retained sample, for offline quantiles over the raw
    /// data rather than the terminal's own ring summary.
    pub fn set_samples(&mut self, samples: bool) {
        self.samples = samples;
    }
    pub fn enabled(&self) -> bool {
        self.window_start.is_some()
    }
    pub fn start(&self) -> Option<Instant> {
        self.enabled().then(Instant::now)
    }
    pub fn finish(&mut self, stage: &str, start: Option<Instant>) {
        if let Some(start) = start {
            self.add(stage, Some(start.elapsed()));
        }
    }
    fn add(&mut self, stage: &str, elapsed: Option<Duration>) {
        if !self.enabled() {
            return;
        }
        if let Some(elapsed) = elapsed {
            let index = NAMES
                .iter()
                .position(|name| *name == stage)
                .expect("known timing stage");
            self.stages[index].add(elapsed);
        }
    }
    pub fn surface_rebuild(&mut self, elapsed: Option<Duration>) {
        self.add("surface_rebuild", elapsed);
    }
    pub fn renderer(&mut self, timings: RenderTimings) {
        if !self.enabled() {
            return;
        }
        self.render_calls += 1;
        for (stage, elapsed) in [
            ("prepare", timings.prepare),
            ("fence_wait", timings.fence_wait),
            ("acquire", timings.acquire),
            ("upload", timings.upload),
            ("record_submit", timings.record_submit),
            ("present_call", timings.present_call),
            ("surface_rebuild", timings.surface_rebuild),
        ] {
            self.add(stage, elapsed);
        }
    }
    /// Adds GPU spans when timestamp queries were enabled and available.
    pub fn gpu(&mut self, timings: Option<GpuFrameTimings>) {
        if !self.enabled() {
            return;
        }
        let Some(timings) = timings else {
            return;
        };
        let nanos = |span: Option<f64>| span.map(|ns| Duration::from_nanos(ns.max(0.0) as u64));
        for (stage, elapsed) in [
            ("gpu_frame", nanos(timings.frame)),
            ("gpu_render", nanos(timings.render)),
            ("gpu_transfer", nanos(timings.transfer)),
        ] {
            self.add(stage, elapsed);
        }
    }
    /// Emits one machine-parsable block per window so a benchmark can keep
    /// every sample instead of only the terminal's summary line.
    pub fn maybe_report(&mut self) {
        let Some(start) = self.window_start else {
            return;
        };
        let elapsed = start.elapsed();
        if elapsed < Duration::from_secs(5) {
            return;
        }
        let block = self.next_block;
        self.next_block += 1;
        eprintln!(
            "izar perf: block={block} window_s={:.3} render_calls={} render_calls/s={:.2} host_intervals",
            elapsed.as_secs_f64(),
            self.render_calls,
            self.render_calls as f64 / elapsed.as_secs_f64()
        );
        if self.samples {
            for (name, samples) in NAMES.iter().zip(&mut self.stages) {
                for value in samples.values() {
                    eprintln!(
                        "izar perf-sample: {name} {:.3}",
                        value.as_secs_f64() * 1000.0
                    );
                }
            }
        }
        for (name, samples) in NAMES.iter().zip(&mut self.stages) {
            if let Some((retained, quantiles)) = samples.summary() {
                let [p50, p95, p99] = quantiles.map(|d| d.as_secs_f64() * 1000.0);
                eprintln!(
                    "izar perf: {name} n={} retained={retained} p50={p50:.3} p95={p95:.3} p99={p99:.3} max={:.3} ms",
                    samples.count,
                    samples.maximum.as_secs_f64() * 1000.0
                );
                eprintln!(
                    "izar perf-total: {name} total_ms={:.3}",
                    samples.total.as_secs_f64() * 1000.0
                );
            }
            *samples = Samples::default();
        }
        self.render_calls = 0;
        self.window_start = Some(Instant::now());
    }
}

/// Opt-in startup attribution. Enabled by `IZAR_PERF=1`, it prints one line
/// per stage with the exclusive time of that stage and the running total, so a
/// slow startup can be attributed instead of guessed. Disabled, `mark` does
/// nothing and returns `None`.
pub struct StartupTrace {
    enabled: bool,
    origin: Instant,
    last: Instant,
}

impl StartupTrace {
    pub fn new(enabled: bool) -> Self {
        let now = Instant::now();
        Self {
            enabled,
            origin: now,
            last: now,
        }
    }

    /// Records a stage boundary. Returns the stage's exclusive duration in
    /// microseconds when tracing is enabled.
    pub fn mark(&mut self, stage: &str) -> Option<u128> {
        if !self.enabled {
            return None;
        }
        let now = Instant::now();
        let stage_us = now.duration_since(self.last).as_micros();
        let total_us = now.duration_since(self.origin).as_micros();
        eprintln!("IZAR_STARTUP stage={stage} stage_us={stage_us} total_us={total_us}");
        self.last = now;
        Some(stage_us)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn us(value: u64) -> Duration {
        Duration::from_micros(value)
    }
    #[test]
    fn startup_trace_is_silent_when_disabled_and_times_stages_when_enabled() {
        let mut off = StartupTrace::new(false);
        assert_eq!(off.mark("config"), None);
        let mut on = StartupTrace::new(true);
        assert!(on.mark("config").is_some());
        assert!(on.mark("font").is_some());
    }
    #[test]
    fn empty_single_and_even_nearest_rank() {
        let mut samples = Samples::default();
        assert_eq!(samples.summary(), None);
        samples.add(us(4));
        assert_eq!(samples.summary(), Some((1, [us(4); 3])));
        samples.add(us(2));
        assert_eq!(samples.summary(), Some((2, [us(2), us(4), us(4)])));
    }
    #[test]
    fn ring_keeps_recent_quantiles_and_interval_maximum() {
        let mut samples = Samples::default();
        samples.add(us(10_000));
        for n in 1..=300 {
            samples.add(us(n));
        }
        assert_eq!(samples.count, 301);
        assert_eq!(samples.summary(), Some((256, [us(172), us(288), us(298)])));
        assert_eq!(samples.maximum, us(10_000));
        assert_eq!(samples.total, us(55_150));
    }
    #[test]
    fn unreached_stages_have_no_samples() {
        let mut perf = Perf::new(true);
        perf.renderer(RenderTimings {
            prepare: Some(us(2)),
            acquire: Some(us(3)),
            ..RenderTimings::default()
        });
        assert_eq!(perf.stages[5].count, 1);
        assert_eq!(perf.stages[7].count, 1);
        for index in (0..NAMES.len()).filter(|&index| index != 5 && index != 7) {
            assert_eq!(perf.stages[index].count, 0);
        }
        let mut off = Perf::new(false);
        assert!(off.start().is_none());
        off.renderer(RenderTimings {
            prepare: Some(us(2)),
            ..RenderTimings::default()
        });
        assert_eq!(off.stages[5].count, 0);
    }
}
