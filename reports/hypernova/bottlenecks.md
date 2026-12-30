# HYPERNOVA Phase I: the five bottlenecks

Date: 2026-12-04. Hardware: Ryzen 3 3250U (2C/4T Zen), Radeon Vega 3 (GFX9,
RAVEN2), 1920x1080@60 panel on the owner's Xorg. Measurements on the dedicated
Xvfb `:58` (1280x800, no DRI3) use the real RADV device for offscreen work and
software WSI for presentation; the real-display figures are inherited from the
LUMEN/FINAL LIGHT acceptance and are marked as such.

Method: `IZAR_PERF=1` stage histograms over 5 s windows, `/proc/<pid>/io`
`rchar` growth for parsed bytes, per-thread `/proc/<pid>/task/*/stat` CPU, the
`gpu_autopsy` offscreen timestamp example on RADV, and the terminal-vs-terminal
comparison under identical software WSI. Every number below is measured this
session unless marked inherited.

## What limits Izar today

1. **Presentation blocks the event loop (WSI), not the parser.**
   `vkQueuePresentKHR` is called on the reactor thread; with a 2-deep frame
   ring (`FRAMES = 2`) the next acquire/fence wait eventually stalls on the
   presentation engine. On Xvfb (software WSI) `present_call` p50 is 11.4 ms
   (corpus) / 8.4 ms (short lines) and the whole render cadence is 70-90/s;
   `frame_total` p50 12.2 ms is almost entirely `present_call`. On the real
   display (inherited LUMEN) `present_call` p50 is 0.044 ms, so the *shape* of
   the bottleneck is the same but its magnitude depends on the WSI. Present
   mode matters: mailbox 1669 KiB/s vs immediate 582 vs fifo 600 on the same
   flood (short lines, Xvfb).

2. **The PTY drain is capped per pass and the render pass gates it.**
   The reactor drains at most 16 x 16 KiB per epoll wakeup (`main.rs` token 2)
   and only then considers a frame. While a present is in flight the PTY grows
   in the kernel buffer; sustained end-to-end throughput for real terminal
   traffic is ~1.6 MiB/s for 11-byte lines (izar 1640/1635 KiB/s vs xterm
   1587-1602, kitty 1368-1449, alacritty 1738/1447 under identical conditions)
   and ~4.4-4.7 MiB/s for the mixed corpus. A `yes`-style flood reaches
   6766 KiB/s on the pre-campaign binary, but that is a different, easier
   workload and is not counted as reaching the 5.5 MB/s target for real
   terminal traffic (see acceptance.json, H-G20..H-G22: NOT_REACHED).
   The parser itself is <1% of wall time (parse p50 0.05 ms per 16 KiB batch),
   so the cap is the drain/render/present cycle, not the parser.

3. **Damage is row-granular on the CPU side.**
   `prepare_grid` rebuilds every column of each dirty row: rasterize, shape,
   atlas lookup, underline color, `gpu_cells` write, background counting
   (`aura-render/src/lib.rs` ~1897). Any single-cell change (cursor blink, a
   keystroke) costs one full row; on the GPU the damage rectangle is a row band
   (scissor), but the instance buffer still holds every cell. Measured
   offscreen on RADV: one cell 86.7 us, 1% damage 89.6 us, 10% 222.2 us,
   100% 933.1 us, full grid 932.0 us at 1080p. The fixed submission cost is
   25.3 us `gpu_frame` / 7.2 us `gpu_render`. `prepare` p50 is 0.68 ms per
   frame during a flood, second only to present.

4. **The render cadence pays per-frame fixed costs that do not scale with
   damage.** Even an `Update::Nothing` frame submits an empty command buffer,
   waits a binary semaphore and presents (deliberately: acquire/present
   ordering). At 70-90 render calls/s on Xvfb that is up to ~0.01 of a core
   of pure submission plus the WSI thread (~13%). The GPU frame cost at
   1080p is dominated by the full-instance draw: solid background 90.4 us
   `gpu_render` with 2313 us `gpu_frame` (the query round-trip dominates the
   offscreen measurement, not the GPU work).

5. **Single-threaded CPU headroom is already thin on 2 cores.**
   During a flood the main thread is ~59% of a core, a second izar thread
   ~16%, WSI swapchain ~13%, and four llvmpipe threads ~7-8% each (Xvfb's
   software WSI). The parser+grid+prepare work is one thread by design ("no
   worker threads"), so any CPU-side win must come from doing less work per
   byte/row, not from parallelism.

## What does not limit Izar (measured, so not worth optimizing first)

- **Parser throughput.** 4 KiB ASCII parse 2108.6 ns; 1 MB sustained ASCII
  6.05 ms (~173 MB/s) in the microbenchmark, hundreds of times faster than
  the live pipeline's 1.6-4.7 MB/s.
- **Acquire and fence wait.** p50 0.003-0.004 ms on Xvfb; 0.029 ms inherited
  on the real display.
- **Upload and record/submit.** p50 0.03 ms each during the flood.
- **GPU raster at 1080p for glyph-only content.** 932 us `gpu_render` for the
  full grid offscreen; a background flood + glyphs is 3141 us. The real
  display's WSI frame p50 (inherited) is 0.668 ms.

## The Xvfb caveat

Xvfb has no DRI3, so the swapchain path uses lavapipe (llvmpipe) and the
present is a software copy. Absolute present numbers are a software floor;
relative comparisons (present mode, max_fps, terminal-vs-terminal, damage
curve, per-thread split) are valid because all arms run under the same
conditions. The RADV raster and offscreen numbers are real GFX9 numbers.

## Consequence for the rest of the campaign

The directive's "do not start by assuming Vulkan is the problem" resolves as:
the GPU raster is not the problem for glyph work; the *WSI present call and
its position on the event-loop thread* is. The highest-value experiments are
(a) decoupling present from the drain/prepare path or deepening the frame
ring, (b) column-granular damage so a one-cell change does not repaint a row,
(c) making the PTY drain independent of render completion, and only then
(d) parser/SIMD work, which the numbers say is already far from the limit.
