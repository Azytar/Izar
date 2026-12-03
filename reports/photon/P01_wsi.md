# P01 — WSI Architecture

Owner: WSI architecture. Branch `engineering/izar-photon`, commit `6f668ba`.

## Question

Does any Vulkan WSI wait block the reactor, and can that be removed without
introducing busy waiting or losing terminal state?

## Audit (before)

`Renderer::render_with_timings` ran on the reactor thread with:

- `vkWaitForFences(..., u64::MAX)`
- `vkAcquireNextImageKHR(..., u64::MAX, semaphore, Fence::null())`
- `vkQueueSubmit2`
- `vkQueuePresentKHR`

The inherited report measured `acquire` p50 = 15.63 ms under FIFO, i.e. the
event loop stopped draining X11 and the PTY for a full vsync every frame.

Other potentially blocking calls were audited:

| Call | Where | Verdict |
| --- | --- | --- |
| `vkAcquireNextImageKHR` | per frame | fixed: zero timeout |
| `vkWaitForFences` | per frame | fixed: zero timeout |
| `vkQueuePresentKHR` | per frame | measured, not architecturally bounded |
| `vkDeviceWaitIdle` | swapchain recreation | bounded to resize/recreate |
| `vkQueueWaitIdle`/`vkDeviceWaitIdle` | shutdown/uploader | outside the per-frame path |
| pipeline/atlas creation | startup or font change | outside the steady path |

## Architectures considered

- **WSI-A (chosen): cooperative non-blocking acquire.** Zero-timeout fence
  wait and acquire; on `VK_TIMEOUT`/`VK_NOT_READY` the renderer returns a
  `deferred` timing and draws nothing. The pacer retries after one pacing
  interval (a timerfd wakeup), so the reactor sleeps in `epoll_wait` between
  attempts instead of spinning.
- **WSI-B (render worker):** guarantees isolation of every Vulkan call,
  including present, but requires snapshotting terminal state, a bounded
  channel, generation/coalescing and a shutdown protocol across ~2500 lines of
  reactor code. Not attempted in this campaign; high correctness risk for the
  evidence available.
- **WSI-C (hybrid):** WSI-A is the hybrid subset whose latency justified
  isolation. Present was measured rather than assumed.

## Change

`RenderTimings::deferred` is set when no image is available. `main` keeps the
damage pending and calls `FramePacer::defer`, which arms a bounded retry
instead of clearing the request. `FramePacer::suspend`/idle behaviour is
unchanged: with no damage there is no deadline and `epoll_wait` blocks
indefinitely.

A second, validation-driven change fixed the acquired-image barrier: its
`srcStageMask` is now `COLOR_ATTACHMENT_OUTPUT`, matching the stage where the
acquire semaphore is waited. Previously it was `NONE`, which the synchronization
validator flagged as a write-after-read hazard.

## Evidence

| Metric | B1 (inherited) | B2 (measured) |
| --- | ---: | ---: |
| acquire p50 FIFO | 15.63 ms | 0.024 ms |
| present_call p50 FIFO | — | 0.034 ms |
| 20 MB PTY FIFO | 4.62 s | 0.363 s |
| 20 MB PTY MAILBOX | 0.68 s | 0.362 s |
| Idle 60 s | 0 wakeups (10 s) | 0 wakeups |

## Verdict

- Reactor is no longer blocked on acquire/fence: **PASS** for those calls.
- `vkQueuePresentKHR` is measured fast (p50 0.034 ms) but is not
  architecturally guaranteed non-blocking without WSI-B: **PARTIAL**.
- No busy waiting: retries are timer-driven and only while damage is pending;
  idle is zero-wakeup: **PASS**.

## Remaining work

WSI-B with a bounded snapshot channel, or a present-completion notification
(`VK_KHR_present_wait` on a helper fd) to remove the last architectural
assumption. Adversarial delay injection under FIFO/MAILBOX is not yet
implemented.
