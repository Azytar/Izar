# QUASAR limitations

Date: 2026-12-04. What this campaign could not establish, and why.

## Measurement
- **Shared host.** Firefox and a Vanta build ran throughout. Every CPU
  number is interleaved rounds with min/median; none is claimed as a
  quiet-host result. The control-event targets (70/40/25 ns) are measured
  and not reached; they are not re-labelled UNVERIFIED.
- **Software WSI for X11.** All private-Xvfb numbers use lavapipe; present
  (8.08 ms p50) dominates frames there. Real-display performance was not
  re-measured under controlled conditions this campaign (Q-G40 UNVERIFIED).
- **Offscreen spans.** GPU numbers are render-pass timestamp spans with a
  readback-dominated wall time (~85 ms per 1080p frame), not visible-frame
  latency.
- **No window manager** on the private Xvfb, so pointer-theme and hover
  suites fail for environmental reasons; this was not root-caused further.

## Performance targets not reached
- Dense backgrounds 1422 us (25%) to 2028 us (100%) after the flat
  integration; the 1200 us and 800 us targets are not reached. The glyph
  pass alone is 917 us and now sets much of the dense frame floor.
- Prepare 180-204 us p50; the 150/100/75 us targets are not reached.
  Present, not prepare, dominates the frame under software WSI.
- Grapheme history 34 MiB; the 30 MiB aspirational target is not reached.

## Unresolved
- **Ctrl+C flood in the X11 daily-use suite** times out at 8 s with bash as
  the shell; the same binary exits in ~125 ms with a direct `yes` flood and
  sleeps at 0% CPU in the bash case. Cause is the shell/flood/software-WSI
  combination; no production defect was found or proven absent
  (`ctrl_c_flood.md`).
- **Independent audit** is an internal separate-agent audit, not external
  third-party certification, and runs on the same infrastructure and model
  as the implementation. It did not complete this session (the agent hit
  the API budget limit), so Q-G52 is PARTIAL.
- **x11_nvim hover** and **x11_shell_workflows** bash-title timeout were not
  root-caused.

## Not investigated
- Wayland, multi-monitor, HiDPI, other GPUs, real photodiode latency.
- A 7200 s soak and 3600 s idle certification were not run; a 12-minute
  soak on private Xvfb completed without panics or validation messages.
