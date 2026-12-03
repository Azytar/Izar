# Limitations

- Offscreen `gpu_frame` includes a full-image readback copy that the swapchain
  path does not perform. Only `gpu_render` is comparable with WSI GPU time.
- Timestamp intervals are GPU intervals, not occupancy; they can contain
  bubbles.
- The damage prototype lives in the offscreen renderer. It proves the cost
  model and pixel equivalence, not a swapchain implementation.
- R2 depends on swapchain content preservation, which Vulkan does not
  guarantee; it needs a capability probe and a full-redraw fallback.
- The live WSI measurement used one workload (PTY flood, mailbox) and one
  window size; it is not a full benchmark matrix.
- The 60 s idle result does not extend to one hour, and no soak was run.
- Present observability and optical latency are unverified.
- `AURA_GPU_PROFILE` is opt-in; all GPU numbers were taken with it enabled.
  The host timing overhead of the queries was not separately measured, but
  the queries are disabled by default in production.
- The identity migration is not done.
