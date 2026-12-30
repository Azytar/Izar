# Measuring performance

Choose the workload that matches the question. Record the commit, build
profile, font, grid dimensions, history size, display server and Vulkan driver.
Keep raw samples outside the checkout and separate software Vulkan runs from
physical GPU runs.

| Question | How to check | What the result covers |
| --- | --- | --- |
| How much does a control sequence cost? | `cargo bench --locked -p izar-core --bench control_events` | Parser dispatch and full terminal processing, measured separately |
| How does history affect resizing? | `cargo bench --locked -p izar-core --bench workloads` | Grid operations and reflow |
| How much work does a font change require? | `cargo bench --locked -p izar-text --bench glyph_workloads` | Font metrics, shaping, rasterization and cache behavior |
| Which stage consumes frame time? | `IZAR_PERF=1 target/release/izar` | Host time in the running application |
| How do emulators compare on the same workload? | [Terminal benchmark guide](TERMINAL_BENCHMARKS.md) | End-to-end workloads with a specified measurement boundary |

The control benchmark uses decimal MB/s, calculated as bytes × 1,000 divided
by elapsed nanoseconds. Older builds mislabeled bytes/ns as MB/s. Check the
units before comparing results. The terminal comparison uses MiB/s.

## Host and GPU timings

For stage attribution, enable `IZAR_PERF=1` and optionally
`IZAR_GPU_PROFILE=1` in a separate diagnostic session. A five-second window
reports recent quantiles from up to 256 samples per stage. The accompanying
`izar perf-total` lines sum **every** sample in that window, including those
overwritten in the quantile ring. Compare the totals for `pty_read` (all PTY
read attempts), `parse` (terminal processing) and `frame_total` (completed
render calls). Per-call medians have different denominators.

`present_call` measures time in the Vulkan presentation call, including any
driver wait. This interval belongs to `frame_total`. GPU spans can overlap it
and are collected after a fence retires. Adding the GPU and host durations
would double-count work. An unchanged image still requires a queue submission
and presentation, but generates no new draw timestamps. The terminal benchmark
clears profiling flags for its regular throughput measurements.

The return of `present_call` does not establish when a frame reached the
monitor. The `window.max_fps` setting limits render calls. Input and PTY
processing continue between frames.

## Redrawing changed rows

The windowed renderer compares resolved GPU cells in each invalidated row
with the cached cells. It records changed rows and also tracks the previous
and current cursor and selection. Each swapchain image accumulates its own
owed bands. The native comparison below replays the same updates with
`IZAR_DAMAGE=0` (full redraw) and with damage tracking, then compares RGB
captures on a dedicated X11 server.

```sh
xvfb-run -a python3 -B tests/x11_damage.py target/release/izar
```

Background rendering selects full-screen shading for dense painted grids and
instanced cell quads for sparse ones. Both paths share one pipeline, avoiding
a separate first-use pipeline compilation when opening a dense TUI. Sparse
palette, selection and inverse/faint colors are resolved in the vertex stage.
Default undecorated cells emit degenerate geometry. Empty and hidden text cells
also emit degenerate geometry instead of rasterizing a placeholder before discard.
A full redraw clears the entire attachment. A partial redraw loads retained
pixels and clears each disjoint band once before blending text.
Compare sparse cursor/selection traffic with dense colored TUI output. Reduced
fragment work can trade against more vertex work. Exact readback tests cover
dense and sparse grids, erasure and custom palettes, including padding and
spacing. Keep software-renderer results separate from physical GPU results.

The surface renderer caches **static background coverage per dirty row**.
Unchanged cursor blinks no longer scan the whole grid to choose the sparse or
dense background pass. Cursor and selection coverage is evaluated separately.
Selections covering more than one quarter of the grid select dense drawing
immediately, while shorter selections inspect only their own cells to avoid
double-counting already painted backgrounds. Font/palette/grid invalidation
resets the cache. An independent full-grid reference is used in randomized
row-update and cursor/selection differential tests. The offscreen renderer
continues to use that reference scan.

## Resize and zoom

Independent lines that fit keep up to eight spare cells each to reuse across
small changes in width. Only rows crossing the screen boundary move between
the screen and history. Wrapped lines are copied in spans ending at source or
destination row boundaries. A double-width pair that would straddle two rows
moves to the next row together. At one column, a replacement glyph keeps
the original hyperlink and underline color.

### Wrapped-history resize methodology

The core benchmark also fills retained history outside the timer, using either
separate 160-column paragraphs or a single continuous paragraph built from
80-character blocks. Each workload ends with CRLF to fix the insertion point.
For 1,000 and 10,000 retained rows, capacity is `history * 2 + 64`. Eight
round trips run from 80x25 through 73x22 and back, asserting unchanged
restored history length. These are host-side core resize timings, not GPU
presentation or input latency measurements.

To measure key delivery through a PTY resize, build the release binary and
run the following on an isolated display with DejaVu Sans Mono installed.

```sh
xvfb-run -a python3 tests/x11_zoom_latency.py target/release/izar
```

This test times the resize notification received by the child process.
Display scanout occurs outside that interval. Exit code 77 indicates a skip.

## Keyboard diagnostics

Debug builds accept `IZAR_DEBUG_KEYBOARD=1` to trace key events, keyboard
maps and reloads. Traces can reveal key identities. Disable tracing before
typing sensitive input and review logs before sharing them. Release builds
omit keyboard traces. Host timing reports work in either build.
