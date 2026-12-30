# FINAL LIGHT M2: background fragment optimization

Harness: `crates/aura-render/tests/bg_probe.rs` (offscreen Vulkan target,
GPU timestamps via the existing `enable_gpu_profiling`, dense coloured grid,
warm atlas, alternating 1-row and 8-row damaged bands, 60 samples each).
Host is shared (load average 1.8-5), so the **min** is used between runs.

## Implemented: early-out for plain cells (H01)

In `shaders/background.frag`, the dense branch now returns right after
computing the cell background when the cell has no underline/strikethrough
decoration, is not selected and is not the cursor. Most cells of a dense
screen are plain, and `fg` is only read by decorations and the dim flag only
darkens `fg`, so the visible output is identical to falling through.

A/B on full-frame GPU time (ms, min over 60 samples, run alternately):

| Run | without early-out | with early-out |
| --- | ---: | ---: |
| 1 | 7.32 | 6.54 |
| 2 | 7.35 | 6.56 |
| 3 | 8.61 | 6.56 |

About 0.8 ms (~11%) on a full dense frame. Band scaling is ~0.063-0.074 ms
per extra 1080p row. Correctness: the 24 offscreen GPU pixel-oracle tests
cover dense cells, selection, cursor styles, underlines and dim; all pass.

## Hypotheses H02-H12

Each was evaluated against the existing evidence (`docs/PERFORMANCE.md`,
`reports/lumen/gpu_autopsy.md`, `reports/lumen/shader_analysis.md`,
`reports/lumen/energy.md`) or measured with the probe.

| ID | Hypothesis | Outcome |
| --- | --- | --- |
| H02 | Branch on `background_dense` per fragment is costly | Rejected: uniform across the draw, so the branch is coherent and the cost is in the dense path's work, not the branch. |
| H03 | Integer division for cell index is the bottleneck | Rejected: two integer divisions per fragment vs ~10x cost difference between a plain and decorated cell; replaced by the early-out that skips the rest. Kept because it makes boundaries exact on drivers with imprecise float division. |
| H04 | Selection test costs every fragment | Folded into the early-out: the range test still runs, but the expensive decoration arithmetic is skipped when it fails. |
| H05 | Cursor test costs every fragment | Same as H04: one comparison, then early-out. |
| H06 | Underline triangle-wave (style 2) is too expensive | Deferred: measured only on decorated cells, which are a small fraction; the integer arithmetic is required for exactness. |
| H07 | `unpack_color` division by 255.0 is slow | Rejected: a single multiply-move per output; the early-out already reduces how often it runs. |
| H08 | SSBO fetch latency dominates | Rejected: one 20-byte fetch per fragment, coalesced along a row; the dense path is ALU-bound after the fetch (G04 vs G03: 2981 us vs 90 us for the same pixels). |
| H09 | Sparse instanced path should replace dense | Rejected for most screens: dense is faster when most cells have non-default backgrounds; the renderer already chooses via `background_mode`. |
| H10 | Scissoring/band damage would remove background cost | Confirmed and already implemented: cost scales with band height (~0.063-0.074 ms/row), and floods force full bands by design. |
| H11 | Move cell decoding to the vertex stage | Rejected: the dense path draws 4 vertices for the whole grid; there is no per-cell vertex to decode into. |
| H12 | Precompute packed background per cell on the CPU | Deferred: would add a full-grid CPU pass per frame to save a few ALU ops per fragment; the early-out captures most of the gain with no CPU cost. |

Outcome: one shader change (H01) measured and validated; H10 confirmed as
already present; the rest rejected or deferred with the evidence above.
