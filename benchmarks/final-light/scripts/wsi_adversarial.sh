#!/bin/bash
# Adversarial WSI cases for the damage journal. Runs the real terminal on the
# live X display and exercises the conditions that invalidate per-image
# damage: resize storms, zoom reflow, unmap/remap, out-of-date acquire, long
# idle, flood during resize and SIGTERM during present.
# Usage: wsi_adversarial.sh <binary>
set -u
bin=${1:?binary}
out=${OUT:-benchmarks/final-light/results/wsi_adversarial}
mkdir -p "$out"
failures=0

start() { # <label> -> sets pid, win, log
  log="$out/$1.log"; : > "$log"
  env IZAR_PERF=1 IZAR_GPU_PROFILE=1 ${EXTRA_ENV:-} "$bin" >> "$log" 2>&1 &
  pid=$!
  win=""
  for _ in $(seq 1 100); do
    win=$(xdotool search --pid "$pid" 2>/dev/null | while read -r w; do
      xwininfo -id "$w" 2>/dev/null | grep -q 'Map State: IsViewable' && echo "$w"
    done | head -1)
    [ -n "$win" ] && break
    sleep 0.1
  done
  if [ -z "$win" ]; then echo "FAIL $1: no mapped window"; kill -TERM $pid; failures=$((failures+1)); return 1; fi
  xdotool windowfocus --sync "$win" 2>/dev/null
  sleep 0.5
}

check() { # <label> <expected-exit>
  wait $pid; code=$?
  if [ "$code" != "$2" ]; then echo "FAIL $1: exit $code (expected $2)"; failures=$((failures+1)); fi
  if grep -qi "validation\|VK_ERROR\|panic" "$log"; then echo "FAIL $1: error text in log"; failures=$((failures+1)); fi
}

# 1. Resize storm.
start resize-storm || exit 1
for g in 640x480 900x700 1280x720 800x600 1024x768 500x400 1440x900 700x500; do
  xdotool windowsize --sync "$win" ${g%x*} ${g#*x}; sleep 0.2
done
kill -TERM $pid; check resize-storm 0

# 2. Zoom while resizing (grid reflow changes every row).
start zoom-resize || exit 1
for _ in 1 2 3; do
  xdotool key ctrl+plus; xdotool windowsize --sync "$win" 800 600; sleep 0.3
  xdotool key ctrl+minus; xdotool windowsize --sync "$win" 1000 700; sleep 0.3
done
kill -TERM $pid; check zoom-resize 0

# 3. Unmap / remap (zero-size present and surface rebuild).
start unmap-remap || exit 1
xdotool windowunmap "$win"; sleep 0.7
xdotool windowmap "$win"; xdotool windowfocus --sync "$win"; sleep 0.7
kill -TERM $pid; check unmap-remap 0

# 4. Resize while frames are queued.
start out-of-date || exit 1
xdotool type --delay 0 "timeout 10 sh -c 'while :; do seq 1 2000; done'"; xdotool key Return
sleep 0.5
for g in 600x400 1300x800 700x450; do xdotool windowsize --sync "$win" ${g%x*} ${g#*x}; sleep 0.2; done
kill -TERM $pid; check out-of-date 0

# 5. Long idle: no renders after startup.
start long-idle || exit 1
sleep 12
renders=$(grep "render_calls=" "$log" | tail -1 | sed 's/.*render_calls=\([0-9]*\).*/\1/')
kill -TERM $pid; check long-idle 0
if [ "${renders:-x}" != 0 ]; then echo "FAIL long-idle: last window had $renders renders"; failures=$((failures+1)); fi

# 6. Flood during resize.
start flood-resize || exit 1
xdotool type --delay 0 "timeout 10 sh -c 'while :; do seq 1 5000; done'"; xdotool key Return
for g in 900x600 1200x800 700x500 1100x700; do xdotool windowsize --sync "$win" ${g%x*} ${g#*x}; sleep 0.4; done
kill -TERM $pid; check flood-resize 0

# 7. SIGTERM during present under flood.
start term-flood || exit 1
xdotool type --delay 0 "timeout 10 sh -c 'while :; do seq 1 5000; done'"; xdotool key Return
sleep 2
kill -TERM $pid; check term-flood 0

echo "failures: $failures"
exit $((failures > 0))
