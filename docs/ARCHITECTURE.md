# Architecture

IZAR runs one terminal per X11 window. A single application thread reads
the child's PTY, processes terminal input and schedules Vulkan frames.

## Workspace dependencies

Each arrow points to a direct dependency in the crate's `[dependencies]`
table. Test and benchmark dependencies are excluded.

```mermaid
flowchart TD
    app[izar-app] --> pty[izar-pty]
    app --> core[izar-core]
    app --> render[izar-render]
    app --> config[izar-config]
    app --> text[izar-text]
    render --> core
    render --> config
    render --> text
    config --> text
```

The application connects the PTY to the parser. The parser can therefore
run in a unit test without opening a file, allocating a PTY or creating a
Vulkan device. Run `cargo tree --workspace --edges normal --depth 1` to
inspect the dependencies, including external libraries.

## Crates

### `izar-core`

The core separates VT processing into three responsibilities.

- `parser` — an incremental VT/ANSI state machine. It owns no terminal and no
  I/O: `feed(bytes, emit)` accepts any chunking and produces the same event
  stream, which the fuzz target asserts directly. Sequence lengths are bounded
  (128 bytes per CSI, 4 KiB per string) and a malformed sequence is dropped,
  never allowed to stall the parser.
- `grid` — cells, wide-cell pairs, graphemes, hyperlinks, scrollback, dirty
  rows. Rows are stored in a ring, so scrolling rotates an index instead of
  copying rows. Resize reflows logical lines (a row knows whether it continues
  the previous one) and re-derives the cursor position from the reflow.
  The private `grapheme_map` module indexes occupied columns with bit masks
  and prefix counts. The `grapheme` module stores short clusters inline.
- `terminal` — cursor, modes, SGR, DEC private modes, OSC, selection. The
  grid holds rows; the terminal holds semantics.

`Terminal::process(&[u8]) -> Vec<u8>` is the whole input contract: bytes in,
replies out (for `DSR`-style queries). It never spawns anything and never
executes anything the child sends.

### `izar-pty`

Linux pseudoterminal ownership. The only place `openpty`, `setsid`,
`TIOCSCTTY`, and `TIOCSWINSZ` are called.

- The child becomes a session leader with the slave as its controlling
  terminal, so job control, `stty`, and window-size queries work.
- `pre_exec` runs only async-signal-safe syscalls before `exec`.
- The master is nonblocking and close-on-exec.
- `Drop` and `close` both reap the child: closing the master hangs the session
  up, and if the child is still alive its whole process group is killed. This
  is what keeps a closed window from leaving an orphaned shell.

### `izar-text`

Font discovery, shaping, rasterization, and the glyph atlas. Built on `rustybuzz`
for shaping and `swash` for rasterization.

- The glyph cache is keyed on face, size, glyph identity, bold, and italic, so
  each size rasterizes independently and a runtime font change cannot reuse a
  stale raster.
- The atlas is shelf-packed on the CPU: glyph bitmaps are uploaded to a Vulkan
  image by the renderer, but the packing decision and the atlas contents live
  here.
- Monochrome (R8) and colour (RGBA8, emoji) bitmaps use two atlases because
  they need different image formats.
- Fallback faces load on the first primary miss, so a plain session never pays
  for CJK or emoji.

### `izar-render`

Terminal drawing on top of Vulkan. It owns no window-system types beyond a raw
connection used to create a surface.

- Dense backgrounds use a fullscreen triangle. Sparse backgrounds use
  instanced quads. The text pass renders glyphs and cell graphics. See
  [row invalidation and redraws](PERFORMANCE.md#redrawing-changed-rows).
- Cell state reaches the GPU as an SSBO of `GpuCell`; glyph rectangles are a
  second SSBO. Push constants carry the grid geometry.
- The device must support Vulkan 1.3, dynamic rendering, synchronization2
  and shader demotion to a helper invocation.
- Frames are bounded at two in flight, each with its own command pool, fence,
  and mapped buffers.
- The offscreen renderer shares the shaders and renders to a readable image.
  [GPU tests](../crates/izar-render/tests) inspect the resulting pixels.
  Surface recovery and presentation require a separate X11 test.

### `izar-config`

TOML discovery, validation, and geometry.

- Every section is optional. A configuration that only sets colours, or only
  the window, loads with everything else at its defaults. A missing file yields
  the defaults, with no warning, because IZAR is fully usable with no file.
- `FontGeometry` is the single source of truth for window pixels, grid size,
  PTY winsize, and renderer size. This keeps the grid and PTY in sync during zoom.
- `Palette` is data only. It does not know about Vulkan, so the renderer keeps
  full control of its own texture encoding.

### `izar-app`

The binary owns the X11 connections, the epoll loop, the PTY pump, keyboard
and mouse translation, and the clipboard.

## Event loop

The application registers the following sources with one epoll instance.

| Token | Source | Effect |
| --- | --- | --- |
| 1 | X11 event connection | Key, button, motion, configure, expose, selection and client events |
| 2 | PTY master | Drain a bounded batch of output and flush pending input |
| 3 | Cursor timer | Change the blink phase while the cursor can animate |
| 4 | Signal descriptor | Reap an exited child on SIGCHLD or stop on SIGINT, SIGTERM or SIGHUP |
| 5 | Selection timer | Continue scrolling during a drag |
| 6 or 7 | Polling timer or inotify | Check configuration and pointer settings |

Vulkan presentation uses a separate XCB connection for the same window.
Driver reads on the event connection could move keyboard events into XCB's
queue after the application checked it, leaving epoll asleep on an empty
socket. Both connections outlive the renderer.

PTY output schedules a frame when the active grid has pending damage. A title
change updates X11 properties independently. Moving a hidden cursor updates
its position for terminal queries without scheduling a frame. Resizing, Expose,
selection and font changes, and visible cursor blink transitions request a
frame. The loop checks frame deadlines after waking and servicing events.

A dirty terminal row requests conversion to GPU cells. Only a change in the
resolved glyph, colors or flags requires another row upload. Cursor and
selection updates independently invalidate the rows they leave and enter.
Pending damage survives a deferred acquire. Each swapchain image tracks
which rows it needs since its last presentation. Changes to the grid layout,
palette or glyph atlas can force a complete repaint.

The PTY, terminal and renderer exist before the window is mapped. The first
Expose or PTY batch can then draw the initial frame.

## Threading

One application thread runs the event loop, parser and renderer. The Vulkan
driver may manage its own threads.

## Invariants worth preserving

1. `izar-core` has no `libc`, no file I/O, and no GPU dependency.
2. A chunk boundary never changes the event stream the parser produces. The
   fuzz target asserts this over random input.
3. A wide cell's two halves are created and cleared together; no operation can
   leave a spacer without its leading cell.
4. Colour words stored in cells stay opaque: the grid never learns what a
   font or a GPU glyph is.
5. The scalar values in a cell come from the PTY, not from IZAR, and are never
   interpreted as a command.
6. Every `unsafe` block carries a `SAFETY` comment, and
   `unsafe_op_in_unsafe_fn` is denied workspace-wide.
7. The renderer's push-constant block is declared identically in every
   shader stage that uses it and mirrored by a `size_of`/`offset_of` test in
   Rust. Layout drift between stages has already caused one bug; do not let
   it happen again.
