//! QUASAR Q3: what a grapheme-heavy history costs and where.
//!
//! Fills a 120x41 grid with a 10 000-row history, one row scrolled per
//! line, reading VmRSS from /proc/self/status after each corpus. Every cell
//! is `e` + U+0301 (a combining grapheme), the same shape HYPERNOVA
//! measured at 86.3 MiB.
//!
//! `cargo run -p izar-core --release --example grapheme_memory`

use izar_core::Terminal;

fn rss_kib() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmRSS:") {
            return rest
                .trim()
                .trim_end_matches("kB")
                .trim()
                .parse()
                .unwrap_or(0);
        }
    }
    0
}

fn heap_allocated() -> u64 {
    // glibc mallinfo2: uordblks is bytes in use by the application.
    #[repr(C)]
    struct Mallinfo2 {
        arena: usize,
        ordblks: usize,
        smblks: usize,
        hblks: usize,
        hblkhd: usize,
        usmblks: usize,
        fsmblks: usize,
        uordblks: usize,
        fordblks: usize,
        keepcost: usize,
    }
    unsafe extern "C" {
        fn mallinfo2() -> Mallinfo2;
    }
    // SAFETY: mallinfo2 takes no arguments and returns a plain aggregate.
    unsafe { mallinfo2().uordblks as u64 }
}

fn fill(line: &[u8]) -> (u64, u64) {
    let before = (rss_kib(), heap_allocated());
    let mut terminal = Terminal::new(120, 41).unwrap();
    terminal.set_scrollback_limit(10_000);
    for _ in 0..10_000 + 41 {
        terminal.process(line);
        terminal.process(b"\r\n");
    }
    let after = (rss_kib(), heap_allocated());
    std::hint::black_box(&terminal);
    (
        (after.0 - before.0) / 1024,
        (after.1 - before.1) / (1024 * 1024),
    )
}

fn main() {
    println!("grapheme_memory: 120x41 grid, 10 000-row history, MiB");
    let plain = vec![b'x'; 120];
    let grapheme = "e\u{301}".repeat(60).into_bytes();
    for (name, line) in [("plain ASCII", plain), ("every cell e+U+0301", grapheme)] {
        let (rss, heap) = fill(&line);
        println!("{name:<22} RSS {rss:>4} MiB   heap {heap:>4} MiB");
    }
}
