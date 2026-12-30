# HYPERNOVA Phase XIII (simplifier): simplification review

Date: 2026-12-04. Branch `engineering/izar-hypernova`. What this campaign
changed in the tree, what was tried and not kept, and what a simplifier pass
would find.

## Changes kept

| change | commit | measured effect |
| --- | --- | --- |
| PTY drain bounded by a 256 KiB byte budget | 8951987 (drain cap 64 in b52256b) | ingest +58% over the original 16-read cap, present cadence unchanged |
| batch printable writes, recycle history rows | 61a102c (pre-HYPERNOVA) | row recycling alone measured no win (HN-EXP-005); the batching is the FINAL LIGHT baseline |
| `viewport_row` resolved once per row in prepare | 0a3f091 | prepare p50 0.542 -> 0.449 ms (-17%) |

Only the drain budget is a throughput win from this campaign. The row
recycling was already in the baseline; HN-EXP-005 measured that its
per-line allocation saving is not the cost driver, and that result is
recorded rather than hidden.

## Tried and not kept

- Dense background reciprocal instead of integer divide: ~27% slower and
  fails the cell-boundary pixel test (Phase IV, HN-EXP-008).
- Vertex-shader instance expansion (`gl_InstanceIndex / 4u`): sparse
  backgrounds 135.5 -> 92.5-115.8 us, dense and glyph paths unchanged, and
  two GPU tests fail. Not kept.
- Fat LTO / `codegen-units = 1`: smaller binary, no throughput or latency
  win (Phase XII).

## What a simplifier pass would find

- The renderer's two pipelines share the push-constant layout and the cell
  SSBO; the dense background path duplicates the cell decode the vertex
  shader also does for sparse. That duplication is the price of having the
  dense path derive cells per fragment, and removing it is exactly the
  experiment that failed to pay off.
- The per-row sidecars (`Option<String>` graphemes, hyperlink, underline)
  are three parallel vectors with independent clear paths. They were
  measured (Phase VIII) as the only memory outlier; a small-string or
  interning scheme would simplify them but changes the `Row` API for a
  bounded cost at the default limit.
- The perf module keeps eight named spans plus the parse split hooks; the
  hooks are opt-in behind `IZAR_PERF`/`IZAR_PARSE_DEBUG` and compile out of
  the hot path when unset.

No code change is proposed: each candidate simplification either is the
thing that was measured and rejected, or trades a bounded cost for an API
change with no measured benefit.
