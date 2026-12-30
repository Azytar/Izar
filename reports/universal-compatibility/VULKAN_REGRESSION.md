# Vulkan regression coverage

Device here: AMD Radeon Vega 3 (RADV), Vulkan 1.4.363. GPU tests
executed for real (not skipped) throughout the campaign.

## Push constants and SSBO layouts

- `PushGrid` (72 B, 18×u32) declared identically in
  `shaders/background.vert`, `background.frag`, `text.vert`; Rust side
  mirrors it with a test asserting `size_of` and every `offset_of!`
  for PushGrid, GpuCell (20 B) and GpuGlyph (48 B).
- Known gap (unchanged in this campaign): assertions compare hardcoded
  numbers against the Rust structs only. Nothing reflects SPIR-V or
  parses GLSL, so a shader-only field reorder is caught on a GPU host
  only by pixel tests. A shader-reflection check (parse
  `spirv-dis` output in a test) remains the right hardening step.

## Validation layers (new evidence this campaign)

The app code does not enable validation layers. Instead the loader
was forced for one run:

```
VK_LOADER_LAYERS_ENABLE="VK_LAYER_KHRONOS_validation" \
cargo test -p izar-render --test offscreen_gpu \
           --test dense_equivalence --test damage_equivalence
```

Result: 27 passed, zero `VUID`/validation-error lines in the full
log. Pushing this into the code as an opt-in `IZAR_VALIDATION=1`
debug-utils messenger remains a documented follow-up.

## Coverage performed here

- Offscreen readback suites (24 + 2 + 1 tests) pass on RADV.
- Live X11 damage equivalence: `tests/x11_damage.py` PASS — 15
  scenarios pixel-identical on the real swapchain.
- Present modes: MAILBOX default with FIFO fallback when unadvertised;
  FIFO/Mailbox selection code unchanged. Live-reload present-mode
  changes now recreate the swapchain immediately (`bd37d39`).
- Swapchain recreation on OUT_OF_DATE/SUBOPTIMAL covered by unit
  tests for the reuse predicate plus live runs above.

## Known gaps (pre-existing, not fixed here)

- `ERROR_SURFACE_LOST_KHR` / `ERROR_DEVICE_LOST` fall through to hard
  errors; no surface recreation path exists.
- Swapchain reuse ignores colour-space/pre-transform changes.
- Handle leak on swapchain-recreation error paths (new handles not
  destroyed when a later creation step fails).
- GPU tests skip-pass on deviceless hosts by design (AGENTS.md);
  only `campaign_gpu.rs` honours `IZAR_REQUIRE_GPU=1`. A fontless but
  GPU-capable host fails most offscreen tests at font load instead of
  skipping (asymmetry noted in audit).
- No Rust CI at all: the sole workflow is path-filtered to the Python
  terminal-bench harness. Adding a fmt/check/clippy/test workflow is
  a one-file follow-up outside this campaign's code changes.
