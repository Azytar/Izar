# QUASAR laboratory cleanup

Date: 2026-12-04. Only orphans of the previous campaign's laboratory were
touched. `Xorg :0` and every process of the owner's session were not
signalled.

## Evidence gathered before signalling

For each candidate: PID, PPID (all 1 = orphaned), UID (1000 = owner),
DISPLAY from `/proc/<pid>/environ` (:57 or :58, never :0), start time
(2026-12-03 20:40 .. 2026-12-04 04:21), executable path (all `(deleted)`:
`/home/axiom/Proyectos/Aura/target/{release,debug}/izar` or
`/tmp/hn/target-opK/release/izar`), command line (bare `izar` or
`izar --config-file /tmp/tmp*/c.toml`), and state (sleeping, idle CPU).
`PPID=1` alone was not treated as proof; the display, executable and
start-time window together attribute them to the HYPERNOVA harness.

## Terminated

- `Xvfb :57` (pid 187196) and `Xvfb :58` (pid 192627).
- 27 orphaned `izar` processes on those displays (the directive's
  summary said six; the actual count was 27, all matching the same
  attribution).

Method: SIGTERM first, then verify; SIGKILL only if a process survives.

## Result

- SIGTERM: 4 of the 27 `izar` processes exited; `Xvfb :57` and `:58`
  exited on SIGTERM.
- The 23 survivors blocked SIGTERM (`SigBlk` includes signal 15) and were
  idle at 0% CPU (waiting on Vulkan fences / X sockets) with only zombie
  `[shell]` children. SIGKILL was applied to those 23 after the wait
  showed no other effect; `pgrep -x izar` then returned 0.
- No process on `:0` was signalled. `Xorg :0` is still running and
  `/tmp/.X11-unix` now contains only `X0`.

## Reproducible cleanup for new harnesses

Every harness QUASAR starts records its own children and displays in a
run directory (`reports/quasar/runs/<id>/pids`) and tears them down on
exit, including on failure. The teardown reads only that file, never
`pgrep`, so a stray name match can never reach a session process:
