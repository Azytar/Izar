# QUASAR status

Date: 2026-12-04. Branch `engineering/izar-quasar`, created from the
HYPERNOVA head 4779c0a. Nothing is committed yet.

## Inherited evidence reconciled

- Release binary `target/release/izar` sha256 `ccc61e4e…02bbe`: matches
  `acceptance.json` and the artifact manifest.
- `artifacts-izar-hypernova.tar.gz` sha256 `8205085e…953c`: matches the
  manifest's recorded hash (bundle in `/tmp/hn/artifact`, outside the
  checkout).
- Campaign head 6348575: real commit.
- **Corrected claim:** `acceptance.json` records H-G07 (Vulkan validation)
  and H-G08 (synchronization validation) as `PASS_NO_LAYER_INSTALLED`.
  HYPERNOVA reported no layers installed. On this host
  `vulkan-validation-layers 1.4.363.1-1` *is* installed
  (`/usr/share/vulkan/explicit_layer.d/VkLayer_khronos_validation.json`,
  `VK_LAYER_KHRONOS_validation` 1.4.363). With no layer run the HYPERNOVA
  gate would be **BLOCKED**, not PASS (QUASAR section 06).
- **Now closed (QUASAR):** the full `aura-render` suite was run offscreen on
  the real RADV/Vega 3 device with `AURA_REQUIRE_GPU=1` and the Khronos
  validation layer, including synchronization validation
  (`khronos_validation.validate_sync`, via a layer settings file in
  `/tmp`, no system change): 70 tests pass, **0 validation errors and 0
  SYNC- (hazard) reports**. This covers the offscreen renderer paths, not
  the live WSI path, which still needs a display.
- H-G40 is PARTIAL in the HYPERNOVA report summary but
  `PASS_WITH_FINDINGS_CORRECTED` in `acceptance.json`. The resolution: the
  findings were corrected in the *documents*; no independent re-run of the
  raw measurements was done (`limitations.md`). Document audit and
  independent reproduction are different things and only the first holds.

## Orphaned laboratory processes (stopped this campaign)

27 orphaned `izar` processes (PPID=1, owner uid 1000, on Xvfb :57/:58,
deleted executables from the HYPERNOVA window) plus `Xvfb :57` and
`Xvfb :58`. Detail and attribution in `cleanup.md`. `Xorg :0` and every
process of the owner's session were left untouched.

## Environment

- AMD Ryzen 3 3250U (2C/4T, AVX2/FMA), Vega 3 GFX9 (RAVAN2), RADV, Xorg,
  Arch. Vulkan instance 1.4.363, glslc 1.4.363, rustc 1.100.0.
- Shared host: the owner's Firefox and `vanta` build ran during these
  measurements. Every CPU number is interleaved rounds with the minimum
  and median reported, never a single run.

## Control-event cost (Q2) - measured

New bench `crates/aura-core/benches/control_events.rs`: one control
sequence plus one printable byte, parser (syntax) and terminal core
(state) timed separately, 7 interleaved rounds, min/median in ns.

| sequence | core min | parser min |
| --- | ---: | ---: |
| SGR reset `\e[0m` | 234 | 79 |
| SGR fg 256 `\e[38;5;12m` | 301 | 139 |
| SGR truecolor fg | 324 | 183 |
| SGR multi `\e[1;4;31m` | 297 | 134 |
| CUP `\e[12;40H` | 219 | 104 |
| EL `\e[K` | 269 | 55 |
| DEC mode `\e[?25l` | ~180 | ~90 |

`perf record` (cycles:u, software profiling works at
`perf_event_paranoid=2` despite the directive's default prohibition - no
kernel setting was changed) on the bench attributes: parser
`advance_byte` 14.6%, `feed_spans` 12.5%, parser closure 11% (~38% parser
syntax in total), then `Grid::reset_row_with_blank` 6.4%,
`erase_range_in_row` 4.7%, `Grid::scroll` 3.2%, `Row::new` 1.6%,
`Terminal::dispatch` 5.4%, `Terminal::sgr` 1.8%.

### Change integrated so far

- `Sidecar::clear_range` now checks whether the slice actually holds
  metadata before clearing and trimming (was: unconditional loop plus
  `trim`). All 133 aura-core tests pass. Effect is small and inside the
  host noise on this machine; it removes a per-erase scan of empty
  sidecars, not a dominant cost.

## What is not done

The campaign's delivery gates (Q-G47..Q-G56) require a full workspace
verification, the X11 suites on the release binary, an artifact bundle and
an independent audit. Those have not been executed in this session.
