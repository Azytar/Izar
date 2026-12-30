# FINAL LIGHT M4: frame production and presentation observability

Date: 2026-12-03, branch `engineering/izar-final-light`, binary
`target/release/izar` (sha256 `36da638d...`, rebuilt after the identity
migration). Real X11 WSI on the live display (1920x1080, no window manager,
Xorg), AMD Vega 3 / RADV, SCLK 400 MHz. Each flood run is 40 s of a sustained
`seq 1 5000` loop typed into the terminal; samples come from
`IZAR_PERF=1 IZAR_PERF_SAMPLES=1 IZAR_GPU_PROFILE=1` raw output, not the
terminal's own ring summary.

## Method

- `benchmarks/final-light/scripts/wsi_run.sh` now waits for the mapped window
  before typing: two early runs typed into no client and recorded 0 renders/s,
  which is a harness race, not a terminal stall. Those runs are discarded.
- R2 = damage journal on (default). R0 = `IZAR_DAMAGE=0` (full redraw).
- Three alternating pairs R2, R0, R2, R0, R2, R0 in that order, so slow drift
  (host load, clocks) affects both variants equally.
- Per run: 2048 GPU-frame samples (8 windows of 256 retained).

## Renders per second under flood (steady windows, median of 6 windows)

| Run | R2 | R0 |
| --- | --- | --- |
| pair 1 | 111.39 | 111.88 |
| pair 2 | 111.53 | 111.17 |
| pair 3 | 111.59 | 111.79 |

R2 and R0 are indistinguishable: a full-screen text flood changes every row,
so the damage band covers the screen and R2 degenerates to a full redraw by
design (see `preservation_contract.md`). The frame production is limited by
the 120 fps pacer (8.33 ms interval), not by the GPU: GPU frame p50 is
0.60 ms, ~7% of the interval.

## GPU frame time under flood (ms, n=2048 per run)

| Run | p50 | p95 | p99 |
| --- | --- | --- | --- |
| R2 r1 | 0.596 | 0.710 | 0.754 |
| R0 r1 | 0.600 | 0.719 | 0.772 |
| R2 r2 | 0.600 | 0.711 | 0.760 |
| R0 r2 | 0.605 | 0.729 | 0.783 |
| R2 r3 | 0.601 | 0.706 | 0.766 |
| R0 r3 | 0.598 | 0.714 | 0.765 |

R2 p95 is consistently <= R0 p95 by 0.008-0.018 ms, within noise; no
regression is observed.

## Presentation observability

`present_call` p50 0.043 ms, p95 0.082, p99 0.216 (R2); `acquire` p50 0.027,
p95 0.040; `fence_wait` p50 0.017, p95 0.024. These are host-side call
intervals; they bound but do not measure display latency, and no claim about
photons-on-glass latency is made.

Idle: 12 renders during startup, then 0 renders and 0 GPU work per window for
the rest of the run - an idle terminal draws nothing.
