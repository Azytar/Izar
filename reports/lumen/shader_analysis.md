# Shader analysis

Not completed this session. What the measurements say about the shaders:

- the background path is the largest single cost (about 3.0 ms for per-cell
  backgrounds at 1080p, about 3.75 ms with glyphs on top), so hypotheses S01
  (region backgrounds instead of per-cell quads), S02 (merge contiguous
  background runs) and S08 (separate opaque and transparent regions) are the
  most promising;
- the full glyph grid adds about 840 us over the clear, so S09 (glyph
  overdraw) and S10 (fragment shader simplification) are secondary but real;
- the dense background mode already exists and is selected when more than a
  quarter of the cells are painted; the measurement shows it is still
  expensive, so the dense shader's per-fragment work is itself the target.

No shader was modified. ACO register/spill inspection was not performed.
