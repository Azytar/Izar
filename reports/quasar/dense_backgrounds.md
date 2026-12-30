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

## Open

- Sparse instancing at 10% (320 us) is still cheaper than the flat dense
  path at the same coverage would be; the production threshold is a
  heuristic that the matrix shows is roughly right for 10% but leaves a
  gap just above 25%.
- Not yet integrated into the production renderer; the reference path is
  retained as required until a replacement is certified with the full
  boundary tests.
