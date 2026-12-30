# PULSAR baseline lock (M0)

Date: 2026-12-04. Branch `engineering/izar-pulsar` created from the QUASAR
head `d1e1bab` on `engineering/izar-quasar`. QUASAR stays intact on its own
branch as a reproducible reference (B0). Nothing is pushed.

## Environment (verified this session)

| item | value |
| --- | --- |
| CPU | AMD Ryzen 3 3250U, 2 cores / 4 threads, AVX2/FMA |
| GPU | AMD Radeon Vega 3 (RADV RAVEN2, GFX9/ GCN), integrated, UMA |
| Vulkan | instance/device 1.4.363 |
| Driver | Mesa 26.3.1, RADV |
| Validation layer | `VK_LAYER_KHRONOS_validation` 1.4.363 (explicit layer installed) |
| rustc / cargo | 1.100.0 |
| glslc | shaderc 2026.4 (Vulkan 1.4.363 headers) |
| Display | Xorg `:0` (owner session), private Xvfb for suites |
| Temperature at start | 57-64 C (guard 80 C) |

## Build identity

- `cargo build --release --locked` at `d1e1bab` reproduced the certified
  QUASAR binary: `sha256 769cb30bbdee1929e291185af6cfd2a6fc1fa2ac2d293725242eccf156cb80de`,
  matching `reports/quasar/acceptance.json`. The inherited tree is
  bit-identical to the certified candidate.
- Note: the inherited directive's partial hash `eb81bdc3…` does not match
  this binary; the QUASAR report's full hash is the one that reproduces.

## Baseline reproduction (B0), `gpu_autopsy`, 1920x1080, 174x41, font 18px, RADV

| metric | historical | reproduced |
| --- | ---: | ---: |
| G07 full glyph grid | 917 us | 920.5 / 918.1 us |
| G10 glyphs + backgrounds | 2026 us | 2027.5 / 2028.0 us |
| G00 minimum submission | 19.2 us | 19.0 us |
| G03 solid background (clear) | 90.2 us | 90.4 us |
| damage 10% | 224 us | 221.0 us |
| damage 1% / one cell | 87 us | 89.4 / 86.9 us |
| dense backgrounds 25% / 100% | 1422 / 2028 us | 1264.5 (G04) / 2028 (G10) |

Every critical historical figure reproduces within noise on the first
run. G04 (cell backgrounds only) is 1264.5 us, not 1422; that historical
figure was measured at 25% painted cells (`bg_matrix`), a different
workload than G04's full distinct-colour grid, so they are not comparable
directly (see `glyph_autopsy.md`).

## Instance count

The full 1080p grid is 174x41 = **7134 cells**, and each cell is exactly
one text instance (`cmd_draw(4, instances)`), so the directive's 7134
glyph instances is exact for this uniform corpus (one glyph per cell).
Ligatures or wide cells can change glyph *count* but not instance count;
the instance count is one per cell by construction.

## Host state

The host was shared: Firefox was running throughout. A stray `yes`
flood (96% of one core for 2h+, a leak from the QUASAR session) was
present at the start and was terminated with the owner's approval
before any measurement. The owner's concurrent `vanta` release build
(2 cores) was NOT stopped and is declared as contention: GPU-span
measurements are less sensitive to it, CPU numbers are labelled shared.
