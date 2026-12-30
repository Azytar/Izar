# HYPERNOVA Phase VIII: memory

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured with a
standalone release harness linking `aura-core` (outside the workspace), reading
`VmRSS` from `/proc/self/status`: a 120x41 grid with a 10 000-row history, one
row scrolled into history per line, the exposed row refilled after every
scroll so the history is fully populated and the allocator is not the variable.

## Measured

| history content | RSS for grid + 10 000 rows | per row |
| --- | --- | --- |
| plain ASCII line (120 cells) | 19.5 MiB | ~2.0 KiB |
| every cell a combining grapheme (`e´`) | 86.3 MiB | ~8.7 KiB |

The plain row is essentially the cell array: 120 x 16 B = 1.9 KiB, plus the
`Row` header and the box. The source comment on `MAX_SCROLLBACK_LINES`
(`crates/aura-config/src/lib.rs`) says "at the default 120 columns a row
holds roughly 7 KiB of cells, putting the ceiling near a gigabyte"; the
measured plain row is 2.0 KiB and a grapheme-dense row is 8.7 KiB, so at the
1 000 000-line maximum the worst case is about 8.4-8.7 GiB, roughly 8x the
documented guard. The limit is still a hard bound and the default 10 000
lines costs 19.5 MiB plain or 86 MiB fully styled, but the comment's
arithmetic only holds for sidecar-heavy rows, not for plain ones.

## Where it goes

- Cells: one contiguous `Box<[Cell]>` per row, 16 B per cell. This is the
  irreducible part of a history that must keep every character.
- Graphemes: `Option<String>` per extended cell. An `Option<String>` is 24 B
  inline plus a heap allocation per stored string; a 10 000-line history of
  dense graphemes is 67 MiB more than the plain case. That is the price of
  storing arbitrary Unicode clusters without a font or GPU dependency in
  `aura-core`.
- Hyperlink and underline sidecars: empty unless the row uses them.

## Bounded by design

The history is a `VecDeque` with a hard limit (`set_scrollback_limit`,
clamped to `MAX_SCROLLBACK_LINES` by the configuration); the evicted front row
is recycled into the scrolled row, so a full history allocates nothing per
line (Phase VI: 816 ns/line at 10k vs 596 at 1k). Nothing grows without a
bound: the paste limit bounds one input, the scrollback limit bounds history,
and the CSI parameter array is fixed-capacity.

## Verdict for Phase VIII

Memory use is proportional to what the user asked to keep and bounded by
configuration. The one dense-cost outlier is grapheme strings on a history full
of combining characters; an interning or small-string optimisation would be
the only lever there, and it would change the `Row` API for a case that costs
86 MiB at the default limit, not a leak or a growth. No change is proposed.
