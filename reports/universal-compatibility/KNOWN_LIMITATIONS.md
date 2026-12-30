# Known limitations (end of campaign)

Everything below is a current, honest limitation. Items fixed during
the campaign are not listed here; see COMPATIBILITY_MATRIX.md.

## Platform and input

- No native Wayland frontend (XWayland only). Design and blockers in
  WAYLAND_IMPLEMENTATION.md.
- No IME: XIM/IBus/Fcitx5 and Wayland text-input are absent; CJK
  composition through a real IM does not work. Dead keys/Compose work.
- Dead/Compose starters produce no visual pending feedback; their
  Kitty release events are dropped; compose is fed again on autorepeat.
- Clipboard: incoming INCR transfers are refused (outgoing INCR is
  served); no MULTIPLE/TIMESTAMP requests; no block/rectangular
  selection; outgoing INCR transfers expire only when a new request
  arrives.
- Enabling focus reporting while already focused synthesizes no
  initial `ESC[I`.

## VT and Unicode

- No horizontal margins (DECLRMM), DECALN, soft reset, tertiary DA.
- Sixel/APC(DCS) payloads discarded; tmux DCS passthrough unsupported.
- OSC colour *set* forms swallowed; semicolon truecolor colourspace
  form ambiguous with the common form (see VT_CONFORMANCE.md).
- Mouse 1005/1015 encodings unsupported.
- No bidi; no cross-cell ligatures/joining (clipped to cell/wide pair).
- RIS does not clear scrollback rows (pre-existing): hyperlink ids
  referenced only by surviving scrollback are retained across resets
  by the prune.

## Fonts and rendering

- Font files are not watched for changes; reload config to apply.
- No DPI scaling; variable fonts use their default instance; automatic
  style discovery is sibling-directory based.
- `ERROR_SURFACE_LOST_KHR`/`ERROR_DEVICE_LOST` are unhandled errors.
- Swapchain reuse ignores colour-space/pre-transform changes;
  recreation error paths can leak newly created handles.
- Validation layers are not enabled by the app (loader-forced test
  runs are clean); push-constant checks do not reflect SPIR-V.
- Atlas uploads block until the copy fence signals (correct, but
  synchronous).
- No Rust CI workflow exists; GPU tests skip-pass without a device by
  design, and most fail instead of skipping on a GPU host lacking a
  monospace font.

## Performance evidence limits

- Cross-emulator comparisons (Alacritty/Kitty/Ghostty/xterm/foot)
  were not run in this campaign; the harness exists in
  `tools/terminal-bench` but no comparative claim is made.
- `x11_resize.py` and `x11_daily_use.py` could not be verified on
  this host's WM/display (see APPLICATION_MATRIX.md).
