<p align="center">
  <img src="crates/izar-app/assets/izar.svg" width="96" height="96" alt="">
</p>

<h1 align="center">IZAR</h1>

<p align="center">
  A terminal emulator for Linux, written in Rust for X11 and Vulkan 1.3.
</p>

<p align="center">
  <a href="#build-and-run">Build</a> ·
  <a href="#desktop-installation">Install</a> ·
  <a href="docs/CONFIGURATION.md">Configure</a> ·
  <a href="docs/README.md">Documentation</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

![IZAR showing the dark ANSI palette, Unicode text, block graphs and a Braille plot](docs/assets/terminal.png)

*Sample session rendered offscreen by IZAR with DejaVu Sans Mono and the default dark theme.*

IZAR runs one shell per window. It parses terminal output, shapes text and
renders the grid on a single application thread. The window stays the same
size when you zoom, and the running program receives the new row and column counts.

- **Cell graphics.** IZAR draws borders, blocks and Braille dots from the grid
  dimensions so plots and dividers stay aligned as you change fonts.
- **Live configuration.** Save a TOML file to change colors, fonts or shortcuts.
  If an edit is invalid, your shell keeps running with the last valid settings.
- **Terminal applications.** True color, alternate screens, mouse reporting,
  bracketed paste and OSC 8 links work with `TERM=xterm-256color`.

**0.2.0 is in development.** Coming from Aura? See the [upgrade notes](CHANGELOG.md#upgrading).

## Requirements

You need an X11 display with XKB, a monospace font and a Vulkan 1.3 driver
with `dynamicRendering`, `synchronization2` and `shaderDemoteToHelperInvocation`.
Native Wayland and XIM/IBus input are currently unsupported.

To build, install Rust 1.88 or newer, Cargo, a linker, `glslc` and the development
libraries for XCB, XCB-XKB, xkbcommon and xkbcommon-x11. Fontconfig is optional.

<details>
<summary>Arch Linux packages</summary>

With Rust and your GPU driver already installed, the following packages
provide the build tools, X11 libraries, Vulkan loader and a monospace font.

```sh
sudo pacman -S --needed base-devel shaderc libxcb libxkbcommon-x11 vulkan-icd-loader ttf-dejavu
```

</details>

<details>
<summary>Ubuntu 24.04 packages</summary>

Install a Rust toolchain that meets the minimum version above and the Vulkan
driver for your GPU. Then install the remaining dependencies.

```sh
sudo apt install build-essential glslc libxcb1-dev libxcb-xkb-dev libxkbcommon-x11-dev libvulkan1 fonts-dejavu-core
```

</details>

## Build and run

Run these commands from the root of the source checkout. The build embeds
the shaders and the X11 window icon in the executable.

```sh
cargo build --release --locked
./target/release/izar --doctor
./target/release/izar
```

## Desktop installation

To install for the current user, put `~/.local/bin` on your desktop session's
`PATH`. Then install the executable, scalable icon and application entry.

```sh
data_home="${XDG_DATA_HOME:-$HOME/.local/share}"
install -Dm755 target/release/izar "$HOME/.local/bin/izar"
install -Dm644 crates/izar-app/assets/izar.svg "$data_home/icons/hicolor/scalable/apps/izar.svg"
install -Dm644 izar.desktop "$data_home/applications/izar.desktop"
```

Launch **IZAR Terminal** from the application menu or run `izar` from a shell.

## Configuration

IZAR starts with built-in defaults. To adjust the font size and add padding,
create `~/.config/izar/config.toml` or use `$XDG_CONFIG_HOME/izar/config.toml`
if you set a custom configuration directory.

```toml
[font]
size = 16.0

[window]
padding_x = 10
padding_y = 8
```

Every section is optional. Browse the [complete example](example/config.toml)
or read about [imports, font fallback and custom bindings](docs/CONFIGURATION.md).

## Default shortcuts

| Action | Shortcut |
| --- | --- |
| Copy or paste | `Ctrl+Shift+C` or `Ctrl+Shift+V` |
| Paste the X11 primary selection | `Shift+Insert` or middle click |
| Zoom in, zoom out or reset | `Ctrl+Plus`, `Ctrl+Minus` or `Ctrl+0` |
| Scroll by a page | `Shift+PageUp` or `Shift+PageDown` |
| Jump to the top or bottom | `Ctrl+Shift+Home` or `Ctrl+Shift+End` |
| Select text when an application captures the mouse | `Shift` + drag |
| Open an OSC 8 link | `Ctrl` + click |
| Reload the configuration | `Ctrl+Shift+R` |

## Troubleshooting

- **Window fails to open.** Run `izar --doctor` to inspect the display,
  available fonts and Vulkan features. Device loss requires a restart.
- **Configuration rejected.** Run `izar --config-file PATH --check-config`
  to validate a file without opening a window. Use `izar --print-config` to
  inspect the defaults.
- **Missing characters.** Install a font that covers the script or symbol.
  [Font routing](docs/CELL_GRAPHICS.md) explains fallback and cell graphics.

## Development

See the [architecture](docs/ARCHITECTURE.md) for the path from PTY input to
Vulkan frames. The [contributing guide](CONTRIBUTING.md) covers local checks,
X11 tests and commit conventions.

## License

[GNU General Public License v3.0 or later](LICENSE) (GPL-3.0-or-later).
