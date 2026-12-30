# HYPERNOVA Phase IV: radical rendering experiments

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured offscreen on the
real GPU (Vega 3, GFX9) through `aura-render`'s `OffscreenRenderer` with
`enable_gpu_profiling`, in a standalone harness outside the workspace
(`/tmp/hn/radical`, deps on the workspace crates by path). `gpu_render` is the
GPU timestamp interval around the two draw calls, p50 over 32 warm frames.
Variants are built from `git archive HEAD` trees in `/tmp/hn` with their own
`CARGO_TARGET_DIR`s, so nothing in the repository or the owner's build was
touched during the experiments. Wall time per render is ~82 ms at 1920x1080
and ~41 ms at 1280x800 in every variant: it is dominated by the readback copy,
which is why the comparison uses the GPU interval and not wall clock.

## What each frame costs (1920x1080, grid 174x41)

| scene | full redraw `gpu_render` p50 | 2-row damage p50 |
| --- | --- | --- |
| all cells: glyph + per-cell fg color | 914-926 us | 143-175 us |
| glyphs only, default colors | 920 us | - |
| all cells: per-cell background color, space glyph | 2364-2377 us | 2318-2366 us |
| half rows with a non-space glyph, same backgrounds | 2775-2837 us | 1926-2836 us |
| 10% of cells with a background color | 246-268 us | - |

The full glyph grid costs ~0.92 ms; a screen where every cell has a distinct
background color costs ~2.4 ms. The background pass is the most expensive
ordinary shading path on this GPU, and the cost is in the fragment work of the
dense path (one full-screen instance, one integer divide per fragment, one
SSBO load, a branch, and a color unpack), not in geometry: the sparse path
with 10% painted cells costs a quarter of it.

## The dense-path experiment (Candidate A)

The dense background path was tested against a variant that keeps every
pixel identical except for one edit: the divide by cell extent becomes a
multiply by a hoisted reciprocal. Cell extents are integral and the fragment
coordinate is integral, so the reciprocal only matters at exact cell
boundaries, where the original comment already explains the integer divide
exists to avoid rounding n/n just below 1.0. The variant therefore is not a
drop-in: it is exactly the change the boundary test exists to reject.

| variant | background-heavy full redraw p50 (1280x800) |
| --- | --- |
| HEAD | 1158.6 / 1159.7 / 1159.4 us (three rounds) |
| hoisted reciprocal | 1471.8 / 1476.3 / 1471.8 us |

The reciprocal variant is *slower*, by ~27%, and the boundary test
`dense_and_sparse_backgrounds_agree_on_cell_boundaries_at_odd_metrics` fails on
it (`sparse size=9 (18,20)`: expected the cell's color, got the default
background). It is rejected on both grounds.

Two further dense-path edits were tried and rejected:

- **Early-out inside the dense branch** (skip decoration/cursor arithmetic
  for plain cells): the branch already exists after the cell load, so
  duplicating it before the load changed nothing measurable and was dropped.
- **Expanding only the current instance in the vertex shader**
  (`gl_InstanceIndex / 4u`, one instance of a 4-vertex strip per cell,
  `cmd_draw(4 * count, 1)`): sparse backgrounds improve from 135.5 us to
  92.5-115.8 us, but the dense path is unchanged (1158.6 vs 1160.6 us) and the
  full glyph grid is unchanged (454 vs 456 us). The same two GPU tests fail,
  because a single-instance draw changes the vertex/instance numbering the
  tests and the sparse path rely on. Rejected: it is a real win only on the
  sparse path, which is already cheap, and it breaks the sparse/dense
  equivalence guarantee.

## Candidates B-F

- **B, retained geometry**: the geometry is already four vertices per
  instance with the cell quad generated in the vertex shader; there is no
  per-cell CPU triangle generation to retain. The background pass already
  draws one instance per painted cell (sparse) or one full-screen instance
  (dense), and the text pass one per cell. Nothing measured points at
  geometry as a cost.
- **C, cell-driven GPU rendering**: the renderer already reads cells from an
  SSBO in both shaders (dense backgrounds derive the cell from
  `gl_FragCoord`). The remaining CPU work is the per-cell `GpuCell` upload,
  measured at 0.02 ms p50 in the flood (`reports/hypernova/gpu.md`), two
  orders of magnitude below the GPU interval. Moving more work to the GPU
  cannot pay for itself here.
- **D, specialized pipelines**: the dense background path is already the
  specialization, and it is the slow one. Splitting text into ASCII and
  complex paths would not target the measured cost: the full glyph grid is
  ~130 ns per glyph instance, which is the atlas sample plus the fragment
  discard path (`reports/hypernova/shaders.md`), not the script branch.
- **E, alternative damage representation**: the 2-row damage numbers above
  show the damage path works (a two-row scissor drops the full glyph grid
  from 920 us to ~143 us); the journal is not the cost. A finer journal would
  not change the full-redraw numbers, which are what a terminal spends most
  frames on under a flood.
- **F, wildcard (dense-path reconsideration)**: the measurement above
  suggests the opposite of adding a pipeline: on a screen where most cells
  are painted, the sparse path with N instances might beat the full-screen
  dense instance, since sparse is 4x cheaper per painted cell area measured
  above. That is a hypothesis for a later loop, not a measured result; it
  would need a threshold sweep and the same pixel-equality tests before it
  could be proposed.

## Verdict for Phase IV

The architecture is at its practical limit for this GPU: every candidate
either has nothing left to remove (B, C, E), is already the specialization
(D), or was measured and rejected (A). The dense background path is the most
expensive ordinary shading path, but the one experiment aimed at it made it
slower and broke a correctness test. No rendering change is integrated.
