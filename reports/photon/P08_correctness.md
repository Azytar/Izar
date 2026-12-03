# P08 — Correctness and Validation

Owner: correctness. Branch `engineering/izar-photon`, commit `6f668ba`.

## Validation environment

- Loader 1.4.363, `VK_LAYER_KHRONOS_validation` 1.4.363.
- Synchronization validation: `VK_LAYER_VALIDATE_SYNC=1`.
- Validation runs were separate from every performance run.

## Defects found and fixed

1. **`VUID-VkShaderModuleCreateInfo-pCode-08740`.** The text shader declares
   SPIR-V `DemoteToHelperInvocation`, but `shaderDemoteToHelperInvocation` was
   never enabled at device creation. Both device-selection paths now require
   the feature and both `VkDeviceCreateInfo` chains enable it.
2. **`SYNC-HAZARD-WRITE-AFTER-READ` (×10 in one session).** The barrier that
   transitions an acquired image from `UNDEFINED` to `COLOR_ATTACHMENT_OPTIMAL`
   used `srcStageMask = NONE`. The acquire semaphore is waited at
   `COLOR_ATTACHMENT_OUTPUT`, so the layout transition could execute before the
   presentation engine released the image. `srcStageMask` is now
   `COLOR_ATTACHMENT_OUTPUT`.

## Results after fixes

| Run | Validation errors |
| --- | ---: |
| `cargo test -p aura-render` (all GPU tests) | 0 |
| Live X11 session, FIFO, typed input | 0 |

Test suite: 14 + 2 + 9 + 24 + 33 GPU/unit tests pass (1 pre-existing ignore),
plus the full workspace suite.

## Visual equivalence

The offscreen readback suite compares rendered pixels against oracles for
ASCII, Unicode, combining graphemes, wide cells, emoji, cursor shapes,
selection, underlines, padding and spacing. It passes unchanged after the WSI
and barrier edits.

## Limits

A finite suite cannot prove the absence of all synchronization defects. The
swapchain recreation/out-of-date paths were not stress-tested, and no
adversarial present/acquire sequence with a simulated backend exists yet.
`P-G26` is therefore PASS for the validated paths, not a universal proof.
