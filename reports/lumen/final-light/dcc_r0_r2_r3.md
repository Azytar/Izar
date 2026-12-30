# FINAL LIGHT M3: GFX9 / DCC investigation and R0 / R2 / R3 comparison

Hardware: AMD Radeon Vega 3 (RAVEN2, GFX9), RADV Mesa 26.3.1 on kernel
7.3.4, Vulkan 1.4.363, SCLK 400 MHz (DPM levels 200 / 400* / 1200 MHz).

## DCC on GFX9

GFX9 supports delta color compression (DCC) per image, but the terminal
never asks for it: the swapchain is created with
`image_usage = COLOR_ATTACHMENT` only and no `VK_EXT_image_drm_format_modifier`
/ compression flags, so RADV chooses a tiling and compression policy it
considers safe for a WSI image. The renderer also never reads the swapchain
back (`TRANSFER_SRC` is not requested on it; readback exists only in the
offscreen target), so DCC has nothing on the GPU side to invalidate, but the
CPU-side metadata on a `LOAD_OP_LOAD` pass is exactly where a partial
redraw would break if a driver resolved DCC on transition. The R2 design
does not depend on whether DCC is active: it only relies on the presentation
engine's guarantee that an acquired image still contains the last presented
content of the same swapchain (Vulkan WSI spec), and the full-redraw path
uses `UNDEFINED` + `CLEAR`, which is valid for any compression state.

No DCC-specific defect was observed: real-WSI output is pixel-identical
between the damage and full-redraw paths (M1: AE = 0), which is what a
mis-resolved DCC plane would have broken. Enabling DCC explicitly (via a
format-modifier query and modifier-aware swapchain creation) is a possible
future bandwidth optimization on UMA, not a correctness need; it is
deferred because it changes the swapchain contract and cannot be validated
for visual equivalence without the same real-WSI oracle, which already
passes without it.

## R0 / R2 / R3

- **R0** - full redraw every frame (`UNDEFINED` / `CLEAR`).
- **R2** - per-image generational damage journal (`PRESENT_SRC_KHR` / `LOAD`
  when the image is at most one generation behind and a band covers the
  changed rows; full redraw otherwise). Implemented in `damage.rs`.
- **R3** - the adaptive policy this comparison recommends: keep R2, because
  it is never slower and is correct by construction; the adaptive threshold
  is already the journal's own limit (HISTORY = 16 bands, IMAGES = 8): when
  a band covers most of the grid, R2 is doing a full redraw with the extra
  cost of a load, so the only refinement worth adding would be to switch a
  near-full band back to clear. Measured numbers (M4, flood, real WSI):
  R2 111.39 / 111.53 / 111.59 renders/s vs R0 111.88 / 111.17 / 111.79;
  GPU frame p95 R2 0.706-0.711 ms vs R0 0.714-0.729 ms. The difference is
  within run-to-run noise, so an adaptive threshold would optimize a case
  (full-screen damage) where both paths cost the same, and add a branch
  that would need its own equivalence proof.

Recommendation: keep R2 as the default; do not add R3. The measured benefit
of partial redraw appears on typical interactive damage (small bands), not
on floods, and is documented in `preservation_contract.md`.
