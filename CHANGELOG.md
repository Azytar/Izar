# Changelog

IZAR follows [Semantic Versioning](https://semver.org/). The public Rust API
may change before 1.0. The 0.1.x line is reserved for compatible bug fixes.

## [Unreleased]

### Added

- X11 pastes now accept incremental transfers from other applications.
  IZAR waits for the complete selection and discards transfers that exceed
  the configured paste limit or stall for 60 seconds.

### Changed

- The window renderer reuses row storage and shares conversion work for
  repeated ASCII cells with identical styling during each frame.
- Moving a window at the same size avoids redundant Vulkan surface queries.

### Fixed

- IZAR no longer spins while a running child has temporarily closed all
  terminal streams. Output resumes when the child reopens its terminal.
- Pasting a selection copied in the same window works above 32 KiB up to
  the configured paste limit, including when bracketed paste is enabled.

## [0.2.0] - 2026-12-30

### Upgrading

- The executable is now `izar`, the desktop entry is `izar.desktop` and the
  workspace crates use the `izar-` prefix. Update launchers and scripts that
  still use the old Aura names.
- IZAR reads `$XDG_CONFIG_HOME/izar/config.toml` or `~/.config/izar/config.toml`.
  If the new file is absent, IZAR tries to copy a valid Aura configuration
  from the same configuration root. Check relative imports after migration.
- Diagnostic environment variables now use the `IZAR_` prefix. The legacy
  `AURA_` names remain available for compatibility.
- The license changed from GPL-3.0-only to GPL-3.0-or-later.
- Rust callers of `Renderer::new` must use an unsafe block and keep the XCB
  connection alive until the renderer has been dropped.

### Added

- IZAR now ships a scalable launcher icon. X11 windows also provide the
  icon to taskbars and window switchers when launched from a shell.
- [Configuration](docs/CONFIGURATION.md) supports imports, live reload,
  keyboard bindings, shell arguments and a child environment. Invalid edits
  leave the running configuration intact. Use Ctrl+Shift+R to retry.
- Fontconfig resolves aliases, styles and missing characters on demand.
  Native italic and oblique faces retain the primary font's grid dimensions.
- Ctrl+click opens OSC 8 links for HTTP, HTTPS and mailto through `xdg-open`.
  Clipboard writes over OSC 52 can be disabled. Clipboard reads are ignored.
- Applications can request enhanced keyboard events, pixel mouse coordinates,
  focus changes and synchronized output.
- Cell-based rendering keeps Braille, box drawing, blocks and sextants aligned
  when the font or spacing changes.
- The CLI can print or validate a configuration and report display, font and
  Vulkan information with `--doctor`.

### Changed

- The dark theme uses `#eef1f8` text on `#161921`. ANSI blue is `#7aa8ff`
  with a contrast ratio of 7.42:1 against the default background. Existing
  color overrides and the light theme are unchanged.
- Font zoom preserves the window size and updates both the grid and PTY.
- Offscreen rendering prefers cached host memory for faster readback and
  invalidates non-coherent mappings before reading the pixels.
- The renderer reuses unchanged rows, tracks damage per swapchain image
  and avoids idle cursor redraws. Changing the presentation mode takes
  effect on reload.
- The parser batches printable runs. Scrollback reuses row storage and
  reflows wrapped text within the configured history limit.
- [Performance diagnostics](docs/PERFORMANCE.md) expose PTY, parser, frame
  and GPU timings. The [benchmark harness](docs/TERMINAL_BENCHMARKS.md)
  supports isolated X11 runs and a dedicated desktop session.

### Fixed

- A lost XCB surface can be rebuilt on the current device. A second loss
  before a successful presentation or loss of the device remains fatal.
  Pending row updates survive deferred and discarded frames.
- X11 input and Vulkan presentation use separate connections to avoid
  delayed key events. An exited shell wakes the event loop for reaping.
- Large outgoing copies use incremental X11 transfers. Incoming pastes
  respect `security.max_paste_bytes` and reject oversized data in full.
- Selection follows the selected text while scrolling. Resize handles wide
  characters, combining marks and hyperlinks at narrow widths.
- Font lookup preserves collection indices and checks coverage before using
  a fallback slot. A missing explicit style file reports an error.
- VT handling discards overlong escape sequences as a unit and restores
  character sets and origin mode with the saved cursor.
- Keyboard layout changes, dead keys and focus transitions during window
  manager grabs preserve input and cursor behavior.
- Corrected cursor, selection, underline and background rendering and the
  throughput units in the control-sequence benchmark.

## [0.1.0] - 2026-10-06

The first release introduced the Linux PTY, VT parser, scrollback and reflow,
Unicode shaping, font fallback, Vulkan 1.3 rendering and X11 input. It included
startup TOML configuration, font zoom, bracketed paste, selection and clipboard
support, plus offscreen rendering tests and a parser fuzz target.
