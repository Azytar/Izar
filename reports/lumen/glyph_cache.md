# Glyph cache

Inherited from PHOTON: 100% hot ASCII hit rate and zero redundant
rasterizations, with `glyph_cache_stats()` reporting requests, hits and
rasterizations.

LUMEN did not repeat the same experiment. It also did not yet extend the
certification to Unicode, CJK, wide cells, combining marks, box drawing,
ligatures, alternative fonts, emoji, eviction, atlas-full and resize. Those
remain open (gate L26 is therefore PARTIAL, not PASS).

The GPU autopsy adds a related data point: a full 1080p grid of already-cached
glyphs costs about 840 us of GPU time above the clear, so cache hits remove
rasterization but not the per-cell fragment cost.
