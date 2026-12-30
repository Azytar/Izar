# HYPERNOVA Phase IV: the WSI present path

Date: 2026-12-04. Branch `engineering/izar-hypernova`. All numbers below are
measured this session on Xvfb `:58` (1280x800, no DRI3) with the lavapipe ICD,
a 120x40 terminal unless stated, `IZAR_PERF=1` stage histograms, the corpus
written into the terminal's own pts (the mechanism of Phase IX's harness, see
below), and 5-8 s windows.

## Why present dominates

`render_with_timings` runs on the reactor thread: prepare -> fence wait ->
acquire -> upload -> record/submit -> present. With the default mailbox mode
and no DRI3, the present is a software copy done by lavapipe (llvmpipe) into
the Xvfb window. Every stage except present is microseconds:

| stage | p50 (corpus flood, 120x40) |
| --- | --- |
| prepare | 0.39 ms |
| fence_wait | 0.003 ms |
| acquire | 0.004 ms |
| upload | 0.02 ms |
| record_submit | 0.03 ms |
| present_call | **18.5 ms** (plain-line flood), 11.4 ms (corpus) |
| frame_total | 18.9 ms |

`frame_total` is present plus a fraction of a millisecond. The event loop can
do nothing else while `vkQueuePresentKHR` runs, so the present sets the frame
cadence (~35/s for a full-frame flood at 120x40, ~52/s for the corpus, whose
smaller per-frame damage band presents faster).

## Present cost scales with the presented area, not with damage

| grid | present_call p50 | render calls/s |
| --- | --- | --- |
| 20x5 | 0.85 ms | 78 |
| 60x20 | 4.66 ms | 77 |
| 120x40 | 18.2 ms | 34 |
| 160x50 | 24.5 ms | 26 |
| 200x60 | 32.1 ms | 20 |
| 240x70 | 47.2 ms | 14 |

Two things follow. First, at small grids the cadence is capped near 78/s even
at `max_fps = 120`; present is still the limiter, just a cheaper one. Second,
the cost is roughly linear in the window area (120x40 = 4800 cells -> 18 ms;
240x70 = 16800 cells, 3.5x the area -> 47 ms, 2.6x the cost), i.e. a software
copy/convert of the swapchain image.

Control-only payloads at 120x40 confirm the floor is per-present and not
per-cell: a backspace flood (`\x08`, cursor moves, no cell changes) still pays
5.2 ms per present, and a line-feed flood (full scroll, all rows dirty) 6.8 ms.

## What does *not* change the present cost

- **Present mode.** `present_call` p50: mailbox 18.0 ms, fifo 17.9 ms,
  immediate 18.3 ms (plain-line flood, 120x40); corpus 11.5 / 11.5 / 11.3 ms.
  Under software WSI the mode does not change the present call itself; the
  earlier baseline measurement that mailbox yielded a higher throughput
  (baseline.md) reflects queueing/coalescing outside the call, and this
  table only speaks to the call's duration. (On real hardware the mode
  mattered in earlier campaigns; this is an Xvfb-specific result and is
  marked as such.)
- **fps cap.** Raising `max_fps` from 120 to 1000 changes nothing on the
  corpus flood (3.42-3.56 MB/s, ~52 calls/s): the pacer never binds because
  present itself is slower than every interval it could impose. Lowering it
  *below* the present rate does bind and hurts: at 30 the corpus ingest
  rises to ~43 MB/s only because the pacer deliberately skips frames while
  pty_to_present grows to 33 ms; at 20 ingest drops again to 37 MB/s.
- **ICD.** The RADV (radeon) ICD cannot present on Xvfb without DRI3
  ("No DRI3 support detected - required for presentation"), so lavapipe is
  forced by the environment, not chosen.

The full fps sweep on the corpus (MB/s, pty_to_present p50): 120 -> 3.3, 12.8 ms;
60 -> 13.3, 16.7 ms; 45 -> 22.3, 22.4 ms; 35 -> 28.7, 28.6 ms; 30 -> 42.9,
33.5 ms; 20 -> 37.1, 50.0 ms. Ingest peaks when the frame budget is just
above the present cost; the 30 setting is a lucky point where coalescing
fits, not a smooth optimum.

## Decoupling present: what the code allows

The present is already non-blocking in the acquire sense (`acquire_next_image`
with a 0 timeout; a WouldBlock defers the frame with `frame_pacer.defer`), and
HN-EXP-002 measured that deepening the swapchain does not help because
acquire/fence_wait are already ~3 us. The blocking part is the present call
itself on the reactor thread. This campaign's invariants (no worker threads,
no async runtime: one thread runs the event loop, parser and renderer) rule
out moving it to another thread, which is exactly the change that would help
under software WSI. Under a real display the inherited LUMEN figure is
0.044 ms, where the present is not the problem at all.

## PTY drain (Phase VII preview)

The drain cap was measured with a clean pair (same tree, only the `0..16` at
`main.rs:822` changed to `0..64`), four interleaved rounds: ingest 3.34-3.54 ->
4.70-5.22 MB/s (+40%), render cadence unchanged (~50/s), pty_to_present
unchanged (~13 ms). Recorded as HN-EXP-006. The cap feeds the pipeline but
cannot move the latency, which is set by present.

## Competitive position under identical software WSI

Same corpus, same pts-write harness, same Xvfb, 8 s each, first-connection
runs: alacritty 25.6 MB/s, kitty 16.2, wezterm 6.0, xterm 5.6, izar 3.4
(drain 16) / 4.9 (drain 64). These are not apples to apples on the rendering
side: kitty and alacritty are GPU renderers whose swapchain present on Xvfb is
a different code path than Izar's, and all figures are dominated by software
WSI. They are recorded here as the comparable-environment datapoint; the
real-display comparison stands as the meaningful one.

## Verdict for Phase IV

The present path is the dominant cost under software WSI and is not
improvable within this campaign's invariants (single thread, no quality
reduction, no validation changes). The measured, committable win on this
axis is the PTY drain cap (HN-EXP-006), and the present itself is a
limitation to record, not a bug to fix: on the owner's real display the same
code path costs 0.044 ms.
