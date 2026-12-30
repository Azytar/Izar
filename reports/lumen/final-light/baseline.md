# FINAL LIGHT M0: inherited state and reproduced baseline

Date: 2026-12-03. Branch `engineering/izar-final-light`, inherited from LUMEN
(`LUMEN_PARTIAL`). No owner file was overwritten; the only working-tree changes
are this campaign's own instrumentation (`AURA_PERF_SAMPLES` in
`crates/aura-app/src/perf.rs` and one line in `main.rs`) and the harness under
`benchmarks/final-light/`.

## Environment (B3)

| Item | Value |
| --- | --- |
| rustc / cargo | 1.100.0 / 1.100.0 |
| Kernel | 7.3.4-x412dap-r2 |
| GPU / driver | AMD Radeon Vega 3 Graphics (RADV RAVEN2), Mesa RADV, Vulkan 1.4.363 |
| Memory | UMA (system RAM) |
| Display | Xorg, 1920x1080 |
| SCLK | 400 MHz (index 1, `*`), 3 DPM levels 200/400/1200 MHz |
| Config | `~/.config/aura/config.toml`, FiraCode Nerd 14 px, 120x32 cells, mailbox |
| Grid for the B3 comparison | 239x63 cells (1080p, 14 px) via `[window] columns/lines` |

The B3 manifest (`benchmarks/lumen/manifests/2026-12-03-b3.md`) is reproduced to
within noise: WSI `gpu_frame` p50 0.61-0.63 ms, p95 0.72-0.73 ms (B3: p50
0.668, p95 0.793), `present_call` p50 0.037 (B3 0.044), `acquire` p50 0.025
(B3 0.029). Offscreen renderer measurements were reproduced in the LUMEN phase
(full grid 910.7 vs 927.5 us, backgrounds 3748 vs 3750 us, one cell 87.4 vs
86.6 us, minimum submit 19.4 vs 19.2 us, clear 86.4 vs 90.2 us).

## WSI frame production (60 Hz panel, mailbox, max_fps 120)

| Load | Renders/s | gpu_frame p50 | p95 |
| --- | --- | --- | --- |
| idle | 0 after startup | 0.53 ms | 0.64 ms |
| flood (sustained `seq` stream) | 111-113 | 0.61 ms | 0.73 ms |
| btop TUI | sustained frames | 0.55 ms | 2.9 ms (first btop frame) |

Sustained load confirms the present path sustains ~2 renders per vsync with
mailbox at max_fps 120 (one per 8.3 ms interval), so frame production is not
blocked; under flood the GPU frame time stays far below the vsync interval and
the limiter is the configured frame interval, not the GPU.

## Harness notes

- This X session has **no window manager**. `xdotool windowactivate` fails;
  real input focus must be set with `xdotool windowfocus` on the top-level
  window that `xwininfo` reports as `IsViewable`. `xdotool type --window` sends
  events no focused client processes, so it does not exercise input.
- Feeding the PTY master directly does not create load: an idle shell is not
  reading the slave, the line discipline buffers, and the feeder blocks (the
  terminal itself only read ~2 MB over its whole lifetime). Load is produced by
  typing a streaming command into the focused window (`flood`), which keeps the
  PTY drained for the whole window.
- Resizing via `xdotool windowsize` is subject to the `WM_NORMAL_HINTS`
  cell-increment hints; the B3 grid is set through the config instead.
