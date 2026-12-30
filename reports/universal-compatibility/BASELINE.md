# Universal Compatibility — Baseline (Phase Zero)

Date: 2026-12-15. Branch: `feat/universal-compatibility`.
Base commit: `1f96863` (`develop`, clean working tree at audit start).
Remote: `git@github.com:Azytar/Izar.git` (origin). No push performed.

## Environment (measured, not assumed)

- Arch Linux user box; session is a tty with `DISPLAY=:0`, no Wayland session
  (`XDG_SESSION_TYPE=tty`, `WAYLAND_DISPLAY` unset).
- GPU: AMD Radeon Vega 3 (RADV RAVEN2), Vulkan 1.4.363 loader/driver;
  `VK_LAYER_KHRONOS_validation` layer present on the system.
- Toolchain: rustc/cargo nightly-line 1.100.0 (2026-11-09/05), glslc 2026.4
  (SPIR-V 1.0 target env vulkan1.3 in build.rs).
- Present: weston, xdotool. Absent: vttest, sway, niri, Hyprland, ibus,
  fcitx5. Consequences are recorded per-campaign, not papered over.

## Verification run at base commit (before any change)

Ordered sequence from `docs/DAILY_USE_AUDIT.md` / AGENTS.md:

| Step | Result |
| --- | --- |
| `cargo fmt --all -- --check` | PASS (exit 0) |
| `cargo check --workspace --all-targets --all-features --locked` | PASS |
| `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` | PASS |
| `cargo test --workspace --all-targets --all-features --locked` | PASS — 354 passed, 0 failed (sum of all suites; GPU offscreen tests executed for real on RADV, not skipped, because a Vulkan 1.3 device exists here) |
| `cargo build --release --locked` | PASS — `target/release/izar` 4.4 MB, `izar 0.1.0` |

`./target/release/izar --doctor` reports loader OK, RADV device with dynamic
rendering + synchronization2, and five monospace faces OK.

Test counts by crate (`#[test]` fns, approximate): izar-core 157,
izar-render 78, izar-app 45, izar-config 36, izar-text 35, izar-pty 4;
plus 61 Python tests in `tools/terminal-bench/tests/`. There is no Rust CI:
the only GitHub workflow is path-filtered to the Python benchmark harness.

## Capability map at base (evidence: source audit + test inventory)

Legend: VERIFIED = implemented and tested; PARTIAL = works with demonstrated
restrictions; BROKEN = reproducible defect; MISSING = no implementation;
UNVERIFIED = no evidence either way.

### VT core (izar-core)

- VERIFIED: CSI/OSC/DCS/ESC parsing with bounded lengths, chunk-split
  invariance (proptest + fuzz target + exhaustive short partitions),
  SGR semicolon/colon incl. truecolor, DECSET/DECRST for modes
  1, 6, 7, 25, 47, 1000–1004, 1006, 1016, 1049, 2004, 2026, DECSC/DECRC
  (cursor+rendition+pending-wrap), origin mode, vertical margins,
  autowrap/delayed wrap, ICH/DCH/IL/DL/ECH, alternate screen, bracketed
  paste framing, focus-report gating, Kitty keyboard flag stacks,
  DSR/CPR/DA1/DA2/XTGETTCAP/DECRQSS($q r, "q)/window-size queries,
  OSC 52 write-only (reads denied), OSC 133 markers, wide cells and
  grapheme clusters, resize reflow.
- PARTIAL: DECSC did not save charset/origin/autowrap (fixed in bab15c0);
  mode 47 erased the alternate buffer like 1047 (fixed bab15c0);
  alternate-screen delayed wrap lost on resize (fixed bab15c0);
  horizontal margins (DECLRMM ?69 + CSI Pl;Pr s) MISSING; sixel/APC
  (Kitty graphics) payloads discarded (by design so far); OSC 4/10/11/12
  set swallowed (query-only); DECALN, soft reset (CSI !p), tertiary DA,
  mouse modes 1005/1015 MISSING; semicolon truecolor colourspace-id form
  ambiguous (see VT_CONFORMANCE.md).

### Text / fonts (izar-text)

- VERIFIED: rustybuzz shaping within a grapheme cluster (ligatures,
  Arabic/Devanagari joining with run context), swash rasterization,
  COLR/colour-emoji handling, lazy CJK/emoji/symbol fallback candidates,
  bold/italic sibling discovery + synthetic styling, glyph/atlas caches.
- MISSING at base: Fontconfig is not consulted at all (hardcoded directory
  walk + filename-stem matching; see FONTCONFIG_UNICODE.md). No bidi.
  No cross-cell ligatures/joining (documented). No variable-font axes;
  TTC always face 0.

### Input / IME (izar-app)

- VERIFIED: XKB keymap via xkbcommon, dead keys + Compose (libxkbcommon),
  live layout reload, Kitty CSI-u/modifyOtherKeys encoding, Alt=ESC.
- MISSING at base: XIM/IBus/Fcitx5 — CJK composition sends raw keystrokes
  to the PTY. No preedit display. Dead/Compose starters have no visual
  feedback and their Kitty release events are dropped.

### Platform

- VERIFIED: X11 via x11rb/XCB (event + presentation connections),
  clipboard PRIMARY/CLIPBOARD with INCR serving, selection (cell/word/
  line; no block mode), mouse reporting (SGR + legacy), focus reporting,
  PTY supervision (setsid/TIOCSCTTY/winsize, reap on close).
- MISSING at base: native Wayland (no wl_* code anywhere; XWayland only).
  OSC 8 hyperlinks are parsed and stored in core but inert in the app
  (no hover, no open). Incoming INCR clipboard transfers are refused.

### Vulkan renderer (izar-render)

- VERIFIED: push-constant/SSBO layout mirrored by Rust offset assertions
  (72 B PushGrid, all offsets), damaged-row journal with pure-logic unit
  tests, offscreen pixel readback tests (executed on RADV here),
  MAILBOX+FIFO selection with fallback, swapchain recreation on
  OUT_OF_DATE/SUBOPTIMAL, non-blocking acquire path.
- PARTIAL/BROKEN at base: no validation-layer usage anywhere;
  SURFACE_LOST/DEVICE_LOST unhandled; swapchain reuse ignores
  colour-space/pre-transform; present-mode live reload inert until an
  unrelated recreation; handle leak on swapchain-recreation error paths;
  GPU tests skip-pass without a device (by design, see AGENTS.md) except
  `campaign_gpu.rs` under `IZAR_REQUIRE_GPU=1`.

### First reproduced defects and fixes (commit bab15c0)

Seven defects were reproduced with failing tests first (0/7 pass), then
fixed (7/7 pass, workspace core suite 160 tests green):

1. Bracketed paste did not strip ESC → clipboard could terminate the
   bracket early and inject commands.
2. BEL detached a combining mark from its base character.
3. DECSC/DECRC ignored charset, origin mode and autowrap.
4. Mode 47 erased alternate content (1047 semantics); now 47 preserves,
   1047 clears, 1049 clears + saves.
5. Alternate-screen delayed wrap was discarded by a geometry resize.
6. Backwards word/line selection truncated at inner word edges.
7. Rejected OSC 8 URI kept extending the previous link; after RIS the
   id map leaked (now pruned to referenced ids; scrollback ids retained
   because RIS does not clear scrollback — see KNOWN_LIMITATIONS.md).

Next blocks (in dependency order): Fontconfig resolution + on-demand
charset fallback; present-mode reload forcing swapchain recreation;
OSC 8 click-to-open in X11; then re-measure. IME (XIM) and native
Wayland are large, environment-blocked items documented in
INPUT_METHODS.md and WAYLAND_IMPLEMENTATION.md.
