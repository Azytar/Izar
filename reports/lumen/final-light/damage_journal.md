# FINAL LIGHT M1b: generational damage journal and WSI synchronization

Date: 2026-12-03. Branch `engineering/izar-final-light`. Binary
`target/release/izar`. Default damage path (`IZAR_DAMAGE` unset). Tests on a
dedicated Xvfb :58/:59; the performance run below on :59.

## The invariant

`DamageJournal` (`crates/aura-render/src/damage.rs`) owns one semantic
guarantee: **`Update::Nothing` means the acquired image is already
pixel-equivalent to the target visual state.**

That is tracked per generation transition, not with an exactness flag on the
latest generation:

- `advance(damaged, non_row)` records one transition. `non_row = true` marks
  a visual change that the row-based journal cannot represent (cursor style,
  blink phase, cursor visibility, selection, palette).
- `update(image)` walks the whole interval `(valid, generation]`. If any
  transition in it is inexact, missing, evicted, or from another epoch, the
  answer is `Update::Full`. Otherwise the union of that image's bands decides
  `Partial` or `Nothing`.
- Inexactness is a property of the *transition*, not of the generation. Once
  an image is drawn for the target generation it is exact again, and later
  exact transitions can still present it unchanged.
- Repairing one image clears nothing globally: every image decides from its
  own `valid` generation.
- `drawn(image)` is called only after a successful submission. A deferred or
  failed frame consumes nothing.
- History is bounded (`RECORDED = 16`, `HISTORY = 16` bands per image). An
  image whose history overflowed, whose records were evicted, or whose epoch
  mismatched is redrawn in full.

## Producers of non-row damage audited

| Producer | Where | Journal treatment |
| --- | --- | --- |
| focus gained/lost (cursor fill) | `lib.rs` `set_focused` path | `advance(non_row = true)` |
| cursor blink phase | blink timer, `last_blink` | one-row band when the phase repaints only the cursor row; `non_row` when the cursor style itself changes |
| cursor visibility / style | cursor style updates | `advance(non_row = true)` |
| selection change | selection updates | dirty rows from the selection band |
| palette / re-theme | config reload | `advance(non_row = true)` |
| swapchain recreate / format change | `recreate_swapchain` | `journal.reset()`; next acquire is full |

No `repaint_pending` flag bypasses the journal, and `IZAR_DAMAGE` is not
disabled to pass any regression.

## WSI synchronization bug found and fixed

The blink fixture crashed within ~8 s only on the damage path (it survived
with `IZAR_DAMAGE=0`). The Khronos validation layer with synchronization
validation identified it in the `Update::Nothing` present path:

- `image_available` is a *binary* semaphore. Acquire had just signaled it, and
  the empty present submission was signaling it again instead of waiting on it
  (`VUID-vkQueueSubmit-pSignalSemaphores-00067`, semaphore-03868), and it
  presented without an acquire wait (MissingAcquireWait).

Fix (minimal, in the `Update::Nothing` arm): the empty submission now **waits**
on `image_available` (COLOR_ATTACHMENT_OUTPUT) and signals
`present_ready[image]`, and the present waits on `present_ready[image]`. The
frame fence is signaled so the slot is reusable.

A second, independent hazard was reported at `vkCmdBeginRendering` with
`LOAD`: the layout barrier only made the previous attachment contents visible
for *writing*. `LOAD` *reads* them, so `record_frame` now uses
`dstAccessMask = COLOR_ATTACHMENT_WRITE | COLOR_ATTACHMENT_READ`.

After both fixes the blink fixture survives repeated acquire/present cycles and
the validation layer reports no error (`SYNC-HAZARD` or otherwise).

## Regression tests (`crates/aura-render/src/damage.rs`, 18 unit tests)

Covering each required case: focus loss and regain without row damage, cursor
blink without row damage, multiple images at different generations, inexact
followed by exact transitions, reacquisition of a repaired image, history
eviction, deferred rendering, failed rendering, overflow, swapchain reset, and
genuine no-ops.

## X11 suites re-run on the default damage path

| Suite | Result |
| --- | --- |
| `x11_typing` (steady + blink w/ validation layer) | PASS |
| `x11_focus` | PASS |
| `x11_pointer_selection` | PASS |
| `x11_resize` | PASS |
| `x11_sextants` | PASS |
| `x11_input_regressions` | PASS |
| `x11_diagnostics` | PASS |
| `x11_protocols` | SKIP (xmessage missing) |
| `x11_pointer_settings` | FAIL: GTK3 theme/size ignored with no Xcursor overrides |
| `x11_nvim` | FAIL: Neovim did not receive button-free MouseMove |
| `x11_shell_workflows` | FAIL: title did not become AURA_BASH_READY |
| `x11_zoom_latency` | SKIP (controlled DejaVu font unavailable) |

The three failures reproduce identically with `IZAR_DAMAGE=0`, so they are
environment/toolchain conditions of this host (no Xcursor theme configured, no
window manager on the virtual display), not regressions from the damage path.

FIFO, MAILBOX and IMMEDIATE present modes were exercised under the validation
layer during triage; none reported a synchronization error on the final code.

## Performance impact (requirement 10)

Same fixture (80x24, blinking cursor, non-echoing child, 25 s, :59), damage on
vs. forced full:

| Path | render cadence | frame_total p50 |
| --- | --- | --- |
| damage on | ~2 renders/s | 0.08-0.10 ms |
| `IZAR_DAMAGE=0` | ~2 renders/s | 2.3-3.7 ms |

The journal adds no render rate and the median frame time drops by more than an
order of magnitude, because blink repaints only the cursor row. No regression;
an exact blink damage further optimization is not needed.
