# OPERATION IZAR - HYPERNOVA (Campaign IV)

Date: 2026-12-04. Platform: ASUS VivoBook X412DAP / Ryzen 3 3250U (2C/4T
Zen, AVX2/FMA) / Radeon Vega 3 (GFX9, RAVEN2) / Arch / Xorg / RADV.
Branch `engineering/izar-hypernova`; base FINAL LIGHT checkpoint c1f99b3.
Verdict: **HYPERNOVA_WITH_LIMITATIONS**.

## What the campaign established

The directive's first instruction was not to assume Vulkan is the problem.
The measurements say the GPU raster is *not* the problem for ordinary
terminal work, and the presentation call on the event-loop thread is:

1. **Presentation blocks the event loop (WSI), not the parser.**
   `vkQueuePresentKHR` runs on the reactor thread. On the owner's real display
   it costs 0.044 ms (inherited LUMEN); under software WSI (Xvfb, lavapipe) it
   costs 5-18 ms and sets the frame cadence. On Vega 3 the GPU span for
   typical damage is tens of microseconds against that present.
2. **The PTY drain was capped per pass.** Raising it to 64 reads and then to
   a 256 KiB byte budget raised ingest from 3.34-3.54 to 5.27-5.49 MB/s
   (+58%) with present cadence unchanged. Committed.
3. **Damage is row-granular on the CPU side.** A column-span hint was
   measured (HN-EXP-001) and did not pay: accumulated spans are full-row.
4. **Per-frame fixed costs.** Deepening the swapchain did not help
   (HN-EXP-002): acquire and fence wait are already ~3 us.
5. **Single-thread CPU headroom is thin on 2 cores.** By design (no worker
   threads), so wins must come from doing less work per byte, not parallelism.

## Optimizations integrated

| change | commit | measured effect |
| --- | --- | --- |
| resolve the viewport row once per dirty row | 0a3f091 | prepare p50 0.542 -> 0.449 ms (-17%) |
| skip redundant per-cell work on the parse path | b5bc100 | prepare p50 halved (0.438 -> 0.215 ms) |
| PTY drain: 64 reads, then a 256 KiB byte budget | b52256b, 8951987 | ingest +58%, present cadence unchanged |

Everything else was measured and rejected, and the rejections are kept:
column-span damage, a deeper swapchain, scrollback row recycling, the dense
background reciprocal divide, vertex-shader instance expansion, and fat LTO
(`reports/hypernova/experiments.jsonl`, HN-EXP-001..008).

## GPU renderer (Vega 3, GFX9)

Full glyph grid 174x41 at 1080p: ~924 us (~5.3 ns per glyph instance).
Backgrounds everywhere: 2.4 ms. Glyphs over backgrounds: 3.1 ms. Damage
scales with area with an ~85 us floor: one cell 87 us, 10% 224 us. The dense
background fragment path (integer divide, SSBO load, branch, unpack) is the
most expensive ordinary shading path; the one experiment aimed at it was 27%
slower and broke the boundary test. Sparse instancing with 10% painted cells
costs 246-268 us, a quarter of dense.

## Memory, scroll, layout

- History is bounded: 19.5 MiB for 10 000 plain rows, 86 MiB worst-case
  grapheme-heavy rows. The only outlier is `Option<String>` graphemes.
- Ring scroll is O(1) in height: 369 ns per row at 174x41. Sidecar teardown on
  dense styled lines is 7 us/line, three orders below a frame.
- Cell layout is 16 B in one contiguous row allocation, fixed-capacity CSI,
  no layout-driven stall measured.

## Latency and throughput

- Input to present on Xvfb: p50 5.48 ms, p95 11.65 ms, almost all
  `present_call`. On the real display the present is ~0.044 ms and the same
  app-side work is ~0.1 ms.
- End-to-end under software WSI: 1669-1676 KiB/s short lines, 11.4-11.9
  MB/s corpus. Parser microbenchmark: ~168 MB/s sustained ASCII.
- Competitive (same software WSI): izar ahead of xterm on both workloads and
  ahead of kitty on short lines; behind alacritty and, on the SGR-heavy
  corpus, kitty.
- Under two CPU-bound competitors the cadence falls ~49 -> ~32/s smoothly;
  no stall, no unbounded queue.

## Compiler, simplification, literature

Fat LTO + `codegen-units = 1` gives a 23% smaller binary and no measurable
throughput or latency change; not adopted. The simplification review proposes
no code change: each candidate either is the thing measured and rejected or
trades a bounded cost for an API change with no measured benefit. Prior art
items in `literature.md` are each tied to a measured state of Izar.

## Acceptance

`reports/hypernova/acceptance.json` records H-G01..H-G40. All correctness
and invariant gates pass. The aspirational performance gates (H-G16..H-G25)
were measured and not reached under software WSI; they are marked as such,
not adjusted after the fact. H-G26..H-G30 are partial improvements. Research
gates pass; the independent audit (H-G40) is partial because it reviewed the
reports rather than the raw runs.

## Verification of the final tree

Run on the campaign head with the release binary
sha256 `ccc61e4ea5aa5af768ecbfbfcc6cb84143b4c1ffcb8c2cf4382d81144df02bbe`:

- `cargo fmt --all -- --check`: clean
- `cargo check --workspace --all-targets --all-features --locked`: clean
- `cargo clippy ... -D warnings`: clean
- `cargo test --workspace --all-targets --all-features --locked`: all pass
  (including the offscreen GPU tests)
- `cargo build --release --locked`: built
- `tests/x11_daily_use.py` on a dedicated Xvfb display: 9 PASS, exit 0
- `tests/e2e_shell_smoke.sh`: PASS
- `tests/x11_diagnostics.py ... release`: 6 PASS

The Vulkan validation layers are not installed on this system, so the
validation gates rest on the offscreen tests, differential tests and the X11
suites; see `limitations.md`.

## Where the next campaign would look

Present is the ceiling under software WSI; on the real display the parser's
SGR/Unicode path is the CPU-side gap against the competitors. A follow-up
would attack the Control-event cost (~110 ns/event, ~55% of parse) and the
sidecar-heavy row teardown, with the same invariants.
