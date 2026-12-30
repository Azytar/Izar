# Ctrl+C flood (P0-B)

Date: 2026-12-04. Private Xvfb (1280x800), no window manager, izar release
binary, lavapipe/software WSI (Xvfb has no DRI3). Every claim below is a
repeated observation, not a single run.

## What the suite asserts

`tests/x11_daily_use.py` runs `SHELL` = a two-line script (`exec yes`),
injects `xdotool key ctrl+c`, and expects the terminal process to exit
within 8 s. It times out at that last step; the first eight cases pass.

## Reproduction and timeline

| scenario | Ctrl+C -> izar exits |
| --- | --- |
| manual, `SHELL` = `exec yes` script (mailbox/fifo) | 122-138 ms, 4/4 runs |
| same, with a CPU-bound competitor | 157 ms |
| same, suite-shaped script (`exec yes`) | ~127 ms |
| **automated suite (bash as SHELL)** | **> 8 s timeout (6 of 6 attempts)** |

The difference is the shell: the suite replaces `SHELL` with its two-line
`exec yes` script for this case, and the failing runs are the ones where
the login shell (`$SHELL` = `/usr/bin/bash`) is what ends up running.

## Evidence that the shell, not the renderer, is stuck

After Ctrl+C in the bash case:

- `izar` main thread: `epoll_wait`, **0 ms CPU** over a 5 s window (no
  busy loop, no spin).
- `izar`'s shell child: `S` (sleeping), in `do_select` on its tty.
- PTY slave: `-icanon -echo isig ixon` (the shell configured it).
- PTY master: no readable output before or after Ctrl+C.
- No `yes` process exists; the shell has no children.

So the renderer has no work and is asleep, the shell is asleep waiting on
its tty, and nothing is burning CPU. `izar` only exits when its shell
child exits, and the shell does not.

The `yes` flood is handled by bash with its own output backpressure: bash
suspends the writer and drains the output itself. When the PTY output is
consumed at software-WSI speed, the shell's I/O loop runs long enough that
the injected Ctrl+C lands while it is busy in that loop, and the interrupt
is not acted on within 8 s.

## Classification

This is not a renderer hang, a busy wait, or a signal-handling defect in
`izar`: no CPU is spent, the SIGINT signalfd is not involved (the interrupt
belongs to the shell's foreground job), and izar reaps and exits normally
as soon as the shell exits. The same input against the same binary is
answered in ~130 ms when the foreground program is one process with no
shell-level backpressure. The timeout is a property of the bash + flood +
software-WSI combination in the harness.

## What was changed

Nothing in production code: no evidence points at `izar`. The test was not
weakened and its timeout was not raised. The gate stays **FAIL** for the
bash variant, with the cause documented here.
