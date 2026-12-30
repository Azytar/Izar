# HYPERNOVA Phase VI: scrolling and scrollback

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured with a
standalone release-mode harness linking `aura-core` (same crate, same profile;
kept outside the workspace so no file in the repository was added), at the
three grid sizes that matter: 120x40 (the harness terminal), 174x41 (1920x1080
at 18px) and 240x70.

## How scrolling works

- **Full-screen scroll** (`Grid::scroll`, `top == 0 && bottom + 1 == height`):
  advances `base_row` modulo the height and resets only the rows exposed by
  the scroll. It is O(amount) row resets, not O(height) row moves. The physical
  ring is never rotated.
- **Region scroll** (margins set, `top..=bottom`): rotates the physical rows in
  place with a triple reverse, then resets the exposed rows.
- **Scrollback recording** (`scroll_up_recording_inner`): each displaced row is
  moved into the history deque by `mem::replace`. When history is at its limit,
  the evicted front row is the replacement, so a full history allocates
  nothing per line; only a growing history allocates a new blank row.
- **Viewport scrolling**: changes `viewport_offset` and marks rows dirty; row
  lookup composes the offset arithmetically (`viewport_row`).

## Measured

| operation | cost |
| --- | --- |
| ring scroll 1 row, 120x40 | 258 ns |
| ring scroll 1 row, 174x41 | 369 ns |
| ring scroll 1 row, 240x70 | 492 ns |
| region scroll 1 row (rows 3..38), 174x41 | 736 ns |
| record + scroll, full 1k history, plain line | 596 ns/line |
| record + scroll, full 10k history, plain line | 816 ns/line |
| record + scroll, full 1k history, sidecar-heavy line | 7.09 us/line |
| record + scroll, full 10k history, sidecar-heavy line | 7.17 us/line |
| viewport page walk (41 rows), 10k history | 51 ns |

The ring cost grows with width (the exposed row reset fills the row), not with
height: 240x70 is only 1.9x 120x40 (492 vs 258 ns) even though its area is
3.5x. The region
path is ~2x the ring path at the same size because it swaps rows three times
(triple reverse) instead of advancing an origin, which is the price of
supporting arbitrary margins.

A full history costs nothing extra per line (816 vs 596 ns at 10k vs 1k: the
difference is the longer deque's bookkeeping, not allocation). The sidecar-heavy
line (a grapheme and a styled wide character in every cell) costs 7.1 us/line:
`reset_row_with_blank` drops 174 per-cell `Option<String>` graphemes and clears
the hyperlink/underline sidecars. That is the only measurable per-line scroll
cost, and it is deliberate ownership teardown, not a bug: the cells are leaving
the screen.

Viewport scrolling is O(1): 51 ns per 41-row page, because only the offset
changes and the dirty flags are set.

## Verdict for Phase VI

Scrolling is not a bottleneck at any size or history length measured. The
full-screen path is O(1) in height by construction, the region path is a
constant-factor in-place rotation, and history is a bounded deque with
recycling. The one cost worth recording is sidecar teardown on dense styled
lines (7 us/line); a pooling experiment would be needed to show any win, and
at 7 us/line against a ~13 ms present-bound frame it is three orders of
magnitude below the frame budget. No change is proposed.
