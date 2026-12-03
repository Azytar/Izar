# OPERATION IZAR - LUMEN

Minimize necessary work. Every pixel justified.

Date: 2026-12-03. Repository: `/home/axiom/Proyectos/Aura`.
Branch: `engineering/izar-lumen`, created from `engineering/izar-photon`
(d492d82). Candidate binary SHA-256 at measurement time:
`961797b81d703d2b3bd37d0d029c57d1e8469e7577b10ac1e4a9c060a9654bc8`.

**Global verdict: `LUMEN_PARTIAL`.** GPU timestamp instrumentation, the GPU
cost model and a damage-target prototype are delivered with reproducible
measurements. The damage answer, the identity migration, the adversarial WSI
laboratory, long endurance and the independent audit remain open.

## 1. What was actually built

1. **GPU timestamp queries** (`crates/aura-render/src/lib.rs`): one reusable
   timestamp pool, four queries per frame in flight plus a transfer pair,
   `timestampPeriod` conversion, `timestampValidBits` wraparound, non-blocking
   reads with `VK_NOT_READY` deferral, and no `WAIT_BIT`. Opt-in through
   `AURA_GPU_PROFILE=1`; folded into `AURA_PERF` output as `gpu_frame`,
   `gpu_render`, `gpu_transfer`.
2. **GPU autopsy harness**
   (`crates/aura-render/examples/gpu_autopsy.rs`): fixed cost, pixel, glyph,
   background, cursor, selection, font-size, resolution and damage-curve
   measurements.
3. **Damage-target prototype** in the offscreen renderer (`set_damage`), with
   a scissored clear, plus a unit test proving damaged redraw equals full
   redraw pixel for pixel.
4. **Vulkan validation** with synchronization validation, which found two real
   query-lifecycle defects that were then fixed.

Raw logs: `benchmarks/lumen/results/`. Manifest:
`benchmarks/lumen/manifests/2026-12-03-b3.md`. Gate table:
`reports/lumen/acceptance.json`.

## 2. The 18 required questions

1. **Why did Aura consume so many resources?** Inherited finding: blocking
   swapchain waits and idle polling, then redundant per-frame work. LUMEN adds
   that the per-cell background path is the single most expensive draw on
   Vega 3 (about 3.0 ms at 1080p).
2. **What did ZERO WASTE fix?** Idle polling and hot-path overhead; see the
   inherited report.
3. **What did PHOTON fix?** Blocking acquire and fence waits (zero timeout,
   deferred frames), plus the `DemoteToHelperInvocation` feature and the
   acquire-stage barrier dependency. Both fixes are still present in B3.
4. **What did LUMEN fix?** It added non-blocking GPU instrumentation and fixed
   the query lifecycle it exposed: queries read before any submission, and
   `vkResetQueryPool` without `hostQueryReset`. It also proved the damage
   equivalence failure mode (glyph alpha accumulation) and fixed the
   prototype.
5. **How much does drawing text really cost?** On the visible path at
   1080p, a full-frame render with a PTY flood measured 0.664 ms p50 and
   0.789 ms p95 of GPU render time. Offscreen, a full 174x41 glyph grid is
   927 us; a clear is 90 us.
6. **What is the fixed pipeline cost?** About 19 us per submission, of which
   about 7 us is the empty render pass.
7. **What limits Vega 3?** Fragment work, dominated by the background path and
   then by glyph coverage. Not submission count, not acquire, not present.
8. **When is partial rendering worth it?** Always for small damage on a
   persistent target: one cell costs 86.6 us against 929 us, about 90%
   saved. It stops paying when the damage is large and a copy is needed to
   reach the swapchain.
9. **Which strategy was selected?** R0 remains integrated. R2
   (per-swapchain-image generation tracking) is the evidence-backed next
   step, conditional on proving content preservation.
10. **Which were rejected?** R1 with a full copy, because the copy alone
    costs about 2 ms, more than the entire render pass it would save.
11. **How much graphics work was eliminated?** None in production yet. The
    prototype shows up to 90% of the render span is avoidable for small
    damage.
12. **How much CPU work was eliminated?** None claimed this session.
13. **Energy reduced or only time?** Not measured; no energy claim is made.
14. **Does reactor blocking remain?** Acquire and fence waits are
    non-blocking. `vkQueuePresentKHR` can still block for a finite time by
    spec and was not adversarially tested.
15. **Is Vulkan correctness maintained?** Yes for the tested paths: zero
    validation and synchronization-validation errors on the live terminal and
    the offscreen autopsy; full suite green.
16. **Is it stable over long sessions?** Unverified. Only 60 s idle was run;
    no two-hour soak.
17. **What limitations remain?** See `reports/lumen/limitations.md`: R2 not
    implemented, WSI adversarial harness not built, long endurance not run,
    presentation not observable, migration not done, independent audit not
    done.
18. **What future improvements would justify their complexity?** R2, because
    the measured damage curve shows a large, repeatable saving and because it
    avoids the copy that kills R1. Background-path region rendering, because
    it is the largest single draw cost.

## 3. Key numbers

| Metric | Value |
| --- | --- |
| WSI GPU frame p50 / p95 | 0.668 / 0.793 ms |
| WSI GPU render p50 / p95 | 0.664 / 0.789 ms |
| Acquire p50 / p95 | 0.029 / 0.040 ms |
| Present call p50 / p95 | 0.044 / 0.082 ms |
| Offscreen clear 1080p | 90.2 us |
| Offscreen full grid 1080p | 927.5 us |
| Offscreen grid + backgrounds | 3750.1 us |
| Minimum submission frame | 19.2 us |
| Damage: one cell / 10% / 100% | 86.6 / 224.6 / 929.9 us |
| Vulkan validation errors | 0 |
| Idle 60 s submissions | 0 after startup |

## 4. Reproduction

```sh
cargo build --release --locked
cargo run -p aura-render --release --example gpu_autopsy
AURA_PERF=1 AURA_GPU_PROFILE=1 ./target/release/aura --config-file <cfg>
VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1 \
  AURA_GPU_PROFILE=1 ./target/release/aura --config-file <cfg>
cargo test --workspace --all-targets --all-features --locked
```

## 5. Verdict

`LUMEN_PARTIAL`. The central question - what does a frame actually cost on
Vega 3 - is answered with GPU timestamps on the real device, and the damage
question is answered as far as it can be without R2. The campaign is not
certified: migration, endurance, adversarial WSI and independent audit are
still required. No limitation above is reported as a pass.
