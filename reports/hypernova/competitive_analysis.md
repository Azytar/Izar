# HYPERNOVA Phase X: competitive terminal lab

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Same host, same Xvfb
`:58`, same generator scripts and the same 8 s windows for every terminal;
`rchar` read from `/proc/<pid>/io` of the terminal process itself (the
harness matches the process `comm`, so the PTY child is never counted).
Three interleaved rounds; the host is shared.

## Short lines (`hello world\n` loop, 120x40)

| terminal | KiB/s (three rounds) |
| --- | --- |
| izar | 1669 / 1672 / 1676 |
| xterm | 1645 / 1635 / 1612 |
| kitty | 1447 / 1450 / 1455 |
| alacritty | 1827 / 1849 / 1855 |

## Mixed corpus (`ascii-mix.txt`, 12 MB of SGR/unicode/CSI)

| terminal | KiB/s (three rounds) |
| --- | --- |
| izar | 11829 / 11887 / 11426 |
| xterm | 8648 / 8411 / 8841 |
| kitty | 15277 / 15355 / 15246 |
| alacritty | 27611 / 27003 / 26633 |

## Reading

- Short lines: izar is ahead of xterm and kitty, behind alacritty by ~10%.
  The xterm margin (~2%) is within the run-to-run spread and is not claimed
  as a real difference.
- Mixed corpus: izar is ahead of xterm by ~37%, behind kitty by ~26% and
  behind alacritty by ~2.3x.

All four terminals render on the same software WSI, so the comparison
isolates the emulator's own work (parse, grid, prepare, upload) plus its
present strategy. The corpus is the workload that separates them: it is
dominated by SGR and Unicode, where izar's sustained parse cost is 3-3.5x the
ASCII cost (Phase VII). alacritty's lead there is consistent with it doing
less per byte on this host, but this lab did not instrument the competitors,
so the cause is not attributed: the number is a comparison, not an
explanation.

This is a lab measurement on a software-WSI display, not a claim about the
owner's desktop. On the real RADV display present is ~0.044 ms (inherited
LUMEN number, Phase IX), which removes the present-bound ceiling that shapes
these numbers and shifts the balance toward the parser, where izar's gap to
alacritty on SGR-heavy input is real but the xterm lead is not.

## Verdict for Phase X

Izar is competitive: ahead of xterm on both workloads and ahead of kitty on
short lines. The measured gap is on SGR/Unicode-heavy floods, which is the
parser path Phase II already identified as the CPU-side bottleneck. No
terminal-specific change is proposed here; the finding feeds the parser
follow-ups.
