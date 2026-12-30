# HYPERNOVA literature and prior art

Date: 2026-12-04. Sources reviewed for the techniques this campaign measured,
with what Izar already does and what the measurements said.

- **Vulkan specification, `vkQueuePresentKHR` and swapchain image usage**
  (docs.vulkan.org). Grounds the WSI rules: a presented image's contents are
  undefined after present unless the platform guarantees otherwise, which is
  why per-image damage validity lives in `DamageJournal` rather than in an
  assumption about MAILBOX. Izar uses `acquire_next_image` + per-image
  journal generations; the zero-timeout fence plus deferred frame means a
  not-ready image never blocks the reactor.
- **`VK_KHR_swapchain` presentation modes** (FIFO, MAILBOX, IMMEDIATE). Izar
  exposes all three; measured on Xvfb: mailbox 1669 KiB/s short-line flood,
  immediate 582, fifo 600. The measured best on this host is mailbox.
- **Damage tracking / partial redraw in terminal emulators.** The standard
  approach (dirty rows, scissored redraw with `LOAD`) is what Izar does:
  per-image DamageJournal, scissored clear, `LOAD` on partial redraw
  (`crates/aura-render/src/lib.rs`). Measured: a two-row damage band drops
  the full glyph grid from 920 us to ~143 us.
- **Glyph atlas rendering** (texture atlas + per-instance quads). The
  standard GPU text approach, and Izar's: one instance per cell, atlas
  lookup in the fragment shader. Measured ~130 ns per glyph instance for the
  full grid; the atlas sample dominates.
- **Dense vs sparse background shading.** Izar's own optimization: sparse
  instancing below 25% painted cells, one fullscreen instance above.
  Measured: dense backgrounds cost 2.4 ms at 1920x1080 against 0.92 ms for
  the full glyph grid, and the reciprocal-divide experiment made dense
  slower, so the integer divide stays.
- **Ring-buffer screen with `base_row` origin.** The technique that makes a
  full-screen scroll O(1) in height; measured 369 ns per row at 174x41
  regardless of history.
- **Fixed-capacity CSI parameter storage.** Avoids allocation on the escape
  path; `Csi` is `[u16; 32]` plus presence bits.
- **Byte-budget PTY drain.** The read-until-`WouldBlock`-or-budget pattern
  common in event-loop readers; measured +58% ingest over a fixed 16-read
  loop with no cadence change.
- **Grapheme cluster storage as owned strings.** The `Option<String>`
  sidecar is the simple representation; measured as the only memory outlier
  (86 MiB for 10 000 fully-styled rows), with interning as the known
  alternative trade-off.
- **LTO and codegen-units tuning.** Measured: 23% smaller binary, no
  throughput or latency change.

No source claims a technique was adopted without the corresponding
measurement in `reports/hypernova/`.
