# P10 — Independent Certification (red team)

The directive requires an auditor that did not implement the components it
certifies. This session is a single agent, so a truly independent process could
not be deployed (same limitation as ZERO WASTE). This is a **cold review of the
evidence**, not an independent certification.

## Attempts to refute the campaign

| Suspicion | Check | Finding |
| --- | --- | --- |
| Inherited gains re-counted | FIFO flood compared to B1's 4.62 s, not B0 | B1 was 4.62 s; B2 is 0.363 s. The gain is new. |
| Benchmark does not render | `record_submit`/`acquire` samples present in the same run | Frames were submitted; the flood child records its own completion. |
| Timestamps misread | `acquire`/`present_call` are host intervals | Report says they do not confirm presentation. |
| Frequency difference | SCLK 400 MHz during tests; no profile forced | Same state as inherited testing. |
| Different workload | Same 20 MB corpus and 240×60 grid configs | Comparable. |
| Quality reduced | No shader, font or pipeline change | Only feature declaration and barrier stage mask. |
| Silent PTY loss | Parser losslessness tests pass; child completes 20 MB | No evidence of loss, not a byte-level screen audit. |
| Polling disguised as reactor | 60 s idle: 0 ctx switches, 0 CPU | No polling at idle. Retry only while damage pending. |
| Unlimited snapshots | No snapshot queue was added | Not applicable to WSI-A. |
| Hidden locks | No new threads or locks | Single-threaded. |
| Semaphore reused early | per-image present semaphores, validation clean | No hazard reported. |
| FIFO harmed by optimization | FIFO flood 0.363 s, acquire 0.024 ms | FIFO improved. |
| Rename regressions | Rename not performed | Not applicable. |

## Open findings

- `vkQueuePresentKHR` is not architecturally proven non-blocking (severity:
  medium; evidence: p50 0.034 ms; impact: theoretical reactor stall under FIFO
  backpressure).
- No adversarial delay-injection harness (severity: medium; status: open).
- No 2-hour soak (severity: medium; status: open).
- No optical/confirmed-presentation measurement (severity: low for
  correctness, high for latency claims; status: UNVERIFIED).

## Verdict

No fabricated PASS was found. The performance claims are supported by raw
logs; the unverified items are labelled as such. Independent certification is
**BLOCKED** on the availability of a separate auditor.
