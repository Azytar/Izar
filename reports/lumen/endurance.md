# Endurance

## 60 s idle - PASS (recorded)

239x63 terminal, shell sleeping, `AURA_PERF=1 AURA_GPU_PROFILE=1`, 65 s
timeout. After the startup frames (window map and one resize), every 5 s
window reported `render_calls/s=0.00` with no host or GPU samples. No
periodic wakeups, submissions or draw calls were observed in static idle.

## 300 s / 900 s / 3600 s - NOT RUN

The longer sleep periods were not executed. The 60 s result is not
extrapolated to one hour.

## Two-hour soak - NOT RUN

No 7200 s mixed-workload soak was executed, so resource growth, query slot
retention, swapchain retirement and long-term degradation are unverified.
The query pool is fixed-size (10 queries) and its slots are reused only after
their fence signals, but that is a design argument, not soak evidence.

Temperature during the recorded runs was 51 C, well under the 80 C guard.
