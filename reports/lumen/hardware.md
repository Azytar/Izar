# Hardware (verified)

| Element | Value |
| --- | --- |
| Machine | ASUS VivoBook X412DAP |
| CPU | AMD Ryzen 3 3250U, 2 cores / 4 threads, 1.4-3.5 GHz |
| GPU | AMD Radeon Vega 3 (RADV RAVEN2, GFX9, GCN), UMA |
| Vulkan | loader 1.4.363, RADV Mesa 26.3.1 |
| Kernel | 7.3.4-x412dap-r2 |
| Display | Xorg :0, 1920x1080 @ 60 Hz, Maverick |
| SCLK | 400 MHz during the recorded runs (no profile forced) |
| Temperature | 51 C (guard 80 C) |
| Memory | 9.7 GiB RAM, no dedicated VRAM |

These values were read from `lscpu`, `vulkaninfo`, `glxinfo`, `uname`,
`pp_dpm_sclk` and the amdgpu hwmon node in this session. No driver, kernel,
frequency, thermal limit or Xorg setting was modified.
