# Damage engine

## Measured curve (1080p, full glyph grid, scissored persistent target)

| Damage | gpu_render |
| --- | ---: |
| one cell | 86.6 us |
| 1% (10 rows) | 90.7 us |
| 5% | 152.5 us |
| 10% | 224.6 us |
| 25% | 443.5 us |
| 50% | 834.4 us |
| 75% | 1199.4 us |
| 100% | 929.9 us |

The 100% case is a LOAD + scissored clear + full draws and lands within noise
of R0's CLEAR path (929 us), so the comparison is fair. Small damage saves
about 90% of the render span.

## Architectures

- **R0 - full redraw when damaged.** Current production path. Correct, simple,
  929 us for a full 1080p grid.
- **R1 - persistent target plus full copy.** Rejected by measurement. The
  offscreen frame span minus the render span at 1080p is about 1.9-2.4 ms, the
  cost of copying one 7.91 MiB image and its barriers. That exceeds the entire
  929 us render pass it would try to save. A full-surface copy per frame is
  strictly worse on this UMA APU.
- **R1-lite - persistent target, scissored clear and draws.** Prototyped in
  the offscreen renderer (`set_damage`). It produces pixel-identical output to
  a full redraw in a unit test that mutates one row and compares the whole
  image. It is not a swapchain strategy by itself because the swapchain image
  contents are recycled.
- **R2 - per-swapchain-image generation tracking.** The only design that can
  realize the measured savings without a copy: each acquired image records the
  generation it contains, and the accumulated damage since that generation is
  painted directly into it. Not implemented. It depends on swapchain content
  preservation, which Vulkan does not guarantee; it would need a capability
  probe and a full-redraw fallback for unknown generations.
- **R3 - adaptive engine.** Not implemented. Its value depends on R2 existing;
  building it first would be inverted.

## Correctness notes

The first damage prototype used `LOAD_OP_LOAD` and failed the equivalence
test: a glyph blended over its own previous pixels accumulates alpha. The
fixed version clears the damaged rectangle with a scissored
`vkCmdClearAttachments` before drawing. This is exactly the ghosting failure
the campaign warned about, caught by the test rather than by inspection.

## Selection

R0 remains the integrated strategy. R2 is the evidence-backed next step,
conditional on proving swapchain content preservation on the target platform.
