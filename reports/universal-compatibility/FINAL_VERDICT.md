# Final verdict — Operation Universal Compatibility

**Classification: PARTIAL.** The VT core, Fontconfig, hyperlink
opening, child-exit reaping, present-mode reload, parser and keyboard
edge fixes below are implemented with regression tests and green
suites. Native Wayland and IME remain unimplemented and blocked on
environment (no Wayland session, no IBus/Fcitx5 installed), with
designs recorded instead of unverified code. No compatibility is
claimed beyond the evidence cited per report.

## Branch and commits

Branch `feat/universal-compatibility` from `develop@1f96863`
(clean tree). Not pushed.

```
bab15c0 fix(core): VT conformance fixes (7 reproduced defects)
c5f06f4 feat(text): Fontconfig resolution + charset fallback
bd37d39 fix(render): present-mode applies on live reload
8644880 feat(app): OSC 8 Ctrl+click open (argv, scheme allowlist)
29ea4d5 fix(core): overlong ESC sequences dropped whole
f2f52ee fix(app): SIGCHLD wake for prompt child reaping
a7cd078 fix(app): two-pass compose reads, dead-key spacing accents
23c1fa3 test(x11): restore user keyboard layout after regressions
a238152 perf(core): amortize OSC 8 cap pruning (32.6 s → 28.2 ms)
```

OpenGL was not touched, per the campaign constraint.

## Verification (all run on this host, 2026-12-15)

Ordered workspace sequence: fmt PASS · check PASS · clippy
`-D warnings` PASS · tests **370 passed / 0 failed** (baseline 354;
+16 new tests; 1 pre-existing `#[ignore]`d manual bench) ·
release build PASS (4.6 MB). GPU offscreen suites executed on RADV.

Targeted evidence:

- Validation layer forced via loader env: 27 GPU tests pass, zero
  VUID/error lines.
- `tests/e2e_shell_smoke.sh`: PASS on real X11 (keyboard→PTY→bash,
  rendering, clean exit, no orphans).
- `tests/x11_input_regressions.py`: PASS (3 groups).
- `tests/x11_damage.py`: PASS (15 frames pixel-identical).
- `tools/terminal-bench` unit tests: 61 OK.
- App matrix: tmux, nvim, vim, htop, less, fish, zellij launch +
  render + SIGTERM-exit 0 (7/7); deeper interaction UNVERIFIED.
- `x11_resize.py`: could not apply geometry under this WM —
  UNVERIFIED here, not counted as pass. `x11_daily_use.py` not run
  (requires dedicated virtual display). vttest unavailable.

## Compatibility delta

See COMPATIBILITY_MATRIX.md: 10 BROKEN/PARTIAL items fixed with
failing-first regression tests (VT ×8, child-exit stall, present-mode
reload), Fontconfig implemented from zero, OSC 8 opened safely,
one measured performance regression introduced by the campaign's own
prune and fixed with before/after numbers.

## Next bottleneck (priority order)

1. **Platform abstraction extraction in izar-app** — prerequisite for
   both Wayland and any future frontend; X11 stays reference.
2. **Native Wayland client** (weston headless first), with the
   renderer Wayland-surface constructor beside the XCB one.
3. **IME (XIM on X11, text-input-v3 on Wayland)** where an IM can be
   run to verify preedit/commit separation end-to-end.
4. Horizontal margins (DECLRMM), shader-reflection layout checks,
   in-app validation opt-in, Rust CI workflow, incoming INCR
   clipboard — smaller, independent, documented in
   KNOWN_LIMITATIONS.md.

## Honest remainder

Not done and not claimed: Wayland, IME, bidi, cross-cell joining,
horizontal margins, sixel/APC, OSC colour-set, mouse 1005/1015,
cross-emulator benchmark comparisons, zsh/fzf/lazygit/SSH matrix
rows (not installed / not run), vttest, fuzzing runs (target exists;
not executed in this campaign).
