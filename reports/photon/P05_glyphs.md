# P05 — Glyph Engine

Owner: glyph cache. Branch `engineering/izar-photon`.

## Change

`Font` now counts scalar-path requests, cache hits and rasterizations
(`glyph_cache_stats()`). Counters reset with the atlas, so they describe the
current cache generation. A hit is served from the front cache, the scalar
memo or the resident glyph table; a rasterization creates a new atlas entry.

## Evidence

`cargo test -p aura-text` runs `a_hot_ascii_corpus_is_served_from_the_glyph_cache`:

1. Cold pass over the ASCII corpus rasterizes each distinct glyph once.
2. Twenty further passes.
3. Asserts the rasterization count is unchanged (zero redundant work) and the
   hot-phase hit rate is ≥ 99 %.

Measured hot-phase hit rate: **100 %**, redundant rasterizations: **0**.

This is a synthetic hot corpus, not a full-session corpus; it proves the cache
does not re-rasterize resident glyphs, not that every real workload reaches
99 % (`P-G20` is therefore PARTIAL for real sessions, PASS for the corpus).

## Not done

Atlas R8/color split, instanced batching, geometry reuse by row, shaping-result
caching and per-cell allocation counts were not re-engineered. No measured
bottleneck justified them in this session, and the directive forbids
optimizing without a demonstrated bottleneck.
