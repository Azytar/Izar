# Changelog

All notable changes to this project are documented in this file.

This project uses [Semantic Versioning 2.0.0](https://semver.org/): given
`MAJOR.MINOR.PATCH`, `PATCH` covers compatible bug fixes, `MINOR` covers
new backward-compatible functionality, and `MAJOR` covers breaking public
API or behavior changes. While the version is `0.y.z` the project is in
initial development and the public API is not considered stable.

Release rules going forward:

- `0.1.0` is the initial release.
- `0.1.x` receives compatible bug fixes only.
- `0.2.0` includes new features such as live configuration reload.
- `1.0.0` marks a stable public API.

A version represents a release, not a commit; versions are not incremented
per commit.

## [0.2.0] - Unreleased

### Highlights

- The default dark theme improves text and ANSI contrast. Existing colour
  overrides still take precedence.
- Fontconfig lookups preserve collection indices and check glyph coverage
  before allocating fallback slots. Italic requests also find Oblique faces.
- Izar retries discarded frames and can rebuild a lost XCB surface on the
  current device. A second loss before successful presentation, or loss of
  the device itself, stops the renderer.
- Swapchain reuse accounts for colour space, transform, composite alpha and
  the requested image count. A failed rebuild releases partial resources.
- The Rust CI workflow checks the workspace, Vulkan readback with Lavapipe
  and native X11 behaviour on isolated Xvfb displays.

### Renderer API

- Rust callers of `Renderer::new` must now use an unsafe block and keep the
  XCB connection alive until the renderer has been dropped.

### Performance

- Scrolling and TUI refreshes reuse rows whose rendered cells stay identical.
  The renderer uploads changed rows and repaints only the regions each
  swapchain image needs.
- `IZAR_PERF=1` includes PTY read time and totals across each reporting window.
- Mixed Unicode output now reuses UTF-8 validation across lines and writes
  Latin, Greek, Cyrillic and CJK text directly into rows. Scrollback stores
  only occupied grapheme slots, and resizing releases rows as it reflows them.
- Izar scans printable text eight bytes at a time and reads numeric CSI
  parameter lists in one pass. It batches kana and Hangul syllables, reuses
  grapheme storage while scrolling and loads fallback fonts on demand.
- Window resizing reuses buffers for small width changes and copies wrapped
  lines in spans. Multi-line insertions and deletions rotate the region once.

- Opt-in GPU timestamp instrumentation (`IZAR_GPU_PROFILE=1`) reports
  non-blocking frame, render-pass and atlas-transfer spans through
  `IZAR_PERF`. The query pool honours `timestampValidBits` wraparound, never
  waits for results, and is disabled by default.
- The offscreen renderer gained a damage-target prototype: a scissored clear
  plus partial redraw that is pixel-identical to a full redraw, with a GPU
  autopsy example measuring the cost curve. On the reference Vega 3 a
  one-cell update costs 87 us against 929 us for a full 1080p glyph grid.
  See `reports/OPERATION_IZAR_LUMEN_REPORT.md`.

- Swapchain acquire and the frame-fence wait no longer block the reactor: they
  use a zero timeout and a deferred frame is retried on a bounded timer, so
  X11 and the PTY keep draining while the presentation engine holds every
  image. On the reference Vega 3, FIFO `acquire` p50 fell from 15.6 ms to
  0.024 ms and a 20 MB PTY flood from 4.62 s to 0.363 s (matching MAILBOX).
  See `reports/OPERATION_IZAR_PHOTON_REPORT.md`.
- Frame pacing no longer adds a fixed 1 ms coalescing floor; an idle request
  renders on the next pass and the `max_fps` ceiling only defers frames while a
  burst is already being served.
- The swapchain can use `MAILBOX` presentation (`window.present_mode`, default
  `mailbox`). Acquiring an image no longer blocks the event loop on the display
  refresh: measured on the reference Vega 3, `vkAcquireNextImageKHR` fell from
  15.6 ms to 0.03 ms p50 and key-to-present latency from 16.6 ms to 3.4 ms p50.
  A 20 MB PTY flood completed in 0.68 s instead of 4.62 s. `fifo` remains
  selectable as the vsynced reference and is the automatic fallback when the
  surface does not advertise the requested mode.
- The cursor blink timer is armed only when a focused window shows a blinking,
  visible cursor, and the one-second configuration poll was replaced by an
  inotify-driven reactor (with a timer fallback when inotify is unavailable).
  An idle terminal with blink disabled now records zero wakeups over ten
  seconds; with blink enabled it wakes only for the two justified blink phases.
- PTY control sequences that only change future text attributes, update the
  window title or query the terminal no longer schedule a GPU frame.
- Cursor blink ticks redraw the window only when they change the visible cursor.

- Glyph atlas uploads reuse one staging buffer, command buffer and fence per
  renderer and wait on that fence instead of idling the whole queue. Glyph
  metadata uploads copy only the changed index range.
- Scrolled rows are blanked once with the current rendition, partial scroll
  regions rotate physical rows instead of swapping them one at a time, and
  printable spans are decoded and written in one pass.
- Glyph lookup avoids face resolution after a direct-map collision and reuses
  clustered glyphs from a bounded memo without rebuilding owned keys.
- The event loop caches X11 title atoms and host properties, takes one clock
  snapshot per pass, and computes mouse mode and cell metrics once per event.

- Surface rendering caches static background coverage by dirty row. Cursor
  blinks and small selection-only updates no longer classify every unchanged
  cell; the sparse/dense choice retains full-scan differential tests and a
  separate CPU microbenchmark. See
  [terminal implementation references](docs/TERMINAL_REFERENCES.md) for the
  cross-terminal research and native Wayland integration constraints.

### Changed

- The dark theme now uses `#eef1f8` text on `#161921` charcoal. ANSI blue
  (`#7aa8ff`) has 7.42:1 contrast against that background. All ANSI colours
  except black reach at least 7:1. Explicit colour overrides still take
  precedence, and the light theme is unchanged.
- The project was renamed from Aura to Izar. The six crates moved from
  `aura-*` to `izar-*` (`izar-app`, `izar-config`, `izar-core`, `izar-pty`,
  `izar-render`, `izar-text`), the desktop entry is now `izar.desktop`, and
  the benchmark harness terminal kind is `izar`. Runtime environment
  variables use the `IZAR_*` prefix; the pre-rename `AURA_*` spellings of
  `IZAR_PERF`, `IZAR_GPU_PROFILE`, `IZAR_DEBUG_KEYBOARD`,
  `IZAR_PERF_SAMPLES` and `IZAR_DAMAGE` are still honoured. An existing
  `~/.config/aura/config.toml` continues to be migrated once to
  `~/.config/izar/config.toml`.
- The license changed from `GPL-3.0-only` to `GPL-3.0-or-later` (GNU GPL
  version 3 or any later version), matching the FSF's recommended notice.
  The license text itself is unchanged: GPL version 3 (29 June 2007) is
  still the latest version published by the FSF.

### Added

- Fontconfig, loaded at runtime, now resolves font families and styles
  (aliases and user rules honoured) before the built-in directory walk,
  and supplies on-demand fallback faces by charset for scripts the
  built-in candidates do not cover. Explicit font paths must now exist
  instead of silently substituting an unrelated face, and a proportional
  family named in config falls back to a monospace default instead of
  failing startup.
- Benchmark launcher `--current-session` reuses the desktop X11/XWayland display
  and driver environment, with focus-checked input and best-effort focus restore.
  Reports record GL renderer/Vulkan device inventories and use light median
  bars with visible values and an exportable overview for both software and
  existing-session runs. Physical GPU selection and scanout remain unverified.
- `tools/benchmark.sh` detects installed terminals and fonts, validates runtime
  requirements, runs isolated comparisons and displays median bars in the
  console and a simple browser report. Optional real-Neovim editing/navigation
  checks, saved-run reports and all measurements remain outside Git checkouts.
- An independent multi-terminal benchmark harness runs controlled Linux/X11
  workloads, retains provenance and failures, and produces private per-metric
  tables and charts. Harness unit/failure tests run in CI; timing campaigns
  and their artifacts remain outside GitHub.
- Benchmark input reports distinguish continuous keys from keys injected after
  a 50 ms pause following the previous observed witness; old runs keep this
  additional metric missing. `--payload-mib` sets a recorded, bounded output
  budget for longer throughput trials without changing input or resize settings.

### Fixed

- DECSC/DECRC now also save and restore the character set, origin mode and
  autowrap, bracketed paste strips ESC bytes so a clipboard payload cannot
  terminate the bracket early, BEL no longer detaches a combining mark from
  its base, mode 47 preserves alternate-screen content (1047 clears it),
  a delayed wrap on the alternate screen survives resizing, backwards
  word/line selection covers both whole words, and a rejected OSC 8 URI
  ends the current link instead of extending the previous one (ids are now
  pruned when the 4096 cap is reached and on RIS).
- An escape sequence with a third intermediate byte is now dropped whole
  instead of leaking its final byte as printable text, and a child
  process exiting while a descendant keeps the PTY slave open now wakes
  the event loop (SIGCHLD via the signalfd) instead of leaving the window
  open until the next unrelated event.
- OSC 8 hyperlinks are no longer inert: Ctrl+click opens http, https and
  mailto targets through `xdg-open` (argv execution, no shell; other
  schemes are refused), consuming the whole click gesture.
- Changing `window.present_mode` in a live config reload now recreates the
  swapchain immediately instead of applying the mode only after an
  unrelated resize or surface loss.
- A cursor blink or a deferred frame could lose pending row changes. Izar
  now retains those updates and merges overlapping redraws so glyph edges
  are blended only once.
- Performance logs time presentation of unchanged images and consume each
  completed GPU timestamp sample once.
- Vulkan presentation now uses a separate X11 connection to prevent delayed
  keyboard input after pauses. Typing with a hidden cursor leaves its timer
  disarmed, and invisible cursor movement no longer requests a frame.
- Resizing to one column keeps a wide character’s hyperlink on its replacement glyph.
- Scrolling back keeps the same lines in view as full history rolls over or
  the history limit shrinks. Looking up lines above the viewport no longer
  underflows in debug builds.
- The internal control benchmark now reports decimal MB/s correctly.
- Vulkan synchronization validation found two latent defects: the text shader's
  `DemoteToHelperInvocation` capability was used without enabling the matching
  device feature, and the acquired-image layout transition did not depend on
  the `COLOR_ATTACHMENT_OUTPUT` stage where the acquire semaphore is waited.
  Both are corrected; validation now reports zero errors.
- Dense background shading uses integer cell indices, and curly, dotted and
  dashed underlines use integer pixel phases. Float division and `mod` could
  round across a cell boundary on some drivers, painting the neighbouring cell
  or dropping an underline row. A dense/sparse differential test covers odd
  cell extents on both software and hardware Vulkan devices.
- Font-dependent tests now verify their fixtures and skip explicitly when a
  required style face or color emoji font is absent, instead of panicking or
  asserting on an unrelated fallback font.
- Copying a selection larger than 64 KiB no longer silently leaves the previous
  X11 clipboard value intact. Ordinary CLIPBOARD and PRIMARY selections use
  ICCCM `INCR` transfers in bounded chunks when needed, with independent
  snapshots for concurrent requestors. The existing OSC 52 write cap and
  configured incoming-paste limit are unchanged.
- Background rendering keeps full-screen shading for dense grids and resolves
  sparse backgrounds per cell, skipping pixels covered by the attachment clear.
  Cursors and selections retain full-frame clearing, exact decoration pixel
  positions and custom palettes.
  Empty and hidden glyphs also avoid rasterization before fragment discard.
- Typing avoids repainting an already visible cursor before the child's
  response. Clearing a selection, returning from history and restarting a
  hidden cursor blink phase still repaint without requiring child echo.
- UTF-8 row writes batch ASCII bases with one U+0300–U+036F combining mark,
  preserving scalar fallback for additional marks, complex clusters and
  row boundaries, including links, decorations and repeated characters.
- Real X11 focus moves during keyboard grabs restore the filled text cursor
  and application focus reports. Temporary grabs and focus moves to a child
  window do not change the terminal's logical focus.
- Pointer defaults fall back to desktop XSettings and GTK3/GTK4 cursor theme
  and size, while explicit Xcursor environment/resources keep precedence.
  Desktop updates reload the pointers without frame/key sampling or a new
  timer; settings-manager replacement or exit does not close the terminal.
- Desktop benchmark windows are withdrawn from tiling/maximization policy
  before pinning the requested grid. Initial PTY sizes and fractional pixel
  tails no longer cause premature rejection; exact PTY/client geometry and
  fresh Neovim resize events remain required. Failures print their stage,
  cause and log path, and failed warmups stop subsequent measurement rounds.
- Printable UTF-8 spans batch independent ASCII and Han ideographs within a
  row. Combining/contextual scalars, insert mode, graphics sets and wraps retain
  scalar handling; wide pairs, hyperlinks and underline colors stay consistent.
- Overwritten wide edges use direct partner checks without temporary iteration.
  Constant hyperlink and underline-color ranges reuse occupied prefixes and
  reserve missing slots together, preserving canonical empty storage.
- Host query properties refresh once per bounded PTY drain instead of once per
  read, preserving replies across resets, configuration reloads and resize.

- Repeated scalar glyphs use a bounded front cache before font-face resolution.
  Font, style, fallback and atlas changes invalidate it with the main glyph cache.
- Shift-started local selections keep drag ownership through button release,
  including edge autoscroll over applications with mouse tracking enabled.

- Mouse pointers load the session's Xcursor theme and size instead of using
  fixed white core cursors. Missing or malformed themes retain a visible fallback.
- Selection drags scroll retained history from inside the top and bottom text
  edges, including zero-padding windows at screen boundaries. Wheel releases
  no longer end a drag while the selecting button remains held.
- CSI digit runs avoid repeated byte dispatch while preserving parameter
  saturation, sequence limits and fragmented input. Parser string storage is
  allocated only when needed; printed cells avoid redundant cursor-row updates.

- Uniform default backgrounds without visible decorations, a cursor or a
  selection use the attachment clear directly, avoiding a redundant draw while
  preserving colored-to-default transitions and pixel output.

- Repeated shaped-cluster lookups reuse one bounded entry without temporary
  string keys. Size, style and context checks and atlas/face invalidation preserve
  the normal lookup and rasterization results.

- Repeated cell access avoids division while preserving circular row order.

- Benchmark startup distinguishes PTY readiness from an observed pixel witness
  and begins idle sampling after that witness. Resource scopes and exact core
  payload sizes are explicit; warm font-cache timings retain nanosecond precision
  and opaque inputs to prevent optimized-away lookups.

- Output bursts coalesce repaints while X11 and PTY input remain active.
  `window.max_fps` controls the render-call ceiling (default 120) and supports
  live reload; synchronized-output waits suspend frame wakeups.
- Startup waits until PTY and renderer resources exist before mapping, then
  draws the first content batch instead of an extra empty frame.

- Printable ASCII writes update row spans without repeating cell and metadata
  cleanup for each byte. UTF-8 runs preserve scalar parser events and fragmented
  input behavior; combining extensions retain existing cell metadata.
- Full-screen recording scroll transfers rows into bounded history and reuses
  evicted buffers, preserving content, viewport anchors and history limits.

- Mouse coordinates stay within the terminal grid during out-of-window drags;
  synchronized-output deadlines round up to avoid a sub-millisecond busy loop.

- Font family discovery includes XDG and legacy user font directories before
  system directories, so configured user-installed faces are actually found.

- Faint and hidden text, styled underlines (single, double, curly, dotted and
  dashed), underline colors and colon-form SGR colors render consistently.
  Sparse underline metadata follows graphemes, wide pairs, shifts and reflow
  without allocating full-width tables for ordinary text.

- Configured cursor colors now reach every cursor shape. Focus loss shows a
  steady hollow cursor; focus and typing restart the configured blink interval.

- Configuration now supports validated imports, atomic live reload, custom
  bindings, shell arguments and child environment. Cursor timing, pointer
  policy and window identity have effective settings; standalone validation
  and a complete editable example expose errors before opening a window.

- Negotiated Kitty keyboard flags and modifyOtherKeys distinguish modified
  Enter and other shortcuts while preserving legacy text and Shift-only
  punctuation. Keyboard stacks are bounded and isolated per screen; repeat
  and release reports do not leak locally consumed shortcuts.

- Synchronized output batches (2026) defer presentation with a bounded host
  recovery timeout. Color, geometry, mode and terminal queries receive ordered
  replies; unknown modes and termcap names report unsupported capabilities.

- Mouse-aware applications receive button-free motion (1003), focus events
  (1004), SGR pixel coordinates (1016) and normal press-mode releases. Shift
  retains local selection. The X11 pointer changes with application mouse
  tracking, hides while typing and returns on motion.

- Unicode sextant blocks (U+1FB00–U+1FB3B), used by terminal logos such
  as Kilo Code, now fill their cell thirds directly instead of depending on
  font fallback. Adjacent filled thirds have no fractional-pixel seams.

- Keyboard traces are opt-in and compiled only in debug builds. Host timing
  reports are independently opt-in, retain bounded stage samples and omit
  stages not reached; ordinary rendering no longer samples frame clocks.
- Native rendering comparisons wait for presented witness pixels and actual
  PTY zoom/reset geometry rather than treating OSC titles as frame completion.

- Reflow walks borrowed cells one logical line at a time, reusing only row
  lengths as scratch storage even for a single very long wrapped paragraph.
  Unicode graphemes, wide links, blank lines and viewport/cursor mapping
  retain the previous resize behavior.

- Empty row metadata no longer reserves full-width grapheme/link tables.
  Cell shifts move owned graphemes, and fitting independent rows retain
  their cell buffers when only the terminal height changes.

- X11 window resizing preserves the previous frame in the overlapping area
  until Vulkan presents the replacement. Newly exposed strips use the
  configured background instead of flashing black.
- Resize and font zoom avoid deep copies of scrollback during reflow. Width
  changes reuse independent rows that still fit, preserving their graphemes,
  hyperlinks and viewport without rebuilding the complete history.
- Fonts missing common Return arrows such as `↵` can use an available
  DejaVu symbol fallback instead of displaying the primary missing-glyph box.
  Enter/Return marks and emoji presentation now have explicit pixel coverage.

- Combining marks arriving after a main-screen resize stay attached to the
  reflowed base cell instead of using its old coordinates.
- Insert-mode cell shifts retain hyperlink ownership on valid wide-cell
  continuation halves.
- Add bounded, seeded terminal/text properties, concrete failure replay,
  braille enumeration and independent GPU/native rendering checks, with a
  reproducible campaign report in `docs/TEST_CAMPAIGN.md`.

- Runtime font zoom keeps the window extent fixed, recalculates the grid and
  PTY dimensions, and rebuilds the font atlas once per input batch. Resize
  bursts reconcile the final geometry rather than every queued intermediate.
- X11 base/minimum size hints account for padding on both sides.
- Main-screen resize preserves the insertion point of full lines, avoids
  scrolling away prompts when unused rows shrink, retains the logical
  scrollback viewport anchor, and omits structural padding before wrapped
  wide glyphs. Alternate-screen content keeps its coordinates without reflow;
  leaving it restores the reflowed main-screen cursor.
- Integer font sizes are honoured. Unknown configuration keys, invalid types,
  unreadable files and out-of-range integers now produce startup errors rather
  than silently falling back to defaults or wrapping into valid values.
- `security.max_paste_bytes` is applied to incoming X11 pastes, including
  limits above the old fixed 64 KiB cap. Oversized pastes are rejected whole
  and their temporary properties are discarded. The upper bound leaves room
  for bracketed-paste markers in the input queue.
- The example configuration uses the portable default monospace family and
  keeps font offset/spacing options in the correct TOML section.

- Aborted compose sequences no longer swallow the cancelling key. A dead
  key followed by a character with no composed form (for example
  dead-acute then `c`) previously returned no input at all, losing a
  keystroke on every aborted sequence, including during password entry.
  The cancelling key is now encoded like any other key.
- C1 single-byte controls `IND` (0x84), `NEL` (0x85) and `HTS` (0x88) are
  now honoured exactly like their `ESC D`, `ESC E` and `ESC H` spellings
  instead of being silently dropped.
- Scrollback shortcuts (`Shift+PgUp`/`Shift+PgDn`,
  `Ctrl+Shift+Home`/`Ctrl+Shift+End`) no longer swallow keys on the
  alternate screen. They now reach the fullscreen application as modified
  navigation keys; previously `vim`, `less` and similar programs never
  received them.
- Mouse drags no longer extend the local selection while mouse tracking
  is active. Press-mode tracking used to highlight locally at the same
  time as the application received the press, naming different lines.
- PTY writes yield after a bounded number of attempts, including repeated
  interruptions and tiny partial writes, so pending input cannot starve X11.
  `WouldBlock` retains the unwritten suffix for the next writable wake;
  `WriteZero` and `BrokenPipe` propagate as errors without retry loops or
  removing unaccepted bytes. A zero write is no longer mistaken for
  transient backpressure.
- Interrupted PTY reads are retried instead of aborting the event loop.
- A cancelling dead key can begin a fresh Compose sequence; for example,
  dead-acute then dead-grave then `a` now produces `à` with the matching
  Compose rules instead of dropping the second accent.
- C1 `RI` (0x8d) now scrolls like `ESC M`. C1 controls and sequence
  introducers interrupt unfinished ESC/CSI sequences instead of being lost.
  UTF-8 continuation bytes and control-string payloads keep their lexical
  interpretation.
- A wide glyph ending at the right margin leaves the cursor on the final
  occupied column. Cursor reports and backspace now agree with the cell
  pair, including when replacing it with narrow text.
- Leaving the alternate screen clears its selection instead of highlighting
  unrelated main-screen text. Stale local drags and autoscroll stop when
  screen changes or mouse tracking invalidate their selection.
- A hard reset returns the viewport to the cleared live screen instead of
  continuing to display old scrollback.

### Added

- Workspace restructured into the AURA crate layout: `crates/aura-core`,
  `crates/aura-pty`, `crates/aura-text`, `crates/aura-render`,
  `crates/aura-config`, and `crates/aura-app`, with shaders under `shaders/`
  and the binary renamed to `aura`.
- `aura-pty` as an independent crate: the only place that calls `openpty`,
  `setsid`, `TIOCSCTTY`, and `TIOCSWINSZ`. `aura-core` no longer owns any
  file-descriptor logic, so terminal state has no OS dependencies left.
- `aura-config` as an independent crate: TOML discovery under
  `~/.config/aura/config.toml`, validation, and terminal geometry.

### Fixed

- Background push-constant layout drift: `background.frag` declared its
  push-constant block without `offset_x`/`offset_y`, so every field after
  `ascent` was read two `u32` slots earlier than the Rust `PushGrid` and the
  vertex stages wrote it. The fragment stage read `cursor_visible` from
  `offset_y` (always 0, so the cursor cell was never inverted), and treated
  the real cursor index as `selection_start`. Any cursor in cell 0 or 1
  painted that cell with the selection background colour, and the block
  cursor never appeared over blank cells.
- The offscreen GPU readback suite is no longer `#[ignore]`d. It now prints a
  skip reason when no Vulkan device is reachable, so `cargo test` really runs
  those assertions on capable hosts instead of silently hiding them.

### Added

- Colour theming: `colors.theme` selects a complete `dark` or `light`
  palette, or `custom` to build one from overrides. `foreground`,
  `background`, `cursor`, `selection`, and a 16-entry ANSI `palette` are
  accepted; colours may be `#rrggbb`, `rrggbb`, `0xrrggbb`, `#rgb`, or an
  integer. The palette is passed to the renderer instead of being hardcoded,
  so a theme takes effect without re-rasterizing anything.
- `cursor.style` and `cursor.blink` seed the terminal's cursor before any
  application overrides them with DECSCUSR.
- `scrollback.lines` configures how much history is retained, trimming any
  existing history immediately when the limit drops.
- `security.osc52` chooses between honouring OSC 52 writes (`write-only`,
  the default) and ignoring OSC 52 entirely (`disabled`); plus
  `security.max_paste_bytes`, which bounds a single paste before it is
  forwarded to the child.
- Every configuration section is now optional. `[font]` used to be
  mandatory, so a configuration that only set colours or the window failed
  to parse and silently lost all of its other settings.
- `Terminal::set_modes` and `Terminal::set_scrollback_limit` on the core, so
  configuration can seed terminal state without reaching into private fields.
- Selection details: a double or triple click followed by a drag keeps
  extending by whole words or lines, dragging past an edge scrolls the
  view on a repeating tick while the pointer stays outside (faster the
  further out it is), releasing the button publishes the selection as the
  X11 PRIMARY selection, and `Shift+Insert` or a middle click pastes it
  back. A keystroke clears the local selection instead of leaving a stale
  highlight.

### Fixed

- The selection highlight rendered brown instead of blue. `0x00406090` was
  written into the shader as if it were already in the shader's packed BGR
  channel order, so it came out as rgb(144,96,64). The selection colour now
  travels with the palette as a push constant and is packed on the CPU, like
  every other colour.
- The offscreen renderer ignored the terminal's selection entirely (it
  always passed `u32::MAX`), so the swapchain path's selection behaviour was
  never exercised by tests. The offscreen target now mirrors it.
- Selections were anchored to viewport rows, so scrolling after selecting
  made the highlight and the copied text name different lines. Selections
  now carry absolute buffer line numbers: they follow their content while
  the viewport scrolls, clamp when history is trimmed, and are dropped on
  reflow because a resize renumbers lines.

### Changed

- Configuration moved from `~/.config/aterm/aterm.toml` to
  `~/.config/aura/config.toml`; the example file is `examples/aura.toml`.

## [0.1.0] - 2026-10-06

Initial technical release: a GPU terminal emulator with its own VT stack,
Vulkan 1.3 renderer, and X11 frontend, validated as described below.

### Configuration and fonts

- Typed TOML configuration loaded once at startup from `~/.config/aura/config.toml`.
- Configurable font family and size with validation (6-72 px).
- Runtime font zoom: `Ctrl+Plus` / `Ctrl+Minus` adjust the live size by
  1.0 px (clamped to 6-72 px) with fresh rasterization, atlas rebuild, and
  window/PTY geometry updates; `Ctrl+0` restores the configured startup
  size. The TOML file remains startup-only and is never hot-reloaded.
- Centralized font-size limits shared by config validation and runtime
  clamping, plus a single-source `FontGeometry` for window, grid, PTY, and
  renderer dimensions.
- Size-aware glyph cache key so each font size rasterizes independently.
- Atlas invalidation on font geometry changes, preventing stale CPU/GPU metadata.
- Configurable terminal columns, lines, and padding.
- Fallback family names loaded on demand when the primary face lacks a glyph.
- Per-style face overrides parsed from config (bold, italic, bold-italic).
- Benchmarks for font metrics and glyph cache behavior across sizes.

### Added

- PTY integration with shell spawning and window-size propagation.
- Own VT parser (UTF-8, CSI, OSC, DCS) with bounded intermediate state.
- Terminal grid with scrollback, reflow on resize, wide cells, graphemes,
  and combining marks.
- Unicode shaping with script context and per-glyph rasterization.
- Font fallback faces loaded on demand (CJK, emoji, symbols) and separate
  monochrome (R8) and color (RGBA8) glyph atlases.
- Vulkan 1.3 renderer: swapchain presentation for X11 plus a deterministic
  offscreen readback target used by the test suite.
- X11 frontend: window, title, keyboard translation with keymap refresh,
  mouse reporting (1000/1002/1006, SGR encoding), local selection
  (click, double-click word, triple-click line, drag), clipboard
  copy/paste, and bracketed paste markers.
- OSC 0/2 window titles, OSC 8 hyperlinks, OSC 52 clipboard writes, OSC 133
  shell markers.
- Underline, strikethrough, inverse, and block/bar/underline cursor
  rendering driven by terminal state (including DECSCUSR styles).
- Minimal CLI: `--help`, `--version`.
- Benchmarks for parser, grid, scroll, reflow, glyph cache, shaping, and
  rasterization workloads; VT parser fuzz corpus and target.

### Fixed

- Glyph metadata table truncation on cache hits, which left later cells
  without sampled pixels.
- Extended SGR color parameters leaking the trailing component into the
  rendition (for example `38;2;r;g;0` resetting all attributes).
- Missing color-bitmap font source, which left color emoji unrasterized.
- X11 keyboard mapping going stale after layout switches; the mapping is
  now refetched on `MappingNotify`.

### Security

- Terminal input is treated as untrusted: OSC/DCS strings are length
  bounded, CSI parameters are fixed-count with saturating arithmetic,
  clipboard payloads are size bounded in both directions, hyperlink and
  shell-marker state is capacity bounded, and glyph atlas uploads are
  dimension and bounds validated before reaching the GPU.

### Known limitations at 0.1.0

- Coverage-guided fuzzing is not available in this environment (stable
  toolchain only); plain libFuzzer mutation runs pass without crashes.
- Underline and strikethrough render as solid bars; hyperlink text has no
  distinct style yet.
- Forced window-manager tiling sizes and live keyboard-layout switching
  depend on the running session and are not asserted by automated tests.
