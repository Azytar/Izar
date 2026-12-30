# Grapheme memory (Q3)

Date: 2026-12-04. LAB-A. 120x41 grid, 10 000-row history, VmRSS and
glibc `mallinfo2().uordblks` from inside the process.

## Reproduced, then corrected

HYPERNOVA reported 86.3 MiB for a grapheme-heavy history. On the
HYPERNOVA commit (6348575, built in `/tmp`) and on QUASAR HEAD the same
corpus (every cell `e` + U+0301) measures **53 MiB**; plain ASCII is
19 MiB. The 86 MiB figure was not reproduced from the tree it describes,
so it is treated as a documented HYPERNOVA number, not as a contemporary
baseline. RSS equals heap in both cases, so allocator overhead is small
and the cost is real allocations.

The corpus is 60 grapheme cells + 60 blank cells per 120-wide row, so the
absolute number depends on blanks; the plain-vs-grapheme delta (+34 MiB)
is the meaningful quantity.

## Attribution

- Cells: 120 x 16 B per row = 1.9 KiB, ~18 MiB per 10 000 rows. This is
  the plain case and the irreducible part.
- Graphemes: `Option<String>` is 24 B inline plus one heap allocation per
  stored cluster. That is the +34 MiB.

## Evaluated representation: inline small string

Probe: `Option<Grapheme>` where the short variant holds up to 22 bytes
inline and longer clusters are a `Box<str>`. The slot stays 24 B, so the
row sidecar does not grow, but 2-7 byte clusters (base + one combining
mark, by far the most common) allocate nothing.

| representation | 10 000 rows x 120 cells `e+U+0301` |
| --- | ---: |
| `Option<String>` (current) | 53 MiB total (34 MiB grapheme delta) |
| inline small string | 27 MiB total |

A 22-byte inline variant would also cover most emoji ZWJ sequences.

## Targets

| load | target | measured |
| --- | ---: | ---: |
| grapheme-heavy | <= 60 MiB | 53 MiB (already met on reproduction) |
| advanced | <= 40 MiB | 27 MiB with inline storage (probe) |

## Not yet done

The probe is not integrated: `Sidecar<String>` is used by reflow,
selection, clipboard and shaping, so the integration needs differential
tests for graphemes, clipboard, selection, reflow and row teardown before
it can land. Cell stays 16 B either way.
