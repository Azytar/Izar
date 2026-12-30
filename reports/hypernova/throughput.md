# HYPERNOVA Phase VII: throughput

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured on Xvfb `:58`
(software X11, lavapipe ICD) with the release binary, a 120x40 terminal, the
`benchmarks/hypernova/corpus/ascii-mix.txt` corpus and the short-line
generator, using `benchmarks/hypernova/scripts/pty_e2e.py` (the child floods
its own pts; the harness reads the terminal's `rchar` growth from
`/proc/<pid>/io`). The host is shared, so numbers are three interleaved
rounds.

## End-to-end (pty -> parser -> grid -> render -> present)

| workload | KiB/s |
| --- | --- |
| short lines (`hello world\n` loop) | 1669 / 1672 / 1676 |
| ascii-mix corpus | 11829 / 11887 / 11426 |

Ingest (bytes the terminal reads) with the byte-budget drain, corpus flood:
5.27-5.49 MB/s (HN-EXP-007). The gap between ingest and end-to-end is the
render side: under software WSI every frame blocks in `present_call` for
5-13 ms depending on the damage band, so the terminal reads faster than it
can present. That is the same present-bound picture as Phase IV, not a
parser limit.

## Parser and grid (CPU only, `cargo bench -p aura-core`)

| workload | cost |
| --- | --- |
| ASCII parser, 4 KiB | 2.1-2.5 us |
| sustained ASCII, 4 KiB chunks | 5.95 ms per 1 MB |
| sustained Unicode | 17.70 ms per 1 MB |
| sustained CJK | 20.69 ms per 1 MB |
| sustained SGR | 18.28 ms per 1 MB |
| full-grid ring scroll, 1 000 rows | 263 us |

Sustained ASCII parses at ~168 MB/s, far above the 11.8 MB/s the end-to-end
pipeline achieves; the Unicode/SGR workloads are 3-3.5x slower per byte, and
the corpus floods the parser with SGR, which is where the corpus rate lands
below the ASCII rate.

## Where the ceiling is

- **Present-bound under software WSI.** The frame cadence (~50/s for the
  corpus) times the damage area is the ceiling; the event loop cannot parse
  while `vkQueuePresentKHR` runs on the same thread.
- **Read side.** The byte-budget drain (+58% ingest over the original 16-read
  cap) keeps the pts from backpressuring the writer; more drain does not
  raise the end-to-end rate because present still gates.
- **Parser.** Not the limit for ASCII; for SGR-heavy input it is the second
  largest cost after present (Phase II).

## Verdict for Phase VII

Throughput is set by presentation on this host, and the parser has an order
of magnitude of headroom for ASCII. No throughput change is proposed beyond
the drain budget already committed.
