# Energy and frame pacing

Not measured: power, energy per workload, replaced frames. This machine
exposes no GPU power sensor through the files checked, and no external meter
was used.

Observed in the live PTY-flood run: 30 submitted frames in about 5 s (5.8
render calls/s) with MAILBOX. That is far below the 60 Hz display rate because
frames are coalesced while the PTY is drained, which is the intended
behaviour; it is not evidence about replaced-frame counts.

Idle: after startup, `render_calls/s` was 0.00 in every 5 s window for 60 s,
with no GPU samples. No fixed FPS floor was added. The frame pacer was not
changed.
