# Performance regression — before/after on the reference hardware

Hardware: Ryzen 3 3250U, Vega 3 RADV (GPU work not timed here beyond
the existing readback suites). Method: `cargo bench --offline
-p izar-core -p izar-text` (release, harness=false custom mains).
These benches are single-run means (control_events uses interleaved
min/median); treat <10% deltas as noise. System load was low
(0.07–0.26) during runs.

## Core control-event corpus (HYPERNOVA, 11.99 MB — best methodology)

| Metric | Run 1 | Run 2 | Delta |
| --- | --- | --- | --- |
| parser min | 736.98 MB/s (30.8 ns/event) | 746.49 MB/s (30.4 ns) | within noise |
| core min | 137.50 MB/s (164.8 ns) | 135.05 MB/s (167.8 ns) | within noise |

Both runs are release builds of campaign code (Run 2 after the
`a238152` prune amortization, which does not touch this corpus);
agreement shows run-to-run noise for these mains. No pre-campaign
release baseline was captured for this corpus — the numbers embedded
in the baseline `cargo test` log are debug-profile and not comparable,
so no before/after claim is made from them.

## Workloads (release, ns/iteration, 1 MiB sustained classes)

- ASCII parser 4 KiB: ~0.8 µs. CSI movement 8 KiB: ~83–119 µs
  (run-to-run spread typical of these single-shot mains).
- Sustained ASCII 1 MiB: ~5.2 ms. Unicode: ~13 ms. CJK: ~8 ms.
  Emoji clusters: ~84 ms. All in the same range as baseline runs.
- Text: glyph cache hit 17.2 ns, shaped-grapheme cache hit 28.1 ns,
  Arabic shape+rasterize 14.2 ms per iteration of its loop — the
  Fontconfig change touches only cache-miss resolution, not hits.

## Regression found and fixed (`a238152`)

`sustained Unicode links (history=10000)` measured 32.6 s after the
OSC 8 prune change (vs 18.8 ms with history=0): the prune scanned all
retained rows on every link once the 4096-id cap filled. Amortizing
the scan (immediate at first cap hit, then at most once per 4096
rejected attempts) restored 28.2 ms. This is the campaign's only
measured regression and it is fixed and re-measured.

## Caveats

- No cross-emulator comparison was run in this campaign (the
  `tools/terminal-bench` harness exists and its 61 unit tests are
  part of the suite, but no comparative numbers are claimed here).
- Startup, input-to-photon latency, RSS/PSS and idle CPU were not
  re-measured; the SIGCHLD change adds no polling (signal-driven),
  and Fontconfig adds one `FcInit` + match per family resolution at
  startup/reload only.
