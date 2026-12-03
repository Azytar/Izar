# Certification

## Verified this session

- GPU timestamps on the real Vega 3, converted with `timestampPeriod` and
  masked by `timestampValidBits`.
- Non-blocking reads: no `VK_QUERY_RESULT_WAIT_BIT`; `VK_NOT_READY` defers.
- Fixed cost, pixel cost, glyph cost and background cost measured.
- WSI GPU frame p95 0.793 ms at 1080p (gate L06).
- Damage curve measured; R1 rejected by the copy cost; damage equivalence
  test passes.
- Vulkan validation with synchronization validation: zero errors on the live
  WSI terminal and on the offscreen autopsy.
- Full test suite, `cargo fmt --check`, and
  `cargo clippy -- -D warnings`: clean.
- 60 s idle with zero submissions and zero periodic wakeups.

## Not verified

- R2/R3 implementation, damage history bounds.
- Injected-delay WSI adversarial harness.
- Input-to-present latency (no synthetic keystrokes were measured).
- Unicode throughput regression and extended glyph-cache corpora.
- 300/900/3600 s idle, first interaction after idle, two-hour soak.
- Presented-frame observability and optical latency.
- Energy and replaced-frame counts.
- Aura -> Izar migration.
- Independent red-team audit of the candidate.

## Verdict

`LUMEN_PARTIAL`: the GPU cost model and the measurement infrastructure are
delivered with reproducible evidence, and the damage question is answered as
far as the architecture allows without R2, but several essential campaign
requirements (migration, endurance, adversarial WSI, independent audit)
remain open.
