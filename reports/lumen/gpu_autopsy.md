# GPU autopsy - the cost model

All numbers are p50 GPU timestamps on the Vega 3, font 18 px unless noted.
Offscreen `gpu_frame` includes a full-image readback copy that the swapchain
path never performs; `gpu_render` is the render-pass span and is the value to
compare with WSI.

## Fixed cost

| Experiment | gpu_frame | gpu_render |
| --- | ---: | ---: |
| G00 minimum submission, 1x1 | 19.2 us | 7.2 us |

The render pass itself costs about 7 us; submission plus barriers add about
12 us. This is small compared with pixel and glyph work at 1080p but is the
floor for every frame.

## Resolution and content (1080p unless noted)

| ID | Content | gpu_render |
| --- | --- | ---: |
| G03 | solid background | 90.2 us |
| G04 | per-cell backgrounds | 2981.6 us |
| G05 | one glyph | 92.3 us |
| G06 | one row of glyphs | 105.6 us |
| G07 | full glyph grid (174x41) | 927.5 us |
| G10 | glyphs over backgrounds | 3750.1 us |
| G12 | cursor | 86.4 us |
| G13 | selection | 3749.9 us |

At 640x480 full grid was 148.6 us, at 1280x720 423.8 us, at 1920x1080
927.5 us: render cost scales with covered pixels, not with the number of
submissions.

## Glyph-count family at 1080p

| Content | gpu_render |
| --- | ---: |
| no glyphs | 86.6 us |
| one glyph | 92.5 us |
| one row | 100.3 us |
| full grid | 929.0 us |

The first glyph and the first row are almost free relative to the clear; the
cost appears when thousands of glyph quads cover the screen. A full grid adds
about 840 us over the clear, about 118 ns per cell.

## Font-size family at 1080p (full grid)

| Size | Grid | gpu_render |
| --- | --- | ---: |
| 12 px | 96x24 | 711.2 us |
| 18 px | 174x41 | 928.8 us |
| 24 px | 128x31 | 754.9 us |
| 32 px | 240x63 | 1091.8 us |

More, larger cells mean more fragments; the 32 px grid is the most expensive.

## Live WSI (239x63, PTY flood, mailbox)

| Metric | p50 | p95 | p99 | max |
| --- | ---: | ---: | ---: | ---: |
| gpu_frame | 0.668 ms | 0.793 ms | 0.794 ms | 0.794 ms |
| gpu_render | 0.664 ms | 0.789 ms | 0.791 ms | 0.791 ms |
| gpu_transfer | 0.021 ms | 0.841 ms | 0.841 ms | 0.841 ms |
| acquire | 0.029 ms | 0.040 ms | 0.042 ms | 0.042 ms |
| present_call | 0.044 ms | 0.082 ms | 0.102 ms | 0.102 ms |

Gate L06 (full frame p95 <= 1 ms at 1080p) is met on the visible path.

## Mandatory questions

1. Minimum submit: 19.2 us frame, 7.2 us render pass.
2. Empty render pass: about 7 us.
3. Clearing 1080p: about 90 us.
4. One text row: about 106 us.
5. Full grid: about 928 us.
6. Dominant operations: fragment work for glyphs and, above all, the
   per-cell background path (about 3 ms alone).
7. Relevant fixed cost: yes, about 19 us per submission.
8. Cost grows with pixels/glyphs, not with submissions: yes, strongly.
9. Transparency penalty: the background/selection path is the single largest
   cost (3.0-3.8 ms), far above opaque text.
10. UMA bandwidth explains it only partly; see `uma_bandwidth.md`.
11. Redundant work: yes. A full grid redraws every cell even when one cell
    changed, and the background path costs more than the text it sits under.
12. Remaining headroom: large. A scissored repaint of one cell costs 86.6 us
    against 929 us for the full grid.
