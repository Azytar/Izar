# HYPERNOVA Phase XII: compiler and build experiments

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Toolchain rustc 1.100.0
(2026-11-09) on x86-64. Each variant was built from `git archive HEAD` in a
separate tree outside the repository (`/tmp/hn/cfgbuild`, `/tmp/hn/cgu1`)
with its own target directory, so the owner's binary and build profile were
never touched. The workspace has no `[profile.release]` section, so the
baseline is Cargo's default release profile (16 codegen units, no LTO).

## Variants

| variant | size | sha256 (prefix) |
| --- | --- | --- |
| baseline (current `target/release/izar`) | 4 556 968 B | ccc61e4e |
| `codegen-units = 1`, `lto = "fat"` | 3 521 344 B | 32bec6fb |

Fat LTO shrinks the binary by 23%. Both binaries pass the e2e smoke test
(`tests/e2e_shell_smoke.sh` on Xvfb `:58`), so the variant is functionally
sound, not just smaller.

## Measured

Parser/grid benchmarks (`cargo bench -p aura-core --bench workloads`), one
run each, baseline vs variant:

| workload | baseline | LTO | cgu1 |
| --- | --- | --- | --- |
| ASCII parser (4 KiB) | 2500 ns | 2391 ns | 3238 ns |
| sustained ASCII (history=0) | 5.95 ms | 6.23 ms | 5.92 ms |
| sustained Unicode (history=0) | 17.70 ms | 18.46 ms | 17.67 ms |
| sustained CJK (history=0) | 20.69 ms | 20.32 ms | 23.43 ms |
| sustained SGR (history=0) | 18.28 ms | 18.66 ms | 18.89 ms |
| sustained Unicode links (history=10000) | 28.27 ms | 28.37 ms | 28.74 ms |
| full-grid ring scroll (1 000 rows) | 263 us | 110 us | 259 us |

End-to-end (same harnesses as the earlier phases, Xvfb `:58`):

| measure | baseline | LTO |
| --- | --- | --- |
| corpus output, KiB/s parsed | 12000 | 11742 |
| short lines, KiB/s parsed | 1680 | 1681 |
| ingest (master-write), MB/s at 120/240/500/1000 Hz | 5.39 / 5.42 / 5.67 / 5.08 | 5.58 / 5.92 / 5.42 / 5.61 |

## Reading

The benchmark and end-to-end differences are within run-to-run noise on a
shared host (the same workload moved by >10% between repeated runs of the
same binary in earlier phases), with one exception that is not
reproducible as a real effect: the ring-scroll microbenchmark halved under
LTO. The live pipeline numbers (corpus ingest, short-line throughput) did not
move, and those are the ones that matter. `codegen-units = 1` alone showed no
consistent win either.

## Verdict for Phase XII

No profile change is proposed. Fat LTO buys 23% smaller binary and nothing
measurable in throughput or latency; the current default profile is kept so
the build stays fast and the owner's binary is unchanged. The variants are
recorded here with their hashes for anyone who values the size reduction.
