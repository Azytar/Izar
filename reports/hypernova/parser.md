# HYPERNOVA Phase III: CPU and parser path

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Workloads: the
`ascii-mix` corpus (200k lines of styled text, `\r\n` line ends) flooded into
a 120x40 terminal on Xvfb `:58`, plus an isolated single-cell keystroke
workload; stage numbers come from `IZAR_PERF=1` histograms and the opt-in
parse/event splits (`IZAR_PARSE_DEBUG`) that were removed after measuring.

## Where the flood time goes (measured)

Per 8 s flood (~12.7k PTY reads, ~16 KiB each), the parse split attributes:

- ascii (put_ascii): ~260 ms
- text (put_text): ~155 ms
- event dispatch: ~505 ms (~60% of parse)

Inside dispatch, by event kind: Control ~410 ms / ~3.7M events (~110 ns each),
CSI ~85 ms / ~0.8M, Print ~0, ESC/OSC/DCS 0. Control is dominated by the
`\r\n` pair: `\r` is a `set_cursor(0, row)` and `\n` is `index()`, which at the
bottom margin runs `scroll_up_recording` -> `scroll` (all rows dirty, exposed
row reset). CSI cost is the SGR sequences in the corpus.

This is small in absolute terms: parse p50 is 0.02-0.05 ms per 16 KiB read.
The flood is present-bound (Phase I bottleneck 1), so parser work matters
mostly for slow terminals, CPU-starved machines, and pty_to_present latency.

## Experiments

### HN-EXP-004 (opI, committed b5bc100): cheap early-outs on the parse path

- `Font::requires_contextual_shaping(ch)` returned the unicode-script
  lookup result for every visible cell. For `ch < U+0250` (Latin, IPA,
  punctuation) no script is contextual, so the lookup is skipped. This is
  the hot per-cell call in `prepare_grid`, where it halves prepare
  (p50 0.438 -> 0.215 ms isolated, 0.439 -> 0.215 ms under the flood).
- `Row::write_ascii` cleared the grapheme sidecar unconditionally; it now
  skips `clear_range` when the range is already clear (the common case).
- Parse-split deltas under the flood were inside run noise; the win is the
  prepare one.

### HN-EXP-005 (opL, not kept as a separate change)

Hypothesis: `scroll_up_recording_inner` allocates `Row::new(width)` per
scrolled line when history is not yet full and then overwrites every cell
via `scroll`. Change: pop the evicted row and swap it into the screen in one
step (only the already-full branch differs; the not-yet-full branch still
needs a fresh row).

Measured under the same instrumented flood, three interleaved rounds:
ctrl 111-114 ns/event in both arms (opJ 113.9/111.2/111.3, opL
111.4/111.9/112.3). No win. The allocation is not the cost; the exposed-row
blanking (`reset_row_with_blank`: a 120-cell fill plus three sidecar clears)
and marking every row dirty dominate.

The recycling `mem::replace` form is in the tree from `61a102c`
(pre-HYPERNOVA); this experiment's pop-swap variant was not integrated as a
separate change, and its measurement stands: no win.

## What this says about the limit

The parse path is not the live bottleneck and is already far from the
parser's microbenchmark limit (~173 MB/s plain ASCII). The remaining Control
cost is structural: a full-screen scroll is inherently O(height) of row
resets per line. Attacking it further would mean not blanking the exposed row
or not marking all rows dirty, which rendering correctness forbids unless the
row is provably repainted before the next frame.

Next targets are the ones Phase I ranked above the parser: the WSI present
path (Phase IV), damage granularity, and the PTY drain cap.
