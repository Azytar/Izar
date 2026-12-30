# CPU preparation (Q5)

Date: 2026-12-04. LAB-C (private Xvfb, software WSI) with `IZAR_PERF=1`,
sustained `yes "The quick brown fox..."` output, 120x32 grid, default config.

## Contemporary baseline

| stage | p50 | p95 | p99 |
| --- | ---: | ---: | ---: |
| parse | 0.065 ms | 0.224 ms | 0.273 ms |
| prepare | 0.180-0.204 ms | 0.28-0.78 ms | 0.7-2.0 ms |
| upload | 0.012 ms | 0.019 ms | 0.030 ms |
| present_call | 8.08 ms | 11.77 ms | 13.91 ms |
| frame_total | 8.46 ms | 12.11 ms | 14.49 ms |

Present dominates the frame under software WSI, as HYPERNOVA found.
Prepare is ~2% of the frame and ~180-205 us in absolute terms.

## A/B against HYPERNOVA (4779c0a)

Release binary built from 4779c0a in `/tmp/quasar-hn`, interleaved with
the QUASAR binary, two rounds, p50 per 5 s window:

| round | HYPERNOVA | QUASAR |
| --- | ---: | ---: |
| 1 | 0.190, 0.186 | 0.184, 0.187 |
| 2 | 0.186, 0.189 | 0.181, 0.185, 0.182 |

No regression from the flat-attribute background integration (the CPU side
of prepare is unchanged: the instance list is the same). The differences
are inside the host noise.

The historical 215 us figure is preserved as a historical reference:
0.180-0.204 ms today is the same order on a different workload and grid.
The 150/100/75 us targets are not reached; present, not prepare, is the
frame bottleneck, so prepare was not pursued further (QUASAR section 08:
do not optimize a component that no longer dominates the pipeline).
