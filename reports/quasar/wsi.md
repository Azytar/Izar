# WSI validation (Q7, P0)

Date: 2026-12-04. Real RADV / Xorg display (:0), a window owned by a
dedicated izar process. The owner's session was not modified: no keyboard
layout change, no pointer change, no global setting. The window was
focused only to deliver resize/zoom input, then the process was stopped
with SIGTERM.

## Layer actually active

`VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation` with a layer settings file
enabling `validate_core` and `validate_sync`. The loader log for the izar
process shows `Insert instance layer "VK_LAYER_KHRONOS_validation"`.
Without this check, "0 errors" from an unattached layer would be a false
pass; the check was done before trusting the result.

## Results

| present mode | scenario | validation errors | SYNC- hazards |
| --- | --- | ---: | ---: |
| FIFO | acquire/submit/present, 15 s | 0 | 0 |
| MAILBOX | acquire/submit/present, 15 s | 0 | 0 |
| FIFO | 3 resizes + focus + font zoom, clean SIGTERM exit | 0 | 0 |
| MAILBOX | 3 resizes + focus + font zoom, clean SIGTERM exit | 0 | 0 |

Together with the offscreen run (70 tests, core + sync validation, 0
errors, 0 hazards) this covers FIFO, MAILBOX, resize and swapchain
recreation, clean shutdown and the damage path exercised by repainting
after resize.

## Limits

- IMMEDIATE was not exercised (it may tear and is not selected implicitly).
- Acquire deferral under a stalled presenter was not forced; the desktop
  presented every frame.
- Statistics and best-practices validation are noisy on this driver and
  were not enabled.
- These are correctness results, not performance measurements, and were
  run separately from timing work.
