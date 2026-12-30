# Terminal implementation references

These references help interpret protocol behavior and compare implementation
choices. See [architecture](ARCHITECTURE.md) for what IZAR implements.

## Parsing and rendering

| Reference | Relevant behavior |
| --- | --- |
| [XTerm control sequences](https://www.invisible-island.net/xterm/ctlseqs/ctlseqs.html) | CSI parameters, OSC strings, mouse tracking and cursor modes |
| [Alacritty event processing](https://github.com/alacritty/alacritty/blob/master/alacritty/src/event.rs) and [window context](https://github.com/alacritty/alacritty/blob/master/alacritty/src/window_context.rs) | Input processing, redraw scheduling and window state |
| [Ghostty architecture](https://ghostty.org/docs/about) and [GPU rendering](https://ghostty.org/docs/features) | Separation between terminal state, host integration and rendering |
| [iTerm2 source](https://github.com/gnachman/iTerm2) | A macOS implementation of terminal rendering and input |

## Display protocols

IZAR currently uses X11. These Wayland protocols describe the corresponding
responsibilities of a native Wayland frontend. An XWayland session exercises
the X11 backend.

- [xdg-shell](https://wayland.app/protocols/xdg-shell) defines window roles,
  configure acknowledgements and resizing.
- [Data devices](https://wayland.freedesktop.org/docs/book/Protocol.html)
  handle clipboard ownership and transfers through data offers and sources.
- [Presentation time](https://wayland.app/protocols/presentation-time)
  reports presentation and discarded frames.
- [xdg-decoration](https://wayland.app/protocols/xdg-decoration-unstable-v1)
  negotiates window decorations.
