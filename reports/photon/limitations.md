# PHOTON limitations

Honest list of what this campaign did **not** establish.

## Architecture
- `vkQueuePresentKHR` is not architecturally guaranteed non-blocking. WSI-B
  (render worker with a bounded snapshot channel) was designed but not
  implemented; the correctness risk outweighed the evidence available.
- No adversarial delay-injection harness for 16.67/33.33/100/500 ms under FIFO
  and MAILBOX. The non-blocking path is covered by unit tests and measurement,
  not by forced backpressure.
- No explicit swapchain state machine type; the existing fields and error
  branches were not refactored into UNINITIALIZED/READY/SUBMITTED/... states.

## Measurement
- No Vulkan timestamp queries, so GPU stage attribution and `P-G01`/`P-G02`
  (GPU frame ≤ 1 ms / 0.5 ms) remain UNVERIFIED. Host `frame_total` is not GPU
  time.
- No `VK_KHR_present_wait` correlation, so confirmed on-screen presentation and
  optical input-to-photon latency are UNVERIFIED. `present_call` is the host
  interval around `vkQueuePresentKHR`, not a photon.
- No 300 s / 3600 s first-interaction test, and no 2-hour soak. Idle was
  certified for 60 s only.
- No multi-instance scaling (1/2/4/8/16).
- `perf` remains blocked by `perf_event_paranoid=2`; CPU attribution in
  saturation relies on per-stage instrumentation, not hardware counters.

## Rendering
- Damage rendering strategies R0–R3 were not implemented or compared. R0 (full
  redraw on damage) remains the implementation.
- Glyph cache hit is proven for a synthetic hot ASCII corpus (100 %), not for
  arbitrary real sessions.
- Unicode PTY throughput was not separately measured.

## Identity
- Aura → Izar migration was **not** performed. Six crates, the binary,
  `WM_CLASS`, environment variables, config paths and desktop entries would
  need renaming with a non-destructive config migration; this was left as a
  separate change to avoid destabilising the performance work.

## Certification
- No separate auditor process was available; P10 is a cold review, not an
  independent certification.
- B0 and B1 were not rebuilt in this session; B1 numbers are inherited from the
  ZERO WASTE report and labelled as such.
