# OPERATION IZAR — PHOTON

Reactive by design. Efficient by evidence.

Date: 2026-12-03. Repository: `/home/axiom/Proyectos/Aura`.
Branch: `engineering/izar-photon` (created from `perf/presentation-latency`).
Candidate commit: `6f668ba`. Candidate binary SHA-256:
`3578e2ae2cccffdd27e2180b6c53870093fab08432e683560bdec851767f9e4a`.

**Global verdict: `PHOTON_PARTIAL`.** The WSI reactor stall was removed and two
real Vulkan correctness defects were found and fixed, but GPU frame-time
certification, presentation confirmation, long soak, damage rendering and the
identity migration remain incomplete.

## 1. Executive summary

1. `vkAcquireNextImageKHR` and the frame-fence wait no longer block the
   reactor. They use a zero timeout; when no image is available the renderer
   returns a deferred frame and the pacer retries on a bounded timer.
2. FIFO no longer pays the inherited vsync stall: 20 MB through the PTY went
   from 4.62 s (B1, inherited) to **0.363 s** (B2), matching MAILBOX (0.362 s).
   `acquire` p50 under FIFO went from 15.63 ms to **0.024 ms**.
3. Synchronization validation exposed and this campaign fixed two latent
   defects: the shader `DemoteToHelperInvocation` feature was never enabled,
   and the acquired-image barrier did not depend on the acquire stage.
4. Glyph cache instrumentation proves zero redundant rasterization and a 100 %
   hot-corpus hit rate.
5. Idle remains zero-wakeup, zero-CPU and zero-GPU over 60 s.

## 2. Hardware and software (verified)

| Element | Value |
| --- | --- |
| Machine | ASUS VivoBook X412DAP |
| CPU | AMD Ryzen 3 3250U, 2 cores / 4 threads, 1.4–3.5 GHz |
| GPU | AMD Radeon Vega 3 (RADV RAVEN2), UMA |
| Vulkan | loader 1.4.363, RADV Mesa 26.3.1 |
| Kernel | 7.3.4-x412dap-r2 |
| Display | Xorg :0, Maverick, 1920×1080 @ 60 Hz |
| SCLK | 400 MHz during tests (no profile forced) |
| Temperature | 46–56 °C (guard 80 °C) |

## 3. Initial Git state

- HEAD `1b5768f`, branch `perf/presentation-latency`, clean tree, 12 commits
  ahead of `origin/perf/presentation-latency`.
- History includes ZERO WASTE's `902fed5` and the original `80c5660`.
- Inherited artifact `/tmp/opencode/izar-lab/artifacts-izar-zero-waste.tar.gz`
  verified: SHA-256
  `66498204dc6ce48154f23b46d21e79177b9e34bf34abffb5eab6e6e9ae791c1b`,
  matching the ZERO WASTE report.

## 4. Reproduction of ZERO WASTE

B0 (`80c5660`) and B1 (`1b5768f`) were **not rebuilt** in this session. B1's
numbers are taken from `reports/OPERATION_IZAR_ZERO_WASTE_REPORT.md` and are
labelled "inherited" everywhere. B2 was built and measured here. This avoids
re-counting ZERO WASTE's improvements as PHOTON's: only B1 → B2 deltas are
claimed.

## 5. Methodology

Exclusive GPU use, one measurement at a time. Same 20 MB corpus and 240×60
grid configs as ZERO WASTE. Per-process GPU time from `drm-engine-gfx`
(`gpu_busy_percent` is not attributable). Host intervals from `AURA_PERF`.
Validation runs are isolated from performance runs. Raw logs stay in
`/tmp/opencode/izar-lab/`; summaries are in `benchmarks/photon/results/`.

## 6. Previous architecture

Single-threaded `epoll` reactor that also owned Vulkan. Each frame did
`vkWaitForFences(MAX)`, `vkAcquireNextImageKHR(MAX)`, submit and present inline.

## 7. Final architecture

Same single-threaded reactor, but the frame path is non-blocking:

- fence wait and acquire use timeout 0;
- `VK_TIMEOUT`/`VK_NOT_READY` produce `RenderTimings::deferred`;
- `main` keeps the damage pending and arms `FramePacer::defer` (timerfd);
- a successful frame clears the request as before;
- no new threads, channels or locks.

## 8. WSI isolation

See `reports/photon/P01_wsi.md`. Acquire/fence isolation: PASS. Present is
measured fast (p50 0.034 ms) but not architecturally proven: PARTIAL. No busy
waiting: retries are timer-driven only while damage is pending.

## 9. Swapchain state machine

Not formalised into an explicit enum in this campaign. The existing
`OUT_OF_DATE`/`SUBOPTIMAL` branches, zero-extent guard and
`vkDeviceWaitIdle` before recreation were audited but not refactored. This is a
documented limitation, not a claimed PASS.

## 10. GPU microprofiling

No Vulkan timestamp queries were added. Host `frame_total` p50 was 0.247 ms
(FIFO) / 0.250 ms (MAILBOX) during typing, but that is CPU time, not GPU time.
The inherited 1.2–1.75 ms GPU frame cost was not re-attributed. G00–G20
microbenchmarks were not built.

## 11. Damage rendering comparison

Not performed. R0 (full redraw only when damaged) remains the implementation.
No experiment justified replacing it, and no R1–R3 comparison exists.

## 12. UMA behaviour

No memory strategy change. The campaign did not measure DRAM traffic. The
persistent-image copy estimate from the directive remains an estimate, not a
measurement.

## 13. Glyph engine

See `reports/photon/P05_glyphs.md`. `glyph_cache_stats()` was added; the hot
ASCII corpus shows 100 % hits and zero redundant rasterizations.

## 14. CPU performance

`frame_total` p50 0.247 ms (FIFO) / 0.250 ms (MAILBOX). `prepare` was already
sub-millisecond. Saturation attribution remains limited by
`perf_event_paranoid=2`.

## 15. GPU performance

Not certified. `gpu_ms` during an 8 s typing run was 105.5 ms total at 1.32 %
of wall, but per-frame GPU time was not isolated. `P-G01`/`P-G02`:
UNVERIFIED.

## 16. PTY throughput

| Mode | B1 (inherited) | B2 (measured) |
| --- | ---: | ---: |
| FIFO | 4.62 s | **0.363 s** |
| MAILBOX | 0.68 s | **0.362 s** |

## 17. Interactive latency

| Metric | B1 FIFO | B2 FIFO | B2 MAILBOX |
| --- | ---: | ---: | ---: |
| input→present p50 | 16.62 ms | 11.97 ms | **1.91 ms** |
| input→present p95 | 17.86 ms | 17.15 ms | 7.49 ms |

`P-G03` (p95 ≤ 3 ms): **FAIL**; MAILBOX p95 is 7.49 ms.

## 18. Presentation latency

`present_call` p50 0.034 ms (FIFO) / 0.037 ms (MAILBOX). This is the host
interval around `vkQueuePresentKHR`; it does **not** confirm a physical screen
change. No `VK_KHR_present_wait` correlation or optical measurement exists:
`P-G32` PARTIAL, `P-G33` UNVERIFIED.

## 19. Prolonged idle

| Window | Wakeups | CPU | GPU |
| --- | ---: | ---: | ---: |
| 10 s | 0 | 0.000 % | 0.00 ms |
| 60 s | 0 | 0.000 % | 0.00 ms |

The inotify fallback timer is armed only when inotify is unavailable; with
inotify present it stays disarmed, so it causes no periodic wakeups. `P-G16`
(3600 s) is UNVERIFIED; 60 s is PASS.

## 20. Multi-instance scaling

Static instances (blink off, 80×24, 6 s after launch), measured in B2:

| Instances | RSS total | PSS total | Threads | FDs |
| --- | ---: | ---: | ---: | ---: |
| 1 | 44 116 KiB | 25 250 KiB | 5 | 21 |
| 2 | 88 028 KiB | 39 747 KiB | 10 | 42 |
| 4 | 175 228 KiB | 67 404 KiB | 20 | 84 |

RSS is flat per instance (~44 MiB) and PSS per instance falls as shared pages
amortise. This does not justify a shared daemon. Blinking-cursor instances,
active/static mixes and 8/16 instances were not measured.

## 21. Visual correctness

The offscreen readback suite (ASCII, Unicode, combining, wide cells, emoji,
cursor, selection, underlines, padding) passes unchanged. `P-G22`: PASS.

## 22. Vulkan validation

See `reports/photon/P08_correctness.md`. After fixes: 0 errors across the
render suite with synchronization validation, and 0 in a live X11 session.

## 23. Concurrency

Single-threaded reactor; no new threads or locks. Adversarial delay injection
was not implemented (`P-G13`, `P-G24` PARTIAL/UNVERIFIED).

## 24. Soak test

Not performed (`P-G29` UNVERIFIED). No two-hour claim is made.

## 25. Thermal state

46–56 °C observed. The 80 °C guard was never approached. No frequency or power
profile was changed.

## 26. Rejected optimizations

- **WSI-B render worker:** correct in principle, but a large refactor with
  high correctness risk and no adversarial test harness in this session.
- **R1–R3 damage rendering:** no evidence that the extra copy/persistent image
  beats R0 on Vega 3; the ZERO WASTE analysis already estimated a full-surface
  copy per frame as likely counterproductive.
- **`VK_KHR_incremental_present`:** not enabled; content correctness across
  reacquired images cannot be assumed.
- **IMMEDIATE present:** diagnostic only, never default.

## 27. Literature

Not expanded in this session beyond the inherited sources. Claims here rest on
the Vulkan specification behaviour exercised by the validation layer, not on a
new literature matrix.

## 28. Identity migration

**Not performed.** `izar` does not exist yet; the binary is still `aura`. This
is `P-G34`: FAIL.

## 29. Independent audit

No separate auditor could be deployed. `reports/photon/P10_certification.md` is
a cold review of the evidence, not an independent certification
(`P-G37`: BLOCKED).

## 30. Gate matrix

Full machine-readable matrix in `reports/photon/acceptance.json`. Summary:
PASS 14, PARTIAL 11, FAIL 2, UNVERIFIED 10, BLOCKED 1.

## 31. Limitations

See `reports/photon/limitations.md`.

## 32. Exact reproduction

`benchmarks/photon/README.md` lists the build, idle, PTY, typing and validation
commands.

## 33. Final verdict

`PHOTON_PARTIAL`

The campaign produced a real, measured architectural improvement and fixed two
validated Vulkan defects, but it did not satisfy the GPU frame-time,
presentation-confirmation, soak, damage-rendering, identity or independent-audit
gates. No unverified item is reported as PASS.
