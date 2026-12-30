# HYPERNOVA independent audit

Date: 2026-12-04. An independent reviewer (a separate agent that did not run
the experiments) read `reports/hypernova/*.md`, `experiments.jsonl` and
`acceptance.json` against `AGENTS.md` and `docs/ARCHITECTURE.md`. It changed
nothing. This file records its findings and what was done about each.

## Summary of the audit

The campaign's central conclusions held up: present-bound under software
WSI, parser far from the limit, GPU raster not the problem for glyph work.
The audit's complaints were about bookkeeping: arithmetic errors in derived
numbers, tables for the same measurement that disagree across documents,
one acceptance note that misstated where a measurement was taken, and PASS
gates without a recorded supporting measurement. It counted 28 findings.

## Findings addressed (corrected in the reports)

- **Arithmetic.** `~5.3 ns per glyph instance` was wrong (924 us / 7134
  instances = ~130 ns); corrected in `shaders.md` and `literature.md`. The
  scroll factor "240x70 is 1.3x 120x40" was 1.9x; corrected in `scroll.md`.
- **Superlatives contradicted by the numbers.** "superlinear only at the
  top" (the data is sublinear) and "below one 60 Hz frame only for the glyph
  path" (3.1 ms is also below it); corrected in `shaders.md`.
- **A target declared met by a different workload.** `bottlenecks.md` said
  the 5.5 MB/s target was reached for `yes`-like output; it now states that
  is a different workload and not counted (H-G20..H-G22 are NOT_REACHED).
- **A superseded number quoted as current.** `baseline.md`'s "~0.6-0.7 MB/s"
  is the withdrawn single-run figure; corrected to ~1.6 MiB/s.
- **A preliminary table presented as final.** `baseline.md`'s terminal
  comparison is now labelled preliminary and superseded by
  `competitive_analysis.md`.
- **A wrong source comment paraphrase.** `memory.md` now quotes the actual
  `MAX_SCROLLBACK_LINES` comment and notes the measured worst case (~8.4 GiB)
  is ~8x its "near a gigabyte" guard.
- **A label conflict on ingest vs end-to-end.** `throughput.md` now says the
  two are different quantities and should not be compared directly.
- **A three-way conflict on HN-EXP-005.** The recycling form is from
  `61a102c` (pre-HYPERNOVA, verified with `git log -S`); `parser.md` no longer
  says "not committed" and the jsonl record says where the form came from.
- **Present mode.** `gpu.md` now scopes its "does not matter" to the present
  call's duration, which is what it measured.
- **Smaller corrections.** "All five terminals" (four in the table), the 2%
  xterm margin being inside the spread, the latency "almost entirely"
  qualifier (73% in one case), the p95 figure, a Phase II/III mix-up, and the
  scroll figure in `data_layout.md`.

## Findings addressed (in acceptance.json)

- **Source of the latency data.** The note said "on the real display"; the
  data is from Xvfb. Corrected. H-G25 (p99) has no p99 measurement, which the
  note now says.
- **Unsourced PASS gates.** H-G03/04/05/09 are now `PASS_TEST_SUITE`,
  H-G07/08 `PASS_NO_LAYER_INSTALLED`, H-G10 `PASS_XVFB_ONLY`, H-G13
  `PASS_INHERITED_PARTLY`, H-G14 `PASS_INHERITED`, each saying how it was
  established.
- **p50 vs p95 and mixed sources** in the H-G16..H-G19 note: corrected.
- **A mislabelled key** (`offscreen_full_glyph_grid_1280x800_us`, measured at
  1080p) renamed.
- **`base_commit`** is now the head commit (6348575) instead of "HEAD".
- H-G40 becomes `PASS_WITH_FINDINGS_CORRECTED`.

## Findings not fully resolvable

- **No validation layers are installed**, so H-G07/H-G08 cannot be stronger
  than the test-suite evidence (`limitations.md`).
- **The short-line comparison tables** in `baseline.md` (preliminary) and
  `competitive_analysis.md` (final) come from different rounds under
  different host load; both are kept and the later one is the comparison.
- **The parser's share of wall time**: the per-batch p50 (<1%) and the
  summed split (~11%) measure different things; no single number was chosen,
  since both are in `parser.md`.
- **Display switches (`:57` vs `:58`)** between experiment rounds cannot be
  undone after the fact; both are the same Xvfb geometry and software WSI,
  and each record keeps the display it was measured on.
- **`compiler.md`'s "ingest (master-write)"** label describes a harness the
  baseline report documented as measuring the wrong path; the numbers
  resemble the pts ingest, but the label is kept as recorded rather than
  rewritten.
- **Thermal and idle gates** rest partly on inherited measurements from the
  previous campaigns.
