# Input methods — status

## X11 keyboard path (verified)

- XKB keymap from the server (xkbcommon), layout/group/level handling,
  live reload on map/second-keyboard notifications.
- Dead keys and Compose via libxkbcommon, including Ctrl/Mod1 reset,
  dead→dead→char chains, and the cancelling key falling through as
  ordinary input (regression-tested).
- Kitty CSI-u/modifyOtherKeys encoding; Alt = ESC prefix; app
  cursor/keypad SS3 forms; key-repeat forwarded as repeated presses.
- Real-X regressions pass on this host (`tests/x11_input_regressions.py`):
  hidden cursor disarms after typing; cancelled/restarted Compose,
  Ctrl cancellation and held/repeated keys; alternate-screen shortcuts
  reach the PTY. (The suite forced `us` on the live display during the
  campaign; it now snapshots and restores the user's layout, `23c1fa3`.)

## Fixes in this campaign (`a7cd078`)

- Compose results are read with the documented two-pass size query
  (was: fixed 257-byte buffer). Note, verified against the C API on
  this host: libxkbcommon itself **rejects table entries whose result
  is ≥256 bytes at parse time**, so the old drop was unreachable via
  tables; the two-pass read remains as the contract-correct behaviour
  if the library ever raises its cap. A 250-byte result round-trip is
  regression-tested.
- Dead keys now emit their spacing accent when no Compose table is
  loaded, instead of vanishing. Ctrl/Alt combinations unchanged.

## IME (XIM / IBus / Fcitx5) — BLOCKED, not implemented

There is no XIM, IBus or Fcitx integration: no preedit, no commit
strings, no candidate handling. During CJK composition through a real
IM, keystrokes still go straight to the PTY. This was not attempted
with a fake implementation because:

- Neither ibus nor fcitx5 is installed in this environment, so no
  end-to-end verification (the campaign's own rule) is possible here.
- x11rb has no XIM client API; a correct implementation needs Xlib
  (`XOpenIM`/`XCreateIC`/`Xutf8LookupString`) behind a small unsafe
  FFI boundary plus preedit rendering into the grid — a self-contained
  work item that must be developed where an IM is actually running.

Dead-key/Compose users are unaffected (that path works and is tested).

## Wayland text-input — not started

No `text-input-v3` client exists because there is no Wayland frontend
yet (see WAYLAND_IMPLEMENTATION.md). The commit/preedit separation the
X11 design must keep is documented there as a precondition.

## Remaining smaller items (documented, not fixed here)

- Dead/Compose starters show no visual feedback while composing.
- Kitty key-release events are not forwarded for keys whose press
  produced no bytes (dead/Compose starters).
- Compose state is re-fed on autorepeat presses.
- Initial focus assumption: the app starts as focused before any
  FocusIn, and enabling mode 1004 while focused synthesizes no
  initial `ESC[I`.
