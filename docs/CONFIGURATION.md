# Configuration

Izar loads `~/.config/izar/config.toml` (or `$XDG_CONFIG_HOME/izar/config.toml`).
Use `izar --config-file PATH` to select another file. `izar --print-config` prints
an editable example, and `izar --config-file PATH --check-config` validates it
without opening a display or starting a child. `--doctor` also accepts that path.

Every section is optional. Unknown names, wrong types and invalid bounds produce
an error with the affected key. See [the example configuration](../example/config.toml) for accepted settings,
defaults and bounds. Values are literal; paths beginning with `~/` expand the
home directory where shell paths and imports accept them.

If no IZAR configuration exists, IZAR attempts to copy a valid legacy
`aura/config.toml` under the same configuration root. It leaves the original
in place. Check relative imports after migration.

## Imports and reload

```toml
[general]
import = ["themes/dark.toml", "machine.toml"]
live_config_reload = true
```

Imports resolve relative to the containing file. Later files override earlier
files; the importing file overrides them all. Nested tables merge recursively.
Arrays, including binding arrays, replace an earlier array completely. Cycles,
unreadable imports and nesting beyond sixteen files are errors. Every imported
file is validated, so overriding a value cannot hide an unknown key.

Loaded files and imports are watched. A valid edit updates fonts, cell spacing,
padding, palette, cursor settings, pointer policy, scrollback capacity, bindings
and window identity. Invalid edits keep the active settings. Ctrl+Shift+R retries
a reload, including when automatic reload is disabled. A newly added import that
is initially unavailable may require this explicit retry after creating it.

Shell, child environment and initial columns/lines apply at startup; reload does
not replace the running process or force the outer window to its startup size.
A font size change resets zoom to that size; other edits preserve current zoom.
Application cursor-shape choices remain active unless cursor defaults change.

## Bindings

```toml
[keyboard]
use_default_bindings = true

[[keyboard.bindings]]
key = "F6"
mods = "Control|Shift"
mode = "Main"
chars = "example"
```

`key` accepts an XKB keysym name such as `Return`, `Page_Up`, `KP_Add` or a single
Unicode character. Modifiers match exactly; join `Shift`, `Alt`, `Control` (`Ctrl`)
and `Super` with `|`. Omit `mods` for no modifier. `mode` is `Any`, `Main` or
`Alternate`. Custom bindings take precedence; the last match wins.

Set exactly one of `chars` or `action`. Supported actions are `Copy`, `Paste`,
`PasteSelection`, `IncreaseFontSize`, `DecreaseFontSize`, `ResetFontSize`,
`ScrollPageUp`, `ScrollPageDown`, `ScrollTop`, `ScrollBottom`, `ReloadConfig`
and `None`. `None` disables a default shortcut. `chars` sends the supplied bytes
directly; TOML basic strings can represent escapes such as `"\u001b[H"`.

Without a matching local binding, enhanced keyboard encoding is negotiated by
the application. Plain shells retain legacy input. Shift also bypasses application
mouse tracking for local selection; ordinary hover/motion reports remain opt-in.

Holding the left button in the first or last text row scrolls the selection
through retained history, even when the pointer cannot leave the screen.
Releasing that button stops the scroll; wheel events can be used during the drag.
A selection started with Shift retains local ownership until button release,
including edge autoscroll, even if Shift is released first.

The mouse pointer follows the session's theme and size. For each setting,
explicit `XCURSOR_THEME` / `XCURSOR_SIZE` take precedence over Xresources
(`Xcursor.theme` / `Xcursor.size`), then XSettings (`Gtk/CursorThemeName` /
`Gtk/CursorThemeSize`), then GTK defaults (`gtk-cursor-theme-name` /
`gtk-cursor-theme-size` in the `[Settings]` section). GTK defaults are read from
`gtk-3.0/settings.ini` and `gtk-4.0/settings.ini` under `$XDG_CONFIG_HOME`
(otherwise `~/.config`), `$XDG_CONFIG_DIRS` (otherwise `/etc/xdg`), and `/etc`,
in that order; GTK3 precedes GTK4 within each location.

Xresources/XSettings updates apply through X11 events. GTK files use the existing
one-second configuration tick, including atomic file replacement; changing the
desktop pointer does not require restarting Izar or enabling TOML live reload.
No environment queries or theme loads run per keypress/frame. Theme search
follows `XCURSOR_PATH` or standard icon directories. Missing/malformed settings
and images retain a visible fallback. These settings affect the mouse pointer;
`colors.cursor` and `[cursor]` configure the terminal's text cursor.

## Clipboard and links

Drag to select text, double-click a word or triple-click a line. Releasing the
selection publishes it to X11 PRIMARY. Use Shift+Insert or the middle button
to paste it. Ctrl+Shift+C and Ctrl+Shift+V use the CLIPBOARD selection.

Large outgoing copies use incremental X11 transfers. The incoming paste
limit defaults to 65,536 bytes. IZAR rejects oversized pastes in full.
OSC 52 writes are enabled by default. Reads are always ignored. To block
writes as well, use the following settings.

```toml
[security]
osc52 = "disabled"
max_paste_bytes = 65536
```

Ctrl+click opens OSC 8 links with `xdg-open`. IZAR accepts only `http`,
`https` and `mailto` and passes the URL as a single argument.

## Shell and environment

```toml
[shell]
program = "/bin/zsh"
args = ["-l"]
working_directory = "~/projects"

[env]
EDITOR = "nvim"
```

Arguments are passed directly, without an intermediate command-line parser.
The directory and environment apply only to the child. With no explicit program
or arguments, Izar keeps its configured interactive login-shell selection.

## Repaint scheduling

`window.max_fps` limits render calls to 1..1000 per second (default 120).
Input and PTY processing continue between repaints; an idle terminal does not
poll for frames and an idle request has no artificial coalescing delay. This is
a ceiling, not a promise of presented frames or display latency. The setting
supports live reload.

`window.present_mode` selects how frames reach the presentation engine:
`mailbox` (the default, where a newer frame can replace a queued one), `fifo` (vsynced reference,
universally supported, throttles rendering to the display) or `immediate`
(may tear, opt-in only). A mode the surface does not advertise falls back to
`fifo`; the effective mode is chosen at runtime. The setting supports live
reload and is applied on the next swapchain recreation.
Typing alone does not repaint an unchanged, visible cursor. Removing a selection,
returning to the live view or restoring a hidden blink phase still repaints even
when the application has disabled echo; application output schedules its own frame.

## Fonts and text

Start with the system monospace family. Override individual styles when
you need a specific face. This example uses the system family for italic.

```toml
[font]
family = "monospace"
size = 16.0

[font.italic]
style = "Italic"
```

IZAR also recognizes Oblique faces for italic text. Fontconfig matches keep
the face index within a font collection. A missing explicit style file raises
an error, so a typo cannot silently select another family.

Explicit file paths take precedence and must exist. Family names resolve
through Fontconfig first (aliases and user rules honoured, loaded lazily at
runtime), then `$XDG_DATA_HOME/fonts` (default `~/.local/share/fonts`),
`~/.fonts`, `/usr/local/share/fonts` and `/usr/share/fonts`. Style faces and
fallback families use the same discovery, and a codepoint no built-in
fallback covers is matched through Fontconfig by charset on demand;
fallback preserves the primary grid metrics.

## Text cursor

`colors.cursor` overrides the block, bar and underline paint. With no override,
the cursor uses the effective cell foreground. Unfocused windows show a steady
hollow cursor. Regaining logical focus restores the configured shape, including
window-manager focus moves during keyboard grabs. Temporary grabs and focus
moves to a child do not show an unfocused cursor or emit focus reports.
`cursor.blink_interval_ms` sets the interval; typing restarts it.
After `cursor.blink_timeout_ms` of inactivity the cursor stays visible; zero
disables that timeout. Applications can still select cursor shape and blinking.
