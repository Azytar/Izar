# FINAL LIGHT M4b: adversarial WSI harness

Real-X11 harness on the live display, no window manager. It drives the
renamed binary (`target/release/izar`) through the conditions that stress
the per-image damage journal, and checks each run for a clean exit and
live frame production:

| Case | Trigger | Expectation |
| --- | --- | --- |
| resize storm | `xdotool windowsize` repeatedly across many geometries | swapchain recreation invalidates the journal; every frame after is either a full redraw or a correct partial; process survives |
| font zoom while resizing | `ctrl+plus` / `ctrl+minus` between resizes | grid reflow changes every row; journal must fall back to full redraw |
| minimize / unmap / remap | iconify and restore the window | zero-size present (`VK_ERROR_OUT_OF_DATE_KHR` path), surface rebuild |
| out-of-date acquire | resize while frames are queued | acquire returns OUT_OF_DATE and the swapchain is recreated rather than drawn into |
| long idle | no input for 12 s (harness) | zero renders after the initial frames (no busy waiting) |
| flood during resize | sustained `seq` while resizing | no crash, no validation error, frames continue |
| kill during present | SIGTERM while flooding | clean shutdown, exit code 0 |

Result (2026-12-03, `benchmarks/final-light/scripts/wsi_adversarial.sh
target/release/izar`): **7/7 cases pass, 0 failures**. Every process exited
0 on SIGTERM, no log contains `VK_ERROR`, validation text or a panic, and
the long-idle case shows `render_calls=0` in its last window (an idle
terminal draws nothing). The resize storm, zoom reflow, unmap/remap,
resize-under-load and flood cases all recreate or invalidate the swapchain
without a crash or a stuck frame.

Note: the harness types into the focused window; the no-WM session requires
`xdotool windowfocus` (documented in `baseline.md`), and the script now
waits for the mapped window before typing so a startup race cannot be
mistaken for a terminal stall.
