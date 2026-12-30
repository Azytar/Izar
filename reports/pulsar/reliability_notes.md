# Laboratory guardian and reliability findings (M0/M4)

Date: 2026-12-04. Private Xvfb on :97, RADV/lavapipe, release binary
`769cb30b…` (the certified QUASAR candidate, reproduced bit-exactly).

## Laboratory lifecycle

`tools/quasar-lab.sh` traps EXIT/INT/TERM and kills only the PIDs it
recorded. That is sound for cooperative exits but cannot run after
SIGKILL of the wrapper, and it does not own descendants of the command
it starts (a shell, an editor, a strace). Observed this session:

- Eight strace instances and their izar children survived `kill` of
  the strace PID because killing a tracer does not detach the tracee;
  several nvim children survived izar termination.
- 19 Xvfb servers from the QUASAR audit and one leftover `yes` flood
  from the previous session were already orphaned at campaign start.

Every orphan was verified by its command line, executable and working
directory before it was terminated; none of the owner's processes was
touched. `izar` and `nvim` leftovers whose parent had been killed were
verified by their `/tmp/aura-nvim-*` or `/tmp/pulsar-lab-*` paths.

A guardian is still owed (fault injection matrix, `pidfd` identity,
a monotonic deadline, idempotent cleanup). The design candidates and
the required properties are in the PULSAR directive (section 08); this
campaign's implementation is in `laboratory_guardian.md`.

## X11 motion delivery (x11_nvim hover)

The suite moves the pointer once (`xdotool mousemove --window W 40 40`)
right after Neovim writes its VimEnter marker, then waits 8 s.

Measured on the QUASAR binary:

| experiment | delivered |
| --- | --- |
| same move, >= 1 s after the window appeared | 6/6, 12/12, 8/8 |
| same move, 0-0.2 s after the window appeared | 1/6, 1/6, 0/6 |
| same move, 0.5 s after | 3/6 |
| three sequential moves in one run | 12/12 |
| move retried every 50 ms from startup | succeeds on attempt 9-11 (~0.5 s) |

The terminal forwards motion correctly once started (every move after
startup produced a Neovim MouseMove), so the encoding, PTY write and
input queue are not at fault (`Input::flush` preserves order and partial
writes under backpressure; unit tests cover it). Neovim disables mouse
tracking until its TUI finishes negotiating modes, so a motion that
arrives in that window is discarded by Neovim, and X does not resend a
motion for an unchanged pointer position. `xdotool mousemove` is also a
no-op when the pointer is already at the target, which is why repeated
runs of the suite can leave the pointer exactly where the next run
moves it.

Fix applied to the test (not weakened: the assertion is unchanged):
settle 1 s after readiness, then retry the motion with a changing
position until Neovim reports one. Five consecutive suite runs pass;
the gate is still the same hover assertion.

## Shell title timeout and Ctrl+C flood (ongoing)

Root xev during a suite move shows only `LeaveNotify` (pointer entering
the app window); the motion event itself is what is missing, confirming
the loss is upstream of the app's handling.

Under a `yes`-style flood, per-thread CPU shows the izar main thread
mostly busy (not sleeping at 0 % as QUASAR reported), with the terminal
core (parse and render) accounting for most of it; typed input waits
behind the bounded 256 KiB PTY drain. In the title test the interactive
bash never produced a prompt (no output on its PTY slave for 15 s), so
the title never changed. This is being investigated further; no PASS is
claimed for any of these gates yet.
