# HYPERNOVA Phase I: the actual limit

Date: 2026-12-04. Branch `engineering/izar-hypernova` at c1f99b3 (the FINAL
LIGHT checkpoint). Binary B1 = `target/release/izar`
sha256 `812d1c284da8a2b1580eaeea2c2a018f3d2c99ebb0c36873fdf7a701c1d70c13`.
All measurements on the dedicated Xvfb `:58` (1280x800) with the real RADV
device unavailable there (Xvfb has no DRI3; see below), 120x40 window,
scrollback 10000, cursor blink off.

## Baseline chain recovered

From the inherited LUMEN baseline table (transcript):

| ID | Meaning | Commit |
| --- | --- | --- |
| B0 | Aura before ZERO WASTE | 80c5660 |
| B1 | ZERO WASTE | 1b5768f |
| B2 | PHOTON | d492d82 |
| B3 | LUMEN | engineering/izar-lumen |

The current tree is B3 + FINAL LIGHT (c1f99b3). B0/B1/B2 were not rebuilt
(the owner's released binary must not be replaced and the historical commits
are not checked out); inherited numbers are quoted as such below.

## Inherited measurements (from the LUMEN/FINAL LIGHT reports)

- LUMEN acceptance (B3, RADV RAVEN2 on the real display):
  `wsi_gpu_frame_p50_ms` 0.668, `wsi_gpu_frame_p95_ms` 0.793,
  `wsi_acquire_p50_ms` 0.029, `wsi_present_call_p50_ms` 0.044;
  offscreen full grid 1080p render 927.5 us, solid background 90.2 us,
  minimum submission 19.2 us; damage one cell 86.6 us, 10% 224.6 us,
  100% 929.9 us; idle 60 s render calls/s 0.0; validation errors 0.
- FINAL LIGHT (c1f99b3, damage journal): blink fixture frame_total p50
  0.08-0.10 ms with damage vs 2.3-3.7 ms with `IZAR_DAMAGE=0`, same render
  cadence; 2 h soak 19.94 renders/s p50, peak 67 C under the 80 C guard.

## Re-measured on this host, this session (B1 binary)

`cargo bench --offline -p aura-core --bench workloads` and
`-p aura-text --bench glyph_workloads` (single-threaded CPU, no display):

- ASCII parser 4 KiB: 2108.6 ns
- sustained 1 MB, history=0: ASCII 6.05 ms (~173 MB/s), Unicode 18.46 ms,
  CJK 21.46 ms, Unicode links 24.01 ms, SGR 19.03 ms
- sustained 1 MB, history=10000: ASCII 6.66 ms, Unicode 24.49 ms,
  CJK 21.88 ms, links 31.95 ms, SGR 21.28 ms
- scrollback traversal 10k lines: 7.68 ms
- font metrics -> geometry: 162.7 ms (one-time, outlier)
- aura-text: glyph cache hit 60.2 ns, shaped grapheme cache hit 142.5 ns

The parser alone sustains ~150-170 MB/s of plain ASCII in a microbenchmark,
so the parser is not the limit of the live pipeline.

## End-to-end pipeline (corrected harness)

The first e2e harness wrote the corpus into the terminal's PTY *master*. That
is the child's *input* path: it goes through the line discipline (canonical
mode, echo) and the terminal never reads it back as output. That is why it
stalled at the 20 KiB input buffer and why a raw PTY with `cat` appeared to
drain 17 MB. The corrected harness
(`benchmarks/hypernova/scripts/pty_e2e.py`) makes the child produce output on
the slave side (`SHELL` = a script that floods), and measures the terminal's
`rchar` growth from `/proc/<pid>/io`.

Sustained throughput, 120x40, short scrolling lines ("hello world\n" in a
loop), same Xvfb, same generator. The host is shared and noisy (load average
4.2 during these runs), so the table is interleaved repeats, not single runs.
This is the preliminary baseline round (third round suppressed by host
load); the later competitive lab (`competitive_analysis.md`) re-ran all four
terminals and supersedes it for the comparison:

| terminal | KiB/s (3 interleaved rounds) |
| --- | --- |
| izar B1 | 1640 / 1635 / 829 |
| xterm | 1602 / 1587 / 701 |
| kitty | 1449 / 1413 / 929 |
| alacritty | 1738 / 1447 / 749 |

The earlier single-run table (izar 634, xterm 721, alacritty 700, kitty 891)
was measured back-to-back in one order under a different host load and is
superseded: izar is comparable to xterm/alacritty and ahead of kitty on
identical generators. With a faster generator (`yes "hello world"`) izar
reaches 6766 KiB/s. Corpus flood (`ascii-mix.txt`, 12 MB mixed SGR/unicode/CSI):
izar 4413-4747 KiB/s.

Present mode materially changes the rate (short-line flood, Xvfb): mailbox
1669 KiB/s, immediate 582, fifo 600. `max_fps` 30/120/1000 gives
1200/1669/1635 KiB/s; the ceiling is not the limit at 120+.

## Where the time goes during a flood

`IZAR_PERF=1` blocks, 5 s windows, 120x40, corpus flood, current run:

- `parse` n=5112 p50 0.050 ms p95 0.186 ms (the parser is <1% of wall time)
- `frame_total` p50 12.2 ms, `present_call` p50 11.5 ms, `pty_to_present`
  p50 13.5 ms; `prepare` p50 0.68 ms, `upload`/`record_submit` p50 0.03 ms,
  `acquire`/`fence_wait` p50 0.003-0.004 ms
- render cadence 69-73/s; the terminal blocks on present

An earlier run on the same host measured `present_call` p50 36 ms and
cadence 20-24/s; the host load and Xvfb WSI timing vary between runs, so
both regimes occur and the stage shares are what matter.

Per-thread CPU (flood, 5 s): main thread ~59% of a core, a second izar
thread ~16%, the WSI swapchain thread ~14%, four llvmpipe threads ~7% each.
The cycle is: drain PTY (16 KiB batches, 16 per pass) -> render (upload +
record + submit) -> `vkQueuePresentKHR` blocks ~36 ms -> next pass.

## The Xvfb caveat

On Xvfb the real RADV device is rejected for presentation (no DRI3), so the
hundred-MB/s-class GFX9 raster path is not exercised; lavapipe (llvmpipe)
does the frame work and the WSI present is a software copy. The RADV
`present_call` figure on the real display is 0.044 ms (LUMEN); on Xvfb it is
~36 ms. Absolute present numbers from Xvfb are therefore a software-WSI
floor, not a statement about the Vega 3. Relative comparisons (parser cost,
damage, frame pacing, CPU split) remain valid, and the terminal-vs-terminal
table above was measured under the same software-WSI conditions for all four.

## Real limit vs aspirational limits

- Real: ~1.6 MiB/s sustained end-to-end for 11-byte lines on this host
  under software WSI (the interleaved table above; the earlier single-run
  ~0.6 MB/s figure is superseded); the PTY+render+present loop, not the
  parser, is the limit.
- Aspirational (from the directive / earlier gates): PTY 5.5 MB/s sustained,
  input_to_present p50 <=2 ms / p95 <=3 ms, full redraw p95 <=500 us,
  small damage p95 <=100 us.
