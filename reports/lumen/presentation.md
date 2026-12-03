# Presentation observability

Available on this stack: X11 present events in principle; `VK_KHR_present_id`
and `VK_KHR_present_wait` were not exercised; `VK_EXT_present_timing` and
`VK_GOOGLE_display_timing` support on RAVEN2 was not verified.

Measured: `vkQueuePresentKHR` return time (present_call p50 0.044 ms). This is
the cost of the call, not proof that a pixel reached the screen.

Distinguished in the design but not all measured: event generation, reactor
processing, terminal update, GPU preparation, submission, GPU completion,
present request, present return, observed presentation, optical change.

Presented frames are **UNVERIFIED**. Optical latency is **UNVERIFIED** and
would require external instrumentation. No present fence was treated as an
optical measurement. No present ID was invented for frames that were replaced
by MAILBOX.
