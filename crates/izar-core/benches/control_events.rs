//! Per-event cost of terminal control sequences.
//!
//! The HYPERNOVA campaign reported ~110 ns per control event and ~55% of
//! parse time in event dispatch under a flood. This bench isolates the
//! parser (syntax -> events) from the terminal core (event -> state) for
//! the control sequences real programs emit, so each layer can be priced
//! separately. Printable text is measured for contrast.
//!
//! The host is shared, so every figure is ROUNDS interleaved rounds and the
//! minimum (least-interfered) round is reported alongside the median.

use std::hint::black_box;
use std::time::Instant;

use izar_core::{Parser, ParserEvent, Terminal};

const ROUNDS: usize = 7;

fn stats(mut samples: Vec<f64>) -> (f64, f64) {
    samples.sort_by(f64::total_cmp);
    (samples[0], samples[samples.len() / 2])
}

fn run_rounds(mut body: impl FnMut() -> f64) -> (f64, f64) {
    stats((0..ROUNDS).map(|_| body()).collect())
}

fn print_line(name: &str, (min, median): (f64, f64), unit: &str) {
    println!("{name:<26} min {min:7.1}   median {median:7.1} {unit}");
}

/// Prices one control sequence plus one printable byte by event count.
fn per_event(name: &str, sequence: &[u8]) {
    const ITERATIONS: usize = 2_000;

    let mut expected = 0usize;
    let mut parser = Parser::new();
    parser.feed(sequence, |event| {
        if matches!(
            event,
            ParserEvent::Csi(_) | ParserEvent::Control(_) | ParserEvent::Escape { .. }
        ) {
            expected += 1;
        }
    });
    assert_eq!(expected, 1, "{name}: expected exactly one control event");

    let mut terminal = Terminal::new(120, 40).expect("fixed dimensions are valid");
    let core = run_rounds(|| {
        for _ in 0..ITERATIONS / 10 {
            black_box(terminal.process(sequence));
        }
        let start = Instant::now();
        for _ in 0..ITERATIONS {
            black_box(terminal.process(black_box(sequence)));
        }
        start.elapsed().as_nanos() as f64 / ITERATIONS as f64
    });

    let mut parser = Parser::new();
    let syntax = run_rounds(|| {
        for _ in 0..ITERATIONS / 10 {
            parser.feed(sequence, |event| {
                black_box(&event);
            });
        }
        let start = Instant::now();
        for _ in 0..ITERATIONS {
            parser.feed(black_box(sequence), |event| {
                black_box(&event);
            });
        }
        start.elapsed().as_nanos() as f64 / ITERATIONS as f64
    });

    println!("{name}");
    print_line("  core", core, "ns/event");
    print_line("  parser", syntax, "ns/event");
}

fn main() {
    // One SGR reset per repeat: the most common control sequence.
    per_event("SGR reset", b"\x1b[0mX");
    // A typical shell prompt color change.
    per_event("SGR fg 256", b"\x1b[38;5;12mX");
    // Truecolor, the most expensive SGR shape.
    per_event("SGR truecolor fg", b"\x1b[38;2;12;171;52mX");
    // Several attributes in one sequence.
    per_event("SGR multi", b"\x1b[1;4;31mX");
    // Cursor positioning, emitted by every full-screen TUI frame.
    per_event("CUP", b"\x1b[12;40H");
    // Erase line, common in prompts and editors.
    per_event("EL", b"\x1b[K");
    // Private mode set, emitted by alternate-screen switching.
    per_event("DEC mode", b"\x1b[?25l");
    // Line feed, the per-line control of ordinary output.
    per_event("LF", b"\n");

    // Parser-only: syntax to event, discarding the event.
    let sgr_stream = b"\x1b[0m\x1b[1;31m\x1b[38;5;12m\x1b[38;2;12;171;52mx".repeat(256);
    let mut terminal = Terminal::new(120, 40).expect("fixed dimensions are valid");
    let stream = run_rounds(|| {
        let start = Instant::now();
        black_box(terminal.process(black_box(&sgr_stream)));
        start.elapsed().as_nanos() as f64
    });
    println!("control stream ({} bytes)", sgr_stream.len());
    print_line("  core", stream, "ns/stream");

    // Historical corpus (HYPERNOVA ascii-mix). Counts the control events
    // (CSI, ESC, C0) the parser emits so the cost can be quoted per event,
    // the same unit as the inherited ~110 ns figure.
    let corpus = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../benchmarks/hypernova/corpus/ascii-mix.txt"
    ))
    .expect("HYPERNOVA ascii-mix corpus");
    let mut controls = 0usize;
    let mut parser = Parser::new();
    parser.feed(&corpus, |event| {
        if matches!(
            event,
            ParserEvent::Csi(_) | ParserEvent::Control(_) | ParserEvent::Escape { .. }
        ) {
            controls += 1;
        }
    });
    let corpus_core = run_rounds(|| {
        let mut terminal = Terminal::new(120, 40).expect("fixed dimensions are valid");
        let start = Instant::now();
        black_box(terminal.process(black_box(&corpus)));
        start.elapsed().as_nanos() as f64
    });
    let corpus_parse = run_rounds(|| {
        let mut parser = Parser::new();
        let start = Instant::now();
        let mut events = 0usize;
        parser.feed(black_box(&corpus), |_| events += 1);
        let elapsed = start.elapsed().as_nanos() as f64;
        black_box(events);
        elapsed
    });
    println!(
        "HYPERNOVA ascii-mix corpus ({} bytes, {controls} control events)",
        corpus.len()
    );
    println!(
        "  parser        min {:7.2} MB/s   per control event {:6.1} ns",
        corpus.len() as f64 * 1_000.0 / corpus_parse.0,
        corpus_parse.0 / controls as f64
    );
    println!(
        "  core (full)   min {:7.2} MB/s   per control event {:6.1} ns",
        corpus.len() as f64 * 1_000.0 / corpus_core.0,
        corpus_core.0 / controls as f64
    );
}
