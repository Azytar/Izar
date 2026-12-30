# IZAR Terminal

A GPU-accelerated terminal emulator for Linux. It has its own VT parser, grid,
scrollback, Unicode handling, font shaping and rasterization, glyph atlas, and
a Vulkan renderer.

## Status

**Version 0.2.0 is in development.** This branch includes live configuration
reload, Fontconfig fallback, a higher-contrast dark palette and recovery
from a lost XCB surface. No release date has been set.

See `CHANGELOG.md` for the validated scope and known limitations,
`docs/ARCHITECTURE.md` for how the crates fit together, and
`docs/PERFORMANCE.md` for measured numbers.

## Requirements

- Linux with a Vulkan 1.3 device exposing `dynamicRendering`,
  `synchronization2` and `shaderDemoteToHelperInvocation` (for example Mesa RADV/ANV).
- A monospace font. An explicit file path takes precedence. Family names
  resolve through Fontconfig when available, with a directory search and
  built-in monospace candidates as fallbacks. Emoji, CJK and symbol faces
  load on demand.
- X11 with XKB; development libraries `libxkbcommon`, `libxkbcommon-x11`,
  and `libxcb-xkb` are required to link the keyboard backend.
- Build tools: `cargo` (1.88+), `glslc` for shader compilation.

The terminal advertises `TERM=xterm-256color` with `COLORTERM=truecolor`. No
custom terminfo entry is required: the implemented set (SGR truecolor, SGR
mouse reporting, bracketed paste, alternate screen, DECSCUSR cursor styles)
is covered by `xterm-256color`.

## Build

```sh
cargo build --release
```

The `izar` binary lands at `target/release/izar`. Shaders are compiled at build
time and embedded in the binary; no runtime data files are needed.

## Run

```sh
./target/release/izar
izar --help
izar --version
izar --doctor
```

Configuration is optional. When `~/.config/izar/config.toml` is absent (a `~/.config/aura/config.toml` from before the rename is copied once), the
documented defaults are used and the terminal is fully functional. An example
configuration is provided in `example/config.toml`.

## Configuration

Every section is optional. Unknown keys, invalid types and out-of-range values
are errors. Fonts, colors, padding, cursor behavior, bindings and other runtime
settings reload when the file or an import changes; an invalid edit keeps the
active configuration. Ctrl+Shift+R retries a reload.

Use `izar --print-config` for the documented example, `--config-file PATH` to
select a file, and `--check-config` to validate it without opening X11. The
[configuration guide](docs/CONFIGURATION.md) covers imports, custom bindings,
shell arguments, child environment and reload behavior. `example/config.toml`
lists every setting and its default. OSC 52 reads are never answered.

`font.size` is the configured startup size. `Ctrl+Plus` / `Ctrl+Minus`
change the size during the session (fresh rasterization, rebuilt atlas,
grid and PTY dimensions updated); `Ctrl+0` restores the configured startup
size. Zoom keeps the outer window size fixed and recalculates the visible rows
and columns. The TOML value itself never changes at runtime.

Braille, box drawing and block elements are drawn from cell geometry, so plots
and TUI borders remain aligned across font changes and configured spacing.
Real style faces and complete-grapheme fallback retain the primary grid metrics.
See [Cell graphics and font routing](docs/CELL_GRAPHICS.md) for behavior,
regression coverage and limits.

## Local install

```sh
install -Dm755 target/release/izar /usr/local/bin/izar
install -Dm644 izar.desktop /usr/share/applications/izar.desktop
```

## Key bindings

- `Ctrl+Plus` / `Ctrl+Minus` change the runtime font size by 1.0 px
  (clamped to 6-72 px); `Ctrl+0` restores the configured `font.size`.
- `Ctrl+Shift+C` copy selection, `Ctrl+Shift+V` paste.
- Large copies to other X11 applications use incremental (`INCR`) clipboard
  transfers; copying more than 64 KiB does not silently preserve an older copy.
  The configured `security.max_paste_bytes` still limits pastes **into** Izar,
  independently of how much text Izar can copy **out**.
- `Ctrl+Shift+R` reload configuration; `[keyboard.bindings]` customizes shortcuts.
- Local mouse selection: click and drag, double click for a word, triple
  click for a line; dragging past an edge scrolls the view. Releasing a
  selection publishes it as the X11 PRIMARY selection; `Shift+Insert` or a
  middle click pastes that selection.
- `Shift+PageUp` / `Shift+PageDown` scrollback, `Ctrl+Shift+Home` top,
  `Ctrl+Shift+End` bottom.

Mouse-aware applications can request hover motion, focus changes and pixel
coordinates. Shift gives local selection back to Izar. Enhanced keyboard
sequences are negotiated by the application; ordinary shell input keeps its
legacy encoding. The pointer hides while typing and returns on motion;
`[mouse]` and `[cursor]` customize that behavior and cursor timing.
The mouse pointer follows Xcursor overrides, desktop XSettings and GTK3/GTK4
theme/size defaults, including live desktop updates. The text cursor restores
its focused shape after window-manager keyboard grabs.

## Layout

- `crates/izar-core`: VT parser, terminal state, grid, scrollback, Unicode.
- `crates/izar-pty`: Linux pseudoterminal allocation and child supervision.
- `crates/izar-text`: font discovery, shaping, rasterization, glyph cache,
  and atlas management.
- `crates/izar-render`: terminal cell, glyph, and decoration drawing on top
  of the Vulkan backend.
- `crates/izar-config`: TOML configuration discovery, validation, and
  terminal geometry.
- `crates/izar-app`: window event loop, PTY pump, keyboard and mouse
  translation, clipboard.
- `shaders/`: GLSL 460 sources compiled by `crates/izar-render/build.rs`.

## Testing

The [Rust workflow](.github/workflows/rust.yml) checks formatting, Clippy,
workspace tests, Vulkan readback and the release build. It runs X11 tests
on isolated Xvfb displays. Set `IZAR_TEST_X11=1` only on a dedicated
display to exercise surface recovery in the renderer tests.

```sh
cargo test --locked   # Includes GPU readback assertions
./tests/e2e_shell_smoke.sh target/release/izar
# Dedicated X11 display: checks resize/zoom geometry and pixel round trips.
python3 tests/x11_resize.py target/release/izar
python3 tests/x11_focus.py target/release/izar
python3 tests/x11_typing.py target/release/izar
python3 tests/x11_pointer_settings.py target/release/izar
```

`cargo test` runs the GPU readback suite as part of the normal run. It prints a
skip reason on a machine without a usable Vulkan device rather than being
`#[ignore]`d, because a skipped assertion is how the push-constant layout bug
in [the changelog](CHANGELOG.md) went unnoticed.

`tests/e2e_shell_smoke.sh` drives the real binary on a live X display and
checks the milestone end to end: typed keys reach `/bin/bash`, output comes back
through the parser into the Vulkan framebuffer, and closing the window leaves
no orphaned child. It exits 77 and explains itself when there is no display.

Its input path is `xdotool type`, which synthesizes characters by rebinding
scratch keycodes and restoring them afterwards. That restore can deliver
`MappingNotify` ahead of the synthetic `KeyPress` events, so occasionally the
character bash receives is not the one intended. IZAR's `MappingNotify`
handling was checked separately against a real layout switch (`setxkbmap`
`us`<->`de`, five consecutive sends, all correct), and the script re-sends with
a `Ctrl+C` when a skew is detected.

## Known limitations

- **X11 only.** The window backend is X11; there is no Wayland frontend yet.
  `izar --doctor` reports which displays are visible.
- **Device loss is fatal.** Surface recovery retries once before the next successful presentation.
- **No IME.** Composing text through an input method is not implemented, so
  CJK input relies on the input method's own commit path reaching the X
  keyboard events.
- **No input-to-present latency instrumentation.** Opt-in host stage timings
  do not establish when an image reaches the screen.
- **No subpixel antialiasing.** Hyperlink text has no distinct automatic style.
- **Fontconfig is honoured when libfontconfig is available at runtime.**
  Families, aliases and styles resolve through Fontconfig first; hosts
  without it fall back to the XDG/user and standard system directory walk.
  Font files changed on disk are not watched; reload the config to pick
  up a replaced font file.
- OSC 8 hyperlinks open on Ctrl+click (http/https/mailto only, via
  `xdg-open` with an argv array, never a shell); OSC 52 writes are honoured
  subject to the security policy in the configuration.

## Daily use audit

See [the daily use audit](docs/DAILY_USE_AUDIT.md) for keyboard, ncurses,
rendering and PTY fixes, regression coverage and remaining validation limits.
The X11 regression suite changes the keyboard map; run it on a dedicated
virtual display:

```sh
python3 tests/x11_daily_use.py target/release/izar
```

See [the reproducible test campaign](docs/TEST_CAMPAIGN.md) for seeded
properties, concrete replay, braille enumeration, GPU checks and instrumented
nightly fuzzing, including measured budgets and validation limits.

## Comparative benchmarks

Run the Bash entry point; it detects installed emulators and the font, shows
median bars in the terminal and opens a simple HTML report:

```sh
./tools/benchmark.sh --quick           # functional smoke on its own Xvfb
./tools/benchmark.sh --nvim            # standard campaign + real Neovim fixture
./tools/benchmark.sh --current-session --nvim  # current desktop X11/XWayland
```

Use `--build` if Izar needs compiling, `--no-open` on a headless machine, or
`--report /path/to/previous/run` to display saved results without measuring again.
Results default to `${XDG_STATE_HOME:-~/.local/state}/izar/benchmarks/`, outside
Git checkouts. Python 3.11+, Xvfb, XTest/X11, Fontconfig, xdotool and at least
two installed emulators are required; Neovim is optional. Xvfb is unnecessary
with `--current-session`, which inherits `DISPLAY` and the graphics drivers.
Leave its test windows focused and do not type during the campaign; losing
focus cancels input. It restores the previous focus when possible and never
changes the keyboard map. Native Wayland-only sessions are not supported yet.
Test windows bypass tiling/maximization rules and verify the requested grid
before timed workloads. Failed warmups stop the campaign and print the cause
and log path; `--report DIR` also explains failures from saved runs.
The light report includes labeled bars, visible values and a combined
`overview.svg`; GPU and software runs use the same chart style. Renderer probes
distinguish software, hardware, mixed and unknown inventories without certifying
the device chosen by each emulator.

The [multi-terminal harness](docs/TERMINAL_BENCHMARKS.md) automates controlled
Linux/X11 workloads and generates per-metric tables and charts. It records actual
geometry, versions, hashes, warmups and failed trials. Measurements and generated
reports stay outside Git; Xvfb smoke runs do not establish physical GPU latency.

## Optional diagnostics

Diagnostics are silent by default. `IZAR_DEBUG_KEYBOARD=1` enables map, reload
and key-event traces only in debug builds; release builds omit those traces.
`IZAR_PERF=1` independently enables bounded host timing reports in debug or
release. Both variables accept only `0` (off) or `1` (on), with invalid values
rejected before X11 or PTY startup. Keyboard traces may include key identities;
performance reports include neither keys nor PTY contents.

Performance reports appear about every five seconds while the event loop
acts. Each stage retains its latest 256 samples: `n` counts all interval
samples, `retained` counts stored samples, p50/p95/p99 use nearest rank, and
`max` covers the entire interval. Unreached stages produce no samples.
`render_calls/s` counts calls, not confirmed presented frames. These are host
intervals without extra GPU waits; `present_call` returning does not establish
when the image reached the screen.

## License

Izar is free software: you can redistribute it and/or modify it under the
terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version (`GPL-3.0-or-later`). See `LICENSE` for the full text.
