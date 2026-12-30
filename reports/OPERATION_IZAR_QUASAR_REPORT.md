# OPERATION IZAR - QUASAR (Campaign V, IGNITION)

Date: 2026-12-04. Platform: ASUS VivoBook X412DAP / Ryzen 3 3250U
(2C/4T, AVX2/FMA) / Radeon Vega 3 (GFX9, RAVEN2) / Arch / Xorg / RADV.
Branch `engineering/izar-quasar`, base HYPERNOVA head 4779c0a.
Candidate binary sha256
`769cb30bbdee1929e291185af6cfd2a6fc1fa2ac2d293725242eccf156cb80de`.

Verdict: **QUASAR_CERTIFIED_WITH_LIMITATIONS**.

## What QUASAR established

The prior campaign's evidence was first reconciled against the real
files: the binary hash, the artifact bundle and the campaign head all
checked out; H-G07/H-G08 were corrected from `PASS_NO_LAYER_INSTALLED`
to BLOCKED (no layer run existed); the 86 MiB grapheme history did not
reproduce (53 MiB).

Two opportunities were then taken from experiment to production:

1. **Dense backgrounds.** The cost model was confirmed: dense shading was
   dominated by per-fragment cell identification (integer divide plus cell
   buffer load), not fill rate. Production now draws one quad per cell and
   carries the cell as flat attributes. Dense render time fell from
   2534 us to 1422 us at 25% coverage and from 3140 us to 2028 us at
   100%, pixel-identical (0 differing pixels across 12 content types,
   geometry, damage and padding; core and synchronization validation
   clean). The sparse/dense threshold was re-measured around the new
   implementation: the crossover is ~22-23%, so the 25% threshold is
   kept.
2. **Grapheme storage.** `Sidecar<String>` became `Sidecar<Grapheme>`: a
   22-byte inline variant in the same 24-byte slot with a boxed fallback.
   Grapheme-heavy 10 000-row history fell from 53 MiB to 34 MiB (40 MiB
   target met) with ASCII history unchanged at 19 MiB, backed by a
   differential suite over storage boundaries, emoji, Indic, fragmented
   input, reflow, eviction and row teardown.

Secondary results: control-event cost decomposed (parser ~62 ns/event,
full core ~202-206 ns/event on the HYPERNOVA corpus; the 110 ns figure
is a different boundary); prepare unchanged at ~180-204 us p50 under a
flood; validation extended to real RADV/Xorg WSI in FIFO and MAILBOX with
zero errors and zero synchronization hazards.

## Not reached or not resolved

- Dense background 800 us and glyphs+backgrounds 1200 us targets; prepare
  150 us target; 30 MiB grapheme target.
- Control-event 70/40/25 ns targets (full core path).
- The X11 daily-use Ctrl+C flood case (bash shell): documented, not fixed.
- The independent audit did not complete (API budget limit), so Q-G52 is
  PARTIAL. It was an internal agent audit, not external certification.

All counts and states are in `reports/quasar/acceptance.json` (56 gates)
and each figure is in `reports/quasar/evidence.jsonl` (12 rows) with its
commit, environment, boundary and reproduction command.

## Verification of the tree

`cargo fmt --check`, `cargo check --workspace --all-targets --all-features
--locked`, `cargo clippy --workspace ... -D warnings`,
`cargo test --workspace --all-targets --all-features --locked` (on the GPU)
and `cargo build --release --locked` were run on the branch. The private
X11 suites are recorded per suite in `x11_suites.md` (7 pass, 4 fail,
4 skip).

## Where the next campaign would look

- The glyph pass (917 us at 1080p) is now a large share of the dense
  frame; its per-glyph cost was never the target of an experiment.
- The bash flood case needs a proper root cause.
- The independent audit should be completed on a fresh budget.
