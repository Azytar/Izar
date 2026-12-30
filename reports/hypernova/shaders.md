# HYPERNOVA Phase V: GPU render and shaders

Date: 2026-12-04. Branch `engineering/izar-hypernova`. All numbers measured
this session with `cargo run --release --offline -p aura-render --example
gpu_autopsy` on the real device (AMD Radeon Vega 3, RADV RAVEN2, GFX9), not
lavapipe: the autopsy renders offscreen, so it does not need a presentable
surface and runs on the hardware ICD even without DRI3. Font 18px, warmup 8,
60 samples, p50; `gpu_frame` is timestamped submission-to-submission,
`gpu_render` is the draw-only span.

## What the GPU does

Two pipelines, each a 4-vertex triangle strip with instancing:

- **background** (`shaders/background.vert/.frag`): one instance per cell in
  sparse mode (a degenerate quad for cells that need no paint), one fullscreen
  instance in dense mode (more than 25% of the grid painted) that derives the
  cell from `gl_FragCoord` with integer division. Dense mode is chosen from a
  cached per-row count (`BackgroundCoverage`), so a blink or selection change
  does not rescan the grid.
- **text** (`shaders/text.vert/.frag`): one instance per cell; empty and
  hidden cells emit a degenerate quad instead of fragments; glyphs sample the
  R8 atlas, color glyphs the RGBA atlas, and box-drawing/block/braille/sextant
  graphics are evaluated analytically in `cell_graphics.glsl` (no atlas
  upload for them), with per-cell bounds enforced in the fragment shader so a
  glyph overhang cannot repaint a neighbouring TUI cell.

Both share one `PushGrid` push constant and one descriptor set. Damage is
expressed as a scissor rectangle plus a scissored attachment clear, so a
partial frame re-runs every instance of the text pipeline but only shades the
damaged band.

## Measured at 1920x1080 (GFX9, RADV)

| scenario | gpu_render p50 |
| --- | --- |
| solid background only | 81 us |
| one glyph | 82 us |
| one row of glyphs | 100 us |
| full glyph grid (174x41) | 924 us |
| cell backgrounds | 2377 us |
| glyphs over backgrounds | 3132 us |
| selection (full-width overlay) | 3600 us |
| minimum submission (G00) | 7.2 us (frame 19.2 us) |

Glyph count scaling is sublinear: one glyph 82 us, one row 100 us, the full
174x41 grid (7134 instances) 924 us, i.e. ~130 ns per glyph instance (924 us
divided by 7134; ~118 ns after subtracting the ~85 us submission floor). That
per-instance cost is the atlas sample plus the fragment discard path. It is
not a bottleneck for a terminal whose damage band is usually a few rows, but
it is two orders of magnitude above the per-submission floor, so the atlas
sample, not the discard, is what a future shader experiment would target.

Damage scaling (full glyph grid, scissor band of N rows):

| damage | gpu_render |
| --- | --- |
| one cell | 87 us |
| 1% | 90 us |
| 5% | 143 us |
| 10% | 224 us |
| 25% | 445 us |
| 50% | 830 us |
| 75% | 1190 us |
| 100% | 926 us |

The 75% point exceeds 100% because the 100% case takes the full-attachment
clear path (no scissored clear) while partial redraws pay the scissored clear
plus a LOAD of the previous contents. The damage curve is close to linear in
the damaged area, with a flat ~85 us floor (a one-cell damage costs the same
as 1%). That floor is the per-submission fixed cost, not per-cell work.

Font size at 1080p, full glyph grid: 96x24 grid 709 us, 128x31 744 us, 174x41
921 us, 240x63 1079 us. More, smaller cells cost slightly less per glyph
because the atlas quads are smaller; the total glyph count grows but the
texture footprint per glyph shrinks.

## Shader review

- The compiled SPIR-V for all four stages validates with `spirv-val
  --target-env vulkan1.3`.
- Text fragment: two texture samples in the worst case (atlas and color
  atlas), one in the common case; `discard` before sampling for out-of-bounds
  fragments. The analytic graphics path (box/block/braille/sextant) is
  integer branch-heavy per fragment but only runs for those glyphs; it costs
  no atlas space and no upload.
- Background fragment dense path: one integer divide pair per fragment to
  find the cell, then an early return for undecorated cells. Sparse path
  interpolates the cell parameters flat from the vertex stage.
- The push-constant struct is declared identically in all four stages and
  mirrored by `size_of`/`offset_of!` assertions in `crates/aura-render/src/lib.rs`
  (e.g. `offset_of!(PushGrid, background_dense) == 68`), so layout drift
  fails a test rather than corrupting a draw.
- No per-frame shader module creation: pipelines are built once at startup;
  the atlas is uploaded only when glyphs are added.

No shader change is proposed: at the real display the GPU span for typical
damage is tens to hundreds of microseconds (one cell 87 us) against a
0.044 ms present, and the full-grid worst cases (924 us for glyphs, 3.1 ms
with backgrounds) are both well below one 60 Hz frame. A change would need to
be measured against that, and the analytic graphics path is already the
quality-preserving alternative to atlas uploads.

## Verdict for Phase V

The GPU is not the limit for ordinary terminal traffic on GFX9: a full glyph
grid is under 1 ms, and a damage band is proportional to its area with an
~85 us floor. The expensive cases (backgrounds and selection over the full
grid, 2.4-3.6 ms) are full-screen repaints, which the damage journal avoids in
normal use. The render path's shader work is left unchanged; the recorded
costs are the baseline for any later experiment.
