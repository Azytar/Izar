# Native Wayland — status: BLOCKED (not implemented)

## Current state (measured)

There is no Wayland code in the tree: no `wl_*`, `xdg_shell`, seat,
keyboard, pointer, clipboard or surface handling. IZAR runs on
Wayland only through XWayland. The renderer creates surfaces
exclusively via `VK_KHR_xcb_surface` from a raw XCB connection
(`crates/izar-render/src/lib.rs`), and `izar-app` is a single X11
event loop (XCB events, X selections, XKB via the X11 device).

Environment: no Wayland session is running here (`WAYLAND_DISPLAY`
unset, session type tty). `weston` is installed, but there is no
input device stack, no IBus/Fcitx, and no second seat to verify
against; Sway/Niri/Hyprland/KWin are not installed. Writing a native
frontend blind and declaring compositor compatibility would violate
the campaign's evidence rule, so this item is recorded as blocked
with the design below rather than shipped unverified.

## Design when unblocked (least-invasive path)

```
izar-core (unchanged) → izar-text / izar-render
                              ↑
              new izar-platform module in izar-app
                /                     \
        X11 (existing)          Wayland client
```

1. Extract the minimal platform trait surface the X11 loop uses:
   window create/size, input events (keysym + modifiers + text commit
   vs preedit kept separate), pointer events, focus, clipboard
   offer/serve, close request. X11 stays the reference implementation.
2. Wayland client with `wayland-client` (system libwayland, dlopen not
   available the way fontconfig is — build-time link needed):
   registry → compositor/surface, `xdg_wm_base`/`xdg_toplevel` with
   configure/ack_configure, `wl_seat` keyboard (xkbcommon keymap from
   the compositor fd) + pointer, frame callbacks driving the same
   present pacing, `wl_data_device` clipboard with the same
   TARGETS/UTF8_STRING policy as X11.
3. Renderer: add a Wayland surface constructor
   (`VK_KHR_wayland_surface` + `wl_surface` handle) beside the XCB one;
   offscreen path unchanged. Optional protocols (fractional scaling,
   text-input-v3, primary selection) negotiated with explicit
   fallbacks; absence of `text-input-v3` means no preedit, never raw
   keystroke leakage presented as IME.
4. Verification per compositor before claiming support: launch under
   headless weston first (window maps, keyboard input reaches PTY,
   resize via configure, close), then Sway/KWin. X11 behaviour must
   stay byte-identical through the shared core (existing suites).

## Explicit non-goals honoured

No XWayland-as-Wayland claim, no second terminal core, no new
renderer. OpenGL remains postponed per campaign constraint.
