# Cell graphics and font routing

IZAR draws borders, block elements and Braille dots from cell dimensions.
This keeps adjacent lines connected when the font, zoom or spacing changes.
The grid retains the original Unicode text for selection and copying.

## Geometry belongs to the renderer

Both renderer paths classify unadorned U+2800–U+28FF, U+2500–U+257F and
U+2580–U+259F as cell graphics. A high bit in the existing GPU glyph field tags
the codepoint. Ordinary atlas indices remain bounded to 16 bits. The text shader
draws a cell-sized quad and computes coverage from the actual cell stride.
There are no additional draw calls, GPU buffers, dependencies or per-graphic
atlas entries. The replacement glyph reservation remains in the shared atlas
policy.

- Braille uses Unicode's eight dot bits on a uniform 2x4 lattice. Centers are
  separated by exactly half a cell width and a quarter of its height, including
  across cell boundaries. Circle coverage is antialiased.
- Box drawing retains each arm's light, heavy or double weight, including mixed
  junctions, double corners, dashed strokes, arcs and diagonals. Stroke placement
  is snapped for crisp light lines and an open double-line gap on even strides.
  Junction endpoints include the crossing stroke's width so odd strides do not
  leave a half-covered center pixel.
- Blocks cover the entire stride, including configured letter/line spacing.
  Fractional edges retain pixel coverage on odd dimensions. Shaded blocks use
  a screen-aligned 2x2 pattern at 25%, 50% and 75% density. Quadrant masks retain
  their actual Unicode ordering.

Glyph offsets and synthetic font styles do not distort geometric characters.
Colors, inverse video, decorations, cursor behavior and selection still use the
existing passes. The original Unicode text stays in izar-core, so copying does
not return replacement characters or private encodings. A graphic with attached
combining marks follows the font shaping path rather than discarding the marks.

## Text faces and complete graphemes

The [font settings](CONFIGURATION.md#fonts-and-text) allow independent
bold, italic and bold-italic faces. An omitted family uses the primary family.
Fontconfig matches include the collection index, so different faces in one
file can occupy distinct cache entries. Explicit file paths
are accepted, and Italic/Oblique filenames are recognized. Invalid explicit
faces produce a startup diagnostic. Cell dimensions always use the primary
face. Font attributes prevent double emboldening or skewing a native style.
Synthetic styling supplies a requested style when the selected face lacks it.

Routing selects one face covering the whole grapheme
before Rustybuzz shapes it, preserving joining context and emoji ligatures.
ZWJ/ZWNJ, variation selectors and emoji tags are shaping controls, not required
cmap glyphs. Emoji presentation prefers a complete color face. Text presentation
keeps the primary face when it has coverage. Otherwise configured fallback
order is retained. If no face covers a cluster, its base character is retained
and unsupported pieces remain missing glyphs.

Shaped masks and RGBA images are composed with alpha-over and cached in the
appropriate atlas. COLR outlines are converted from Swash's premultiplied
channels to the straight alpha used by Vulkan's blend state; PNG emoji retain
their straight channels. Cache keys include the selected face, style, grapheme
and context. Raster input remains bounded to 256 bytes and 128 bytes of context
on each side, with at most 256 shaped glyphs, 1 MiB of intermediate images and a
512x512 final image. The cache allows eight fallback faces and three style faces.

## Sextant blocks

U+1FB00–U+1FB3B use a 2x3 rectangle grid, with Unicode subcells numbered
`12/34/56`. These are distinct from the 2x4 circular dots of Braille. Terminal
logos can mix sextants with full and half blocks. All three use the actual
cell stride, including letter/line spacing, without font fallback or glyph
offsets. Attached combining marks still use the text shaping path.

The sextant range omits space, full block, left half and right half because
those shapes already have earlier Unicode encodings. Filled subcell areas
are added before blending, preserving contiguous edges even when a cell's
height is not divisible by three. Colors and inverse video use the same
existing cell passes. Tests use independently named Unicode sextants to
check every pixel, and `tests/x11_sextants.py` checks native initial frames,
color updates and exact comparison with fresh rendering.

## Checking the renderer

The [cell graphics tests](../crates/izar-render/tests/cell_graphics_gpu.rs)
check the rendered pixels. The [text tests](../crates/izar-text/src/lib.rs)
exercise face selection and glyph caching. Read the output for missing fonts
before interpreting a passing run.

```sh
cargo test --locked -p izar-text -- --nocapture
cargo test --locked -p izar-render --test cell_graphics_gpu -- --nocapture
xvfb-run -a python3 tests/x11_sextants.py target/release/izar
```
