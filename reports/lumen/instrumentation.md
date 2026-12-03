# GPU timestamp instrumentation

## Design

`GpuTimestamps` in `crates/aura-render/src/lib.rs` owns one
`VK_QUERY_TYPE_TIMESTAMP` pool:

- four queries per frame in flight: frame begin/end and render begin/end;
- two extra queries for the atlas transfer span;
- `timestampPeriod` converted to nanoseconds per tick;
- counters read through the `timestampValidBits` mask, so wraparound is
  handled with `wrapping_sub` before conversion;
- results read with `VK_QUERY_RESULT_64_BIT` and no
  `VK_QUERY_RESULT_WAIT_BIT`; `VK_NOT_READY` defers the read;
- a slot is only reset after its fence signaled, and a slot that was never
  submitted is never read;
- the query pool is destroyed with the renderer.

`hostQueryReset` is requested only when the device advertises it; profiling is
unavailable, not silently zero, when timestamp support is missing.

## Integration

- `Renderer` (WSI): opt-in through `AURA_GPU_PROFILE=1`; spans are folded into
  `AURA_PERF` as `gpu_frame`, `gpu_render` and `gpu_transfer`.
- `OffscreenRenderer`: `enable_gpu_profiling()` / `gpu_profile()` for the
  autopsy harness.
- Production default is off, so the frame path pays nothing when profiling is
  disabled.

## Tests

Unit tests cover tick-to-nanosecond conversion, 32-bit and 64-bit
wraparound, and the damage-redraw equivalence. The Vulkan validation layer
with synchronization validation was run against both the offscreen autopsy and
the live WSI terminal: **zero validation errors** after fixing the
query-reset lifecycle (an initial run found two real VUIDs:
`vkGetQueryPoolResults` on never-reset queries and `vkResetQueryPool` without
`hostQueryReset`).

## Limits

A timestamp interval is GPU time between two writes; it is not proof that all
shader units were busy, and it can include bubbles. Overlapping stages are
never summed as if they were independent.
