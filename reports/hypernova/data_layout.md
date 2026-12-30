# HYPERNOVA Phase VII: data layout

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Sizes measured with a
standalone release harness linking `aura-core`; the hot-path reasoning is from
the crate source and the Phase II measurements (`reports/hypernova/parser.md`).

## Type sizes (x86-64)

| type | size |
| --- | --- |
| `Cell` | 16 B |
| `Cursor` | 16 B |
| `Row` | 96 B + heap |
| `Grid` | 120 B |
| `Parser` | 184 B |
| `Csi` / `ParserEvent` | 136 B |
| `Terminal` | 960 B |

## The cell array

`Cell` is four `u32` fields (content, fg, bg, flags), 16 B, no padding, plain
`Copy`. A row's cells are one `Box<[Cell]>`, so a 174-column row is 2.8 KiB and
a full 174x41 screen is ~113 KiB, a contiguous allocation that the parser
writes sequentially and the renderer reads sequentially. The renderer uploads
a `GpuCell` per cell (`crates/aura-render/src/lib.rs`), so the CPU layout and
the SSBO layout are both linear and cache-friendly; there is no
array-of-structs/struct-of-arrays transformation to gain: four u32 per cell is
already one cache line's worth of four cells, and all four fields are read for
every painted cell.

## Sidecars

`Row` carries three `Vec<Option<T>>` sidecars (grapheme strings, hyperlink ids,
underline colours). They are empty vectors for a plain row: a sidecar is only
allocated when a cell actually stores an extension, and `clear_orphan_*`
trims it when the last extension disappears. The cost of this design is that
dense styled rows allocate; the benefit is that the common ASCII row is exactly
`Box<[Cell]>` plus three empty vectors (96 B of `Row` header).

## The ring

The grid is a ring of rows with a `base_row` origin. A full-screen scroll is
an origin advance; logical row r maps to `(base_row + r) % height`. This is why
Phase VI (scroll.md) measured a full-screen scroll at 258-492 ns per row
depending on width, independent of height.

## The parser

`Csi` is fixed-capacity ([u16; 32] params plus presence and subparameter bits),
so parsing a control sequence allocates nothing. `Event` is an enum with
inline `Csi` (136 B); `Osc`/`DcsQuery` carry `Vec<u8>` for the rare string
cases. The parser is a byte-at-a-time state machine that never allocates on the
printable path.

## Verdict for Phase VII

The layout is already what this workload wants: 16 B cells in one contiguous
row allocation, allocation-free ASCII rows, fixed-capacity CSI, and a ring for
O(1) scrolling. The measured hot paths (Phase II: the parser path dominated by
per-cell work, not memory) show no layout-driven stall. A struct-of-arrays
split would shrink nothing that is read together, and a smaller `Cell` would
need packed fields that cost more in extraction than they save in bandwidth.
No change is proposed.
