# Performance

For Unicode and style investigations, profile the parser/core independently
from the native terminal. Keep payload construction and history prefill outside
the workload timer, use the same retained-history capacity, and preserve exact
binary hashes and every repetition. CPU samples and allocation profiles explain
costs; instrumented runs must not be used as uninstrumented throughput results.
Native profiles include the graphics driver: llvmpipe executes shaders on the
CPU and cannot establish physical-GPU bottlenecks. Keep these profiles and all
new measurements outside the checkout.

For automated comparisons across Izar, Alacritty, Kitty, WezTerm and xterm,
see [the multi-terminal harness](TERMINAL_BENCHMARKS.md). Its reproducible
workloads generate private HTML/CSV/JSON/SVG artifacts outside Git checkouts.
`./tools/benchmark.sh` automates discovery and displays linear median bars in
the terminal and browser; `--nvim` adds a separate instrumented real-editor
fixture with exact input, status-line pixel witnesses and viewport/search checks.
Editor startup and edit clocks include editor and fixture overhead; these
samples remain separate from native helper clocks and core microbenchmarks.
`--current-session` reuses the desktop's X11/XWayland `DISPLAY` and driver
environment; the default still owns an Xvfb for software checks. Every key/chord
verifies focus atomically before delivery; this guard precedes the input clock,
while delivery/release overhead remains included. Keep the desktop idle and
unobscured. Light median bars and `overview.svg` use the same renderer for both
modes. Reports identify GL probe renderers and Vulkan device inventories,
including mixed or unknown results; they do not attest per-process GPU selection.
Do not pool desktop GPU and Xvfb/software samples into one campaign.
Desktop fixtures record their initial managed geometry, then withdraw/remap
only owned windows outside tiling rules and confirm the exact requested PTY
grid and client extent. Cell steps may be inferred from a nonmatching initial
grid with fractional tails, but the final assertions remain exact. Neovim
requires fresh resize acknowledgements before edit sampling. Output/input
workload clocks start after geometry preparation; startup-to-witness clocks
include that preparation and do not describe natural managed-window startup.
Failed warmups retain their causes and stop further rounds, rather than
repeating an invalid campaign or treating missing samples as zero.

Printable-output changes should be compared with separate baseline/candidate
executables and recorded hashes, retaining unfavorable repetitions. The core
workloads cover scalar parser output, terminal writes and bounded-history
scrolling; they do not measure presentation. Printable spans retain the public
scalar parser events. Differential tests compare spans with bytewise parsing and
scalar terminal writes, including malformed UTF-8, wide pairs, combining marks,
links, decoration, delayed wrap, character sets and insert mode. Recording scroll
is also compared with the previous cloning algorithm and checks buffer ownership.

Native comparisons additionally exercise render coalescing. `window.max_fps`
sets a render-call ceiling while the event loop continues to service input and
output. Record the effective setting when comparing builds; a changed rate is
not evidence of faster GPU presentation. Keep collected measurements private.

Background rendering selects full-screen shading for dense painted grids and
instanced cell quads for sparse ones. Both paths share one pipeline, avoiding
a separate first-use pipeline compilation when opening a dense TUI. Sparse
palette, selection and inverse/faint colors are resolved in the vertex stage;
default undecorated cells emit degenerate geometry. Empty and hidden text cells
also emit degenerate geometry instead of rasterizing a placeholder before discard.
Compare sparse cursor/selection traffic with dense colored TUI output; reduced
fragment work can trade against more vertex work. Exact readback tests cover
dense and sparse grids, erasure and custom palettes, including padding and
spacing. Keep software-renderer results separate from physical GPU results.

The surface renderer now caches **static background coverage per dirty row**.
Unchanged cursor blinks no longer scan the whole grid to choose the sparse or
dense background pass. Cursor and selection coverage is evaluated separately;
selections covering more than one quarter of the grid select dense drawing
immediately, while shorter selections inspect only their own cells to avoid
double-counting already painted backgrounds. Font/palette/grid invalidation
resets the cache; an independent full-grid reference is used in randomized
row-update and cursor/selection differential tests. The offscreen renderer
continues to use that reference scan.

## Reproducing

```sh
cargo build --release --locked
cargo bench --locked -p izar-core -p izar-text
```

`cargo bench` also runs the crates' unit tests, so the output includes the test
summary; the timing lines are the ones starting with a benchmark name.

### Wrapped-history resize methodology

The core benchmark also fills retained history outside the timer, using either
separate 160-column paragraphs or a single continuous paragraph built from
80-character blocks. Each workload ends with CRLF to fix the insertion point.
For 1,000 and 10,000 retained rows, capacity is `history * 2 + 64`; eight
round trips run from 80x25 through 73x22 and back, asserting unchanged
restored history length. These are host-side core resize timings, not GPU
presentation or input latency measurements.
