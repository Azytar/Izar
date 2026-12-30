#!/bin/bash
# Runs the real terminal on the live X display under a given load and keeps the
# raw AURA_PERF samples. Usage: wsi_run.sh <label> <binary> <load> <seconds>
set -u
label=$1; bin=$2; load=$3; secs=$4
out=${OUT:-benchmarks/final-light/results}
mkdir -p "$out"
log="$out/$label.log"
: > "$log"
env AURA_PERF=1 AURA_PERF_SAMPLES=1 AURA_GPU_PROFILE=1 ${EXTRA_ENV:-} "$bin" >> "$log" 2>&1 &
pid=$!
sleep 1.5
ptyfd=$(ls -l /proc/$pid/fd 2>/dev/null | awk '/ptmx/{print $9; exit}')
echo "pty master fd: $ptyfd"
win=""
# The window can take a moment to map; polling here removes the startup race
# that silently sent typed load to no client in earlier runs.
for _ in $(seq 1 100); do
  win=$(xdotool search --pid "$pid" 2>/dev/null | while read -r w; do
    xwininfo -id "$w" 2>/dev/null | grep -q 'Map State: IsViewable' && echo "$w"
  done | head -1)
  [ -n "$win" ] && break
  sleep 0.1
done
if [ -z "$win" ]; then
  echo "no mapped window; aborting" >&2
  kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
  exit 1
fi
# xdotool windowactivate needs a window manager; this session has none, so the
# real input focus is set directly.
if [ -n "${GEO:-}" ]; then
  # No window manager: resize the top-level window directly to match the B3
  # manifest geometry so the grid size is comparable.
  xdotool windowsize --sync "$win" ${GEO%x*} ${GEO#*x}
  sleep 0.5
fi
xdotool windowfocus --sync "$win" 2>/dev/null
sleep 0.5
case "$load" in
  tui) xdotool type --delay 0 "btop" ;;
  idle) : ;;
  scroll) xdotool type --delay 0 "seq 1 5000 | tail -n 60" ;;
  # A streaming command keeps the PTY drained; feeding the master directly
  # only fills the buffer while an idle shell is not reading it. It runs for
  # the whole measurement window so the load is sustained, not a burst.
  flood) xdotool type --delay 0 "timeout $((secs + 2)) sh -c 'while :; do seq 1 5000; done'" ;;
esac
if [ "$load" != idle ]; then
  xdotool key Return
fi
sleep "$secs"
if [ "$load" = tui ]; then xdotool key q; sleep 1; fi
kill -TERM "$pid" 2>/dev/null; wait "$pid" 2>/dev/null
echo "wrote $log"
