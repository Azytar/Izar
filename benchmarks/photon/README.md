# PHOTON benchmark lab

Reproducible measurements for OPERATION IZAR — PHOTON on the ASUS VivoBook
X412DAP (Ryzen 3 3250U, Radeon Vega 3, RADV/Mesa, Xorg/X11, 1920×1080 @ 60 Hz).

All GPU work runs exclusively, one measurement at a time. No frequency,
power profile, kernel, Mesa, Xorg or Maverick setting is modified.

## Build

```sh
cargo build --release --locked        # needs glslc on PATH
sha256sum target/release/aura
```

## Idle (no blink)

```sh
DISPLAY=:0 target/release/aura --config-file /tmp/opencode/izar-lab/config-noblink.toml
python3 /tmp/opencode/izar-lab/collect.py <pid> --seconds 60 --label photon-idle-60s
```

Expected: `vcsw=0 ivcsw=0 cpu_pct_of_core=0.000 gpu_ms=0.00`.

## PTY throughput (20 MB ASCII)

The child records its own completion, so the number does not depend on
reading the screen:

```sh
/tmp/opencode/izar-lab/flood_bench.sh fifo
/tmp/opencode/izar-lab/flood_bench.sh mailbox
```

## Interactive typing (AURA_PERF)

```sh
/tmp/opencode/izar-lab/type_bench.sh fifo
/tmp/opencode/izar-lab/type_bench.sh mailbox
```

`acquire`/`present_call` are host intervals around the Vulkan calls; they do
not confirm on-screen presentation.

## Correctness under validation

```sh
VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation \
VK_LAYER_VALIDATE_SYNC=1 cargo test -p aura-render --locked
```

Validation runs are never mixed with performance runs.

## Glyph cache

Covered by `cargo test -p aura-text`; the hot-corpus test asserts ≥99% hits
and zero redundant rasterizations via `Font::glyph_cache_stats()`.

## Hardware/software record

| Element | Value |
| --- | --- |
| CPU | AMD Ryzen 3 3250U, 2 cores / 4 threads |
| GPU | AMD Radeon Vega 3 (RADV RAVEN2), UMA |
| Vulkan loader | 1.4.363 |
| Mesa / driver | 26.3.1-arch1.3 / radv |
| Kernel | 7.3.4-x412dap-r2 |
| Display | Xorg :0, Maverick, 1920×1080 @ 60 Hz |
| SCLK during tests | 400 MHz (no profile forced) |
| Temperature | 46–56 °C (guard 80 °C, never approached) |

Raw logs live outside the checkout in `/tmp/opencode/izar-lab/`; only the
summarised results are committed.
