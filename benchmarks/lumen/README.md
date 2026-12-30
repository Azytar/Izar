# LUMEN benchmark lab

Reproducible GPU-cost experiments for OPERATION IZAR - LUMEN.

## Hardware

ASUS VivoBook X412DAP, AMD Ryzen 3 3250U (2 cores / 4 threads), AMD Radeon
Vega 3 (RADV RAVEN2, GFX9, UMA), 1920x1080 @ 60 Hz Xorg, Maverick. Mesa
26.3.1, Vulkan loader 1.4.363, kernel 7.3.4-x412dap-r2. SCLK 400 MHz, GPU
temperature 51 C during the recorded runs; no frequency or thermal setting was
changed.

## Workloads

- `gpu_autopsy` (offscreen): solid background, per-cell backgrounds, one
  glyph, one row, full grid, grid over backgrounds, cursor, selection, font
  sizes 12/18/24/32, and a scissored damage curve at 1080p.
- Live WSI: 239x63 terminal (about 1080p at 14 px) running `seq 1 200000`
  through the PTY with `present_mode = "mailbox"`.
- Idle: the same terminal with a shell that only sleeps; 60 s observation.

## Commands

```sh
# Offscreen GPU autopsy (no validation layers during measurement).
cargo run -p izar-render --release --example gpu_autopsy

# Live WSI GPU spans.
IZAR_PERF=1 IZAR_GPU_PROFILE=1 ./target/release/izar --config-file <config>

# Validation with synchronization validation (not a performance run).
VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation VK_LAYER_VALIDATE_SYNC=1 \
  IZAR_GPU_PROFILE=1 ./target/release/izar --config-file <config>
```

## Results

`results/` keeps the raw logs. `manifests/` pins the environment for each
recorded run. Offscreen spans isolate costs; only the live WSI log is evidence
of visible-window GPU time. The offscreen frame span includes a full-image
readback copy that the swapchain path does not perform, so compare its render
span, not its frame span, with WSI.
