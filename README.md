# IZAR Terminal

A Linux terminal emulator written in Rust for X11 and Vulkan 1.3.
IZAR runs one shell per window and handles VT parsing, scrollback, Unicode
shaping and rendering in a single application thread.

[Build](#build-and-run) · [Configuration](docs/CONFIGURATION.md) · [Documentation](docs/README.md) · [Changelog](CHANGELOG.md) · [Contributing](CONTRIBUTING.md)

![IZAR showing the six workspace crates, the dark ANSI palette, Unicode text and cell graphics](docs/assets/terminal.png)

*Sample session rendered offscreen by IZAR with DejaVu Sans Mono and the default dark palette.*

**0.2.0 is in development.** See the [release notes](CHANGELOG.md) for
migration from Aura and changes since 0.1.0.

- Edit TOML to change fonts, colors or key bindings while your shell keeps running.
- Zoom without resizing the window. Braille plots, box drawing and block elements
  follow the cell grid.
- Use true color, alternate screens, bracketed paste, mouse reporting and OSC 8
  links. IZAR sets `TERM=xterm-256color` and `COLORTERM=truecolor`.

## Requirements

- Linux, an X11 display with XKB and a monospace font.
- A Vulkan 1.3 driver with `dynamicRendering`, `synchronization2` and
  `shaderDemoteToHelperInvocation`.
- Rust 1.88 or newer, Cargo, a system linker, `glslc` and the development
  libraries for XCB, XCB-XKB, xkbcommon and xkbcommon-x11.

Fontconfig is optional. Install fonts for the scripts and symbols you use.
Native Wayland and XIM/IBus input are currently unsupported.

## Build and run

From the repository root, build the binary and check the environment.

```sh
cargo build --release --locked
./target/release/izar --doctor
./target/release/izar
```

The binary embeds the shaders. To install it for your user, make sure
`~/.local/bin` is on your desktop session's `PATH`, then run the following.

```sh
install -Dm755 target/release/izar "$HOME/.local/bin/izar"
install -Dm644 izar.desktop "${XDG_DATA_HOME:-$HOME/.local/share}/applications/izar.desktop"
```

## Configuration

IZAR works without a configuration file. To customize it, edit
`${XDG_CONFIG_HOME:-$HOME/.config}/izar/config.toml`. Every section is optional.

```toml
[font]
size = 16.0

[window]
padding_x = 10
padding_y = 8
```

Valid changes reload automatically. An invalid edit leaves the previous
configuration active. See the [full example](example/config.toml) and
[configuration guide](docs/CONFIGURATION.md) for imports, font fallback,
shortcuts, clipboard policy and startup-only settings.

| Action | Default binding |
| --- | --- |
| Copy or paste | Ctrl+Shift+C or Ctrl+Shift+V |
| Paste the X11 primary selection | Shift+Insert or middle click |
| Zoom in, zoom out, reset | Ctrl+Plus, Ctrl+Minus, Ctrl+0 |
| Scroll by a page | Shift+PageUp or Shift+PageDown |
| Jump to the top or bottom | Ctrl+Shift+Home or Ctrl+Shift+End |
| Select text in a mouse-aware application | Shift+drag |
| Open an OSC 8 link | Ctrl+click |
| Reload configuration | Ctrl+Shift+R |

## Troubleshooting

- **Window fails to open.** Run `izar --doctor` to inspect the display,
  font discovery and Vulkan device features. A lost XCB surface can be
  recreated once before a successful frame. Device loss requires a restart.
- **Configuration rejected.** Run `izar --config-file PATH --check-config`
  without opening a window. Use `izar --print-config` to inspect the defaults.
- **Missing glyphs.** Check the selected font and installed fallback faces.
  [Font routing](docs/CELL_GRAPHICS.md) explains which symbols IZAR draws directly.

## License

[GNU General Public License v3.0 or later](LICENSE) (GPL-3.0-or-later).
