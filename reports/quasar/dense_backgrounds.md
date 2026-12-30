# Dense backgrounds (Q4)

Date: 2026-12-04. Offscreen RADV/Vega 3 (GFX9), 1920x1080, 174x41 cells,
18 px font, GPU timestamp p50. LAB-B (hardware offscreen): these are
render-pass spans, not WSI latency.

## Where the time goes

`bg_matrix` (`crates/aura-render/examples/bg_matrix.rs`) paints a fixed
fraction of cells with distinct colors:

| painted | gpu_render |
| ---: | ---: |
| 0% | 95 us |
| 1% | 165 us |
| 5% | 215 us |
| 10% | 320 us |
| 25% | 2541 us |
| 50% | 2750 us |
| 75% | 2951 us |
| 100% | 3145 us |

The step between 10% and 25% is the production heuristic switching from
sparse instancing to the dense path at a quarter of the grid
(`BackgroundCoverage::mode`). Dense background fragments each do an
integer divide, an SSBO load, a branch and an unpack.

## Experiment: flat-attribute dense path

Hypothesis: the per-fragment work is the cost, not the pixel count, so
letting the vertex stage supply the cell (one quad per cell, flat
attributes) removes the divide and the SSBO load without changing pixels.

Shaders: `shaders/experiment/bg_flat.{vert,frag}`. The fragment prologue is
the only difference from `background.frag`; the decoration code is copied
verbatim. Enabled only through
`OffscreenRenderer::set_dense_background_experiment` (not reachable from
the application).

Result (`bg_flat_ab`, `crates/aura-render/examples/bg_flat_ab.rs`):

| painted | differing pixels | production | flat | change |
| ---: | ---: | ---: | ---: | ---: |
| 25% | 0 | 2522.6 us | 1390.6 us | -45% |
| 100% | 0 | 3055.2 us | 1936.6 us | -34% |

Pixel-identical readbacks. Under Khronos validation with core and
synchronization validation enabled: no validation errors and no SYNC-
hazard reports (the one VUID found during development was the experiment
pipeline not being destroyed in `Drop`; fixed).

The experiment confirms the cost model: dense shading is dominated by
per-fragment cell identification, not by fill rate.

## Certification

`crates/aura-render/tests/dense_equivalence.rs`: production vs forced-dense
readbacks for 12 content types (uniform, random, checker, horizontal and
vertical runs, sparse, truecolor, transparent, selection, cursor, Unicode,
inverse) x 2 font sizes x 3 padding/spacing configurations, plus grid
resize, damage and padding changes. Zero differing pixels on every
channel including alpha. The same suite passes under Khronos validation
with core and synchronization validation (no errors, no SYNC- hazards).
The pre-existing boundary test (`dense_and_sparse_backgrounds_agree...`)
is untouched and still passes.

## Crossover (step C)

Forced-dense flat shading costs 1263 us even at 0% coverage (it shades
every cell), while sparse instancing scales with painted cells:

| painted | sparse (production below 25%) | flat dense |
| ---: | ---: | ---: |
| 0% | 93 us | 1263 us |
| 10% | 319 us | 1315 us |
| 20% | 542 us | 1375 us |
| 25% | 1414 us (dense) | 1414 us |
| 100% | 2022 us | 2022 us |

The crossover is around 22-23% painted cells: sparse and flat dense are
equal there. The existing 25% threshold is therefore within ~2 points of
optimal and is kept unchanged (a simple threshold, no runtime optimizer).
Contiguous runs are the sparse path's best case and were already
favoured; fragmented backgrounds switch at the same point.

## Integrated

Production dense shading now draws one quad per cell with flat cell
attributes (`shaders/background.{vert,frag}`); the per-fragment divide and
cell-buffer load are gone from both modes. Measured after integration:
dense 1422 us (25%) to 2028 us (100%), sparse unchanged. The separate
experiment pipeline was removed; the `set_dense_background_experiment`
switch now only forces dense shading for the crossover measurement.
