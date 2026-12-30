# HYPERNOVA Phase IX: ultra-low latency

Date: 2026-12-04. Branch `engineering/izar-hypernova`. Measured on the
dedicated Xvfb `:58` (1280x800, software X11, no DRI3, so RADV cannot present
there) with the release binary and `IZAR_PERF=1`, reading the instrumented
intervals from `crates/aura-app/src/perf.rs`: `input_to_present` (X11 key event
to present), `pty_to_present` (first PTY byte of a burst to present),
`frame_total` and `present_call`.

## Measured

Keypress burst (120 `xdotool key a` events at 50/s, 120 Hz cap), p50/p95:

| stage | p50 | p95 |
| --- | --- | --- |
| `input_to_present` | 5.48 ms | 11.65 ms |
| `frame_total` | 5.45 ms | 11.97 ms |
| `present_call` | 5.40 ms | 11.51 ms |

PTY trickle (one line every 5 or 20 ms, 120 Hz and 1000 Hz caps):

| case | `pty_to_present` p50 | `present_call` p50 |
| --- | --- | --- |
| 20 ms trickle, 120 Hz | 9.66 ms | 9.43 ms |
| 20 ms trickle, 1000 Hz | 9.64 ms | 9.42 ms |
| 5 ms trickle, 120 Hz | 9.35 ms | 6.85 ms |
| 5 ms trickle, 1000 Hz | 7.09 ms | 6.84 ms |

## Reading

In every case the interval is dominated by `present_call`: the X11 software
swapchain blocks inside `queue_present` for 5-9 ms (73% of the interval in
the 5 ms/120 Hz case, more in the others). The app-side
work between the event and the submit (parse, prepare, record) is the
difference, ~0.08 ms for input and ~0.2 ms for PTY output at the higher rate.
Raising the cap from 120 Hz to 1000 Hz changes the PTY case (9.35 -> 7.09 ms
p50) because a frame can be submitted as soon as it is ready instead of
waiting for the next cap slot; the input case is already limited by present,
not by pacing.

The renderer never sleeps waiting for the GPU: the frame fence is waited with
a zero timeout and a not-ready result defers the frame, returning the loop to
X11/PTY service (`crates/aura-render/src/lib.rs`). Synchronized output is
honoured (the frame pacer is suspended while the application holds it).

## Limitation

These absolute numbers are Xvfb-bound. On the real display the inherited
LUMEN acceptance measured `present_call` p50 0.044 ms and
`wsi_gpu_frame` p50 0.668 ms on RADV; with present that cheap the same
app-side work (~0.1 ms) dominates instead. This session cannot open the real
display without interrupting the owner's graphical session, so the real-WSI
figure is quoted, not re-measured.

## Verdict for Phase IX

No latency work is proposed. The event-to-present path spends <0.1 ms in
Izar's own code at p50 (the p95 difference is ~0.14 ms); the rest is the
presentation engine. The zero-timeout fence
and the deferred-frame path already keep the loop responsive, and
synchronized output already defers frames the application asked to hold.
