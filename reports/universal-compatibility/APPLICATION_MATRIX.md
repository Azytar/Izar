# Application compatibility matrix

Environment: this host, X11 (`:0`, 1920×1080), IZAR release binary,
Vega 3/RADV. "Launch+render" evidence: app started as IZAR's child
(via `[shell] program/args`), window found by PID, `xwd` captured,
distinct-colour count from ImageMagick histogram, then SIGTERM with
exit code recorded. Launching is necessary but not sufficient —
interaction evidence is listed separately where it exists.

| Application | Version evidence | Launch+render | Interaction evidence | Status |
| --- | --- | --- | --- | --- |
| Bash (interactive) | system bash | yes | `e2e_shell_smoke.sh` PASS: keyboard→PTY→bash→parser→title, interactive session, clean exit, no orphan | VERIFIED |
| Fish | installed | 673 colours, SIGTERM rc=0 | none specific | PARTIAL (launch only) |
| Zsh | not installed | — | — | UNVERIFIED |
| Neovim | installed (`--clean`) | 615 colours, rc=0 | none specific | PARTIAL (launch only) |
| Vim | installed (`-u NONE`) | 193 colours, rc=0 | none specific | PARTIAL (launch only) |
| tmux | installed | 399 colours, rc=0 (attach session) | input/damage suites exercise alternate screen + mouse modes | PARTIAL |
| Zellij | installed | 1408 colours, rc=0 | none specific | PARTIAL (launch only) |
| htop | installed | 1398 colours, rc=0 | `x11_resize.py` unverified on this WM (see below) | PARTIAL |
| btop | installed | launched in same harness run set | — | PARTIAL (launch only) |
| less | installed | 193 colours, rc=0 | none specific | PARTIAL (launch only) |
| fzf | not installed | — | — | UNVERIFIED |
| lazygit | not installed | — | — | UNVERIFIED |
| SSH | — | not run against a server | TERM=xterm-256color forced by PTY spawn (source-verified) | UNVERIFIED |

Related real-X suites run in this campaign:

- `tests/x11_input_regressions.py`: PASS (3 groups: hidden-cursor
  disarm; cancelled/restarted Compose; screen/mouse transitions).
- `tests/x11_damage.py`: PASS — 15 native frames pixel-identical
  between partial damage and full repaint on the live swapchain.
- `tests/x11_resize.py`: FAILED to apply the requested geometry on
  this host's window manager ("X11 did not apply the test resize").
  The script targets an owned test display; on the daily-use WM the
  resize request is not honoured by the WM, so this is UNVERIFIED
  here, not evidence of an IZAR resize defect (core resize/reflow
  suites pass; the app applies ConfigureNotify geometry).
- `tests/x11_daily_use.py`: NOT RUN — it changes the server keyboard
  layout and the project requires a dedicated virtual display for it.

No application is declared fully compatible from launch alone.
