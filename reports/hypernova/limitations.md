# HYPERNOVA limitations

Date: 2026-12-04. What this campaign could not establish, and why. Each
item says what was measured, what was not, and what would be needed to
close it.

## Measurement environment

- **Shared host.** The VivoBook is the owner's daily machine; other work
  runs concurrently. Every reported number is three interleaved rounds,
  and the spread between rounds is shown rather than hidden. Absolute
  numbers shift by a few percent between sessions; within a session the
  ordering of variants is stable.
- **Software WSI for throughput.** End-to-end, competitive and contention
  numbers were taken on Xvfb with lavapipe, where `vkQueuePresentKHR`
  costs 5-13 ms. On the real RADV display present is ~0.044 ms (LUMEN),
  so the end-to-end ceiling measured here is a property of the display,
  not of Izar. The throughput targets (100-200 MB/s) were not reached
  end-to-end on this host; the reports state this instead of projecting.
- **No validation layers installed.** `VK_LAYER_KHRONOS_validation` is not
  present on this system (recorded in `docs/TEST_CAMPAIGN.md`), so the
  Vulkan-validation and synchronization-validation gates rest on the
  offscreen tests, the differential tests and the X11 suites, not on a
  layer run. The renderer's own error checks (`--doctor`, device
  selection) pass.
- **Vega 3 only.** All GPU measurements are on RADV RAVEN2. Any
  specialization seen here was kept behind a general path; no claim is
  made about other GCN/RDNA parts.

## Performance targets not reached

- H-G16..H-G19 (GPU frame targets): full redraw is 914-926 us, the dense
  background path 2.4 ms, small damage 143-175 us. These are above the
  aspirational gates. The candidate experiments that could plausibly have
  closed them (reciprocal divide, instance expansion) were measured and
  rejected because they made things slower or broke the pixel-boundary
  test. No physical limit is claimed; a future hardware-timed pipeline
  with different present semantics might do better.
- H-G20..H-G25 (PTY and input targets): not reached under software
  present; the input-to-present numbers on the real display are above the
  gates and are reported as measured.
- H-G26..H-G30 (memory, allocations, GPU work per load, contention, CPU
  per MB): improvements measured (drain budget, viewport_row), but the
  aspirational reductions are not fully demonstrated.

## Method limits

- **Offscreen timing** uses a readback-dominated render (~82 ms wall per
  1080p frame) with GPU timestamps for the render span; it measures the
  render pass, not the full WSI path.
- **Competitive comparison** compares rchar growth of the terminal
  process only. It does not instrument the competitors, so their
  internal causes are not attributed; it is a comparison, not an
  explanation.
- **Contention** uses CPU-bound burner processes, a coarse model of a
  desktop's load (no I/O, no GPU contention from the compositor).
- **Independent audit** reviewed the written reports, not the raw runs;
  it can catch overclaiming and inconsistency but cannot re-measure. Its
  findings and their resolution are in `independent_audit.md`.

## Not investigated

- Wayland, other X11 window managers, multi-monitor, HiDPI scaling.
- Real optical/photodiode latency.
- Long soaks beyond the idle probes in this campaign (LUMEN covered the
  longer idle runs).
- Hardware texturing/compression paths specific to other GPUs.
