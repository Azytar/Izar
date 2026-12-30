# Fontconfig and Unicode — audit and implementation

## Before (base `1f96863`)

Fontconfig was not consulted at all. Family resolution walked four
hardcoded directories matching by filename stem only, silently
substituted a default font for missing families/paths, hard-failed on
proportional faces, and shipped fixed fallback candidates covering
only CJK, colour emoji, symbols and DejaVu. Arabic, Hebrew, Devanagari
and similar scripts rendered `.notdef` unless the user configured
`[font.fallback]` by hand.

## Implemented (`c5f06f4`)

- `fontconfig` crate (0.11, `dlopen` feature) resolves families and
  styles through the system Fontconfig at runtime — aliases and user
  rules honoured, no link-time dependency, directory walk retained as
  fallback when libfontconfig is unavailable.
- Explicit path families must exist; a missing path is an error naming
  it, never a silent substitution. Empty families no longer
  substring-match every font.
- A proportional face resolved for a family name no longer fails
  startup: usable monospace defaults are tried next.
- Fontconfig face index honoured (TTC collections) for primary and
  on-demand fallback faces.
- On-demand charset fallback: when no configured/built-in face covers a
  cluster, Fontconfig is queried for the base codepoint; the face is
  loaded once, cached by codepoint and by path, bounded by the existing
  8-face budget. Any script Fontconfig has coverage for now works with
  zero configuration.
- Style faces resolve through Fontconfig when sibling discovery fails,
  accepted only when the face's actual weight/style attributes match.
- Emoji-presentation detection widened from FE0F/ZWJ to skin tones,
  regional-indicator pairs, keycap sequences and the U+1F000 block, so
  colour faces are preferred for those clusters even when the primary
  covers each scalar.

Tests (izar-text, 38 passing): charset fallback covers Arabic with no
configured fallbacks on this host (Noto Sans Arabic via Fontconfig);
empty/missing-path guards; proportional-family fallback; emoji
predicate cases. Five pre-existing tests hardcoded a Debian-only
DejaVu path that passed only via the old silent substitution on this
Arch host; they now resolve dynamically or verify the fixture stem.

## Still partial (not claimed)

- No bidi: cells paint in logical order. Pure RTL and mixed-direction
  lines display in wrong visual order (shaping within a cluster is
  correct; copy-out stays logical).
- No cross-cell ligatures or joining: Arabic words composed of
  per-cell glyphs are shaped with run context but clipped to the
  cell/wide-pair; Latin `fi` across cells never ligates.
- No variable-font axes: default instance always used. Auto style
  discovery remains sibling-directory based (Fontconfig style lookup
  applies to explicit style configuration).
- Font files are not watched: replacing a .ttf needs a config reload
  or restart. No DPI scaling (size is typographic pixels).
- Subpixel antialiasing: not implemented (independent optional work,
  as specified). No pixel-level font comparison images were produced;
  GPU readback tests in izar-render cover glyph rendering generally.
