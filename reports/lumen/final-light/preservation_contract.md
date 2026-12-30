# Vulkan content preservation contract (FINAL LIGHT M1)

Scope: the WSI present path of `aura-render` (`render_with_timings`,
`record_frame`, `recreate_swapchain`) and the per-image damage journal in
`crates/aura-render/src/damage.rs`.

## What a partial redraw assumes

A partial redraw records a scissored pass with `loadOp = LOAD` on an acquired
swapchain image and presents it afterwards. Every pixel outside the scissor
keeps whatever the image held before. That is only correct if all of the
following hold for that image:

1. **The image holds the last presented content of the same swapchain.**
   After `vkQueuePresentKHR` the image belongs to the presentation engine; it
   comes back via `vkAcquireNextImageKHR` with contents preserved for
   `MAILBOX`/`FIFO`/`IMMEDIATE` (no `swapchain_maintenance1` discard mode is
   requested), so the pixels acquired are the pixels last presented on it.
2. **The image is at most one generation behind the terminal content.**
   The journal records a content generation per rendered frame. An image two
   or more generations behind may have missed damaged rows that another
   image already drew (the journal consumes a band when it is drawn
   anywhere), so it is redrawn in full.
3. **The scissor covers every row that changed since the image was drawn.**
   The journal keeps the coalesced bands per image since its `valid`
   generation and returns their bounding box. Rows outside it did not change
   in any intervening frame.
4. **Damage that is not expressible as dirty rows is passed as
   `full_repaint`.** This includes grid resize, atlas rebuild/font change,
   and anything the terminal does not mark as a dirty row. Dirty-row
   tracking in `aura-core` covers text writes, cursor moves (both rows are
   marked), cursor style/visibility changes, selection changes, scrolls and
   screen switches; a future feature that changes pixels without dirtying
   rows must either dirty them or set `full_repaint`.

## Layouts and barriers

| Case | `old_layout` | `loadOp` |
| --- | --- | --- |
| Full redraw of an image acquired from the presentation engine | `UNDEFINED` (contents discarded by the barrier) | `CLEAR` |
| Partial redraw | `PRESENT_SRC_KHR` | `LOAD` |
| No work needed (image already current) | none; the image is presented unchanged | none |

The barrier in `record_frame` transitions `old_layout → COLOR_ATTACHMENT_OPTIMAL`
with `COLOR_ATTACHMENT_WRITE` as destination access; `UNDEFINED` is legal as a
discarding source layout and is used only when the whole image is repainted.

## Invalidation events

- Swapchain creation and recreation (resize, present-mode change, format
  change, out-of-date): `DamageJournal::reset`. The image count can change, and
  all images are unknown afterwards; the next acquire is a full redraw.
- Journal overflow (more than 16 disjoint bands for one image): that image's
  history is dropped and it is redrawn in full.
- Images the journal did not track (index ≥ `image_count`): full redraw.

## Present without a draw

When the acquired image already holds the current generation (or nothing has
changed since it was drawn), the path presents it unchanged. It first submits
a signal-only operation for the acquire semaphore (otherwise the next acquire
would wait on it forever) with the frame fence as its signal, because the fence
was reset for this frame and its next wait requires it to be signalled.

## Verification

- Unit tests: `crates/aura-render/src/damage.rs` (per-image accumulation,
  coalescing, bounding box, overflow, reset, unchanged present).
- Offscreen GPU test `damage_redraw_matches_full_redraw` in
  `crates/aura-render/src/lib.rs`: a damaged redraw of a row equals a full
  redraw pixel for pixel.
- Real WSI: two runs of `target/release/aura` under the same typed command
  stream (100 colour rows, an SGR-red word, `os-release`), one with the damage
  path and one with `AURA_DAMAGE=0` (always full repaint, a harness switch).
  Window captures via `xwd` compared with ImageMagick: **AE = 0**, identical
  images (1142x1064).
- Frame production under a sustained flood stream: damage path 103.6-107.8
  renders/s vs full redraw 81.8-105.1 renders/s over three runs each (both
  limited by `max_fps = 120`, not by the GPU).
