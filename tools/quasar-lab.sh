#!/usr/bin/env bash
# QUASAR laboratory launcher with reproducible teardown.
#
# Starts a private Xvfb display, records exactly the PIDs it started in a
# run directory, runs the given command with DISPLAY set, and always tears
# down what it started (on success, failure, or a signal). It never kills
# by name, so it cannot reach the owner's session processes.
#
# Usage: quasar-lab.sh <run-dir> <command> [args...]
set -uo pipefail

run_dir=${1:?usage: quasar-lab.sh <run-dir> <command> [args...]}
shift
mkdir -p "$run_dir"
pids="$run_dir/pids"
: > "$pids"

# Pick a free display number without assuming :57/:58 are free.
display_num=$((90 + RANDOM % 20))
while [ -e "/tmp/.X11-unix/X$display_num" ]; do
    display_num=$((display_num + 1))
done

Xvfb ":$display_num" -screen 0 1280x800x24 -nolisten tcp >"$run_dir/xvfb.log" 2>&1 &
xvfb_pid=$!
echo "$xvfb_pid" >> "$pids"

for _ in $(seq 1 50); do
    [ -e "/tmp/.X11-unix/X$display_num" ] && break
    sleep 0.1
done

DISPLAY=":$display_num" "$@" >"$run_dir/stdout.log" 2>"$run_dir/stderr.log" &
cmd_pid=$!
echo "$cmd_pid" >> "$pids"

teardown() {
    # Kill only the PIDs this script recorded, children first.
    while read -r pid; do
        [ -n "$pid" ] || continue
        kill -TERM "$pid" 2>/dev/null
    done < <(tac "$pids")
    for _ in $(seq 1 30); do
        alive=0
        while read -r pid; do
            [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null && alive=1
        done < "$pids"
        [ "$alive" -eq 0 ] && break
        sleep 0.1
    done
    while read -r pid; do
        [ -n "$pid" ] || continue
        kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" 2>/dev/null
    done < <(tac "$pids")
    rm -f "/tmp/.X11-unix/X$display_num" 2>/dev/null || true
}
trap teardown EXIT INT TERM

wait "$cmd_pid"
status=$?
echo "command exit status: $status" >&2
exit "$status"
