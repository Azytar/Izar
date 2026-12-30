# Control events (Q2)

Date: 2026-12-04. LAB-A (CPU only, shared host): 7 interleaved rounds,
minimum and median reported, never a single run.

## Measurement boundaries

- `parser` column = `Parser::feed` only (bytes -> events, event discarded).
- `core` column = `Terminal::process`, which runs `feed_spans` and then
  `dispatch`/`put_ascii`/`put_text` for every span (see
  `crates/aura-core/src/terminal.rs:648`).

So the core figure **includes** parsing; the two are not independent and
must not be added.

## Per sequence (one control event plus one printable byte)

| sequence | core min | parser min |
| --- | ---: | ---: |
| SGR reset `\e[0m` | 234 ns | 79 ns |
| SGR fg 256 `\e[38;5;12m` | 301 ns | 139 ns |
| SGR truecolor | 324 ns | 183 ns |
| SGR multi `\e[1;4;31m` | 297 ns | 134 ns |
| CUP `\e[12;40H` | 219 ns | 104 ns |
| EL `\e[K` | 269 ns | 55 ns |
| DEC mode `\e[?25l` | ~180 ns | ~90 ns |
| LF | 541 ns | 26 ns |

## Historical 110 ns reproduced with its corpus

`benchmarks/hypernova/corpus/ascii-mix.txt` (11,996,546 bytes,
529,345 control events):

| layer | MB/s (min) | ns per control event |
| --- | ---: | ---: |
| parser only | 0.37 | 61-62 |
| core (full) | 0.10 | 221-230 |

The inherited "~110 ns per control event" sits between the two. It was
measured in HYPERNOVA from an in-process event-kind split, not from this
benchmark, so it is **not** proven identical to either contemporary
figure. What is established today: syntax alone is ~62 ns/event and the
full parse-plus-state path is ~225 ns/event on this corpus.

The 55% attribution (HYPERNOVA) and the 38% syntax share from the
contemporary profile are different measurements: 55% was ctrl time over
parse time from an event-kind split; 38% is the share of samples in
parser symbols under `perf record` on a mixed bench. They are not
comparable and are not treated as such.

## Where the rest of the time goes (perf, cycles:u)

advance_byte 14.6%, feed_spans 12.5%, parser closure 11%, then
`Grid::reset_row_with_blank` 6.4%, `erase_range_in_row` 4.7%,
`Grid::scroll` 3.2%, `Row::new` 1.6%, `Terminal::dispatch` 5.4%,
`Terminal::sgr` 1.8%.

## Numeric targets: evidence, not a verdict

Interleaved A/B on the same corpus, same bench source, built from the
HYPERNOVA commit 4779c0a (`/tmp/quasar-hn`) and QUASAR HEAD:

| tree | parser ns/event | core ns/event |
| --- | ---: | ---: |
| HYPERNOVA 4779c0a | 54.4, 55.4 | 218.5, 220.4 |
| QUASAR HEAD | 58.9, 59.2 | 202.0, 205.7 |

The core ranges do not overlap, but the only core change is the
`Sidecar::clear_range` fast path, and this host is shared, so the ~7%
difference is reported as evidence of a small improvement, not as a
quiet-host verdict. The parser figures are within noise of each other.
The QUASAR <= 70/40/25 ns control-event targets are measured against the
full core path and are not met; they are UNVERIFIED as definitive
targets until a quiet host is available.

## Hypotheses (C01..C10) - status

- C08 redundant damage suppression: `Sidecar::clear_range` now skips
  canonical-empty ranges (correctness kept, all 133 tests pass). Benefit
  UNVERIFIED: below this host's noise floor.
- Next candidates to measure: `reset_row_with_blank` (full row fill plus
  three sidecar clears per scrolled row) and the SGR `param()` path.
