# VT conformance — audit and fixes

Base: `1f96863`. Fixes: `bab15c0` (7 defects), `29ea4d5` (parser ESC),
`a238152` (OSC 8 prune amortization, performance).

## Implemented and verified (tests in izar-core)

CSI/OSC/DCS/ESC parsing (bounded: 128 B CSI, 4 KiB strings, 32 params);
chunk-split invariance (proptest vs scalar oracle, exhaustive short
partitions, fuzz target in `crates/izar-core/fuzz`); SGR semicolon and
colon forms incl. 256-colour and truecolor, underline styles/colours;
DECSET/DECRST modes 1, 6, 7, 25, 47, 1000–1004, 1006, 1016, 1049, 2004,
2026; DECSC/DECRC; origin mode; vertical margins; autowrap + delayed
wrap; ICH/DCH/IL/DL/ECH/REP; tabs; alternate screen; bracketed-paste
framing; focus-report gating (mode 1004); mouse mode state; Kitty
keyboard stacks (push/pop/set/query) and modifyOtherKeys state;
DSR 5/6, DECPR (?6n), DA1, DA2, XTVERSION, window-size queries
(14t/16t/18t), XTGETTCAP (TN/Co/RGB/Tc), DECRQSS for margins and cursor
style; OSC 0/2 title, OSC 8, OSC 52 write-only (reads denied by design,
no reply is ever generated), OSC 133 A–D; wide cells, grapheme clusters
(ZWJ, regional indicators, skin tones, Hangul jamo), resize reflow
incl. scrollback.

## Defects reproduced and fixed in this campaign

| # | Defect | Reproduction (bytes → expected) | Fix |
| --- | --- | --- | --- |
| 1 | Bracketed paste passed ESC raw | `a ESC[201~ ESC[31m evil` terminates bracket early and injects | ESC stripped in bracketed mode |
| 2 | BEL detached combining marks | `e BEL U+0301` → bare `e` | BEL no longer clears last-printed |
| 3 | DECSC ignored charset/origin/autowrap | `ESC(0 ESC7 ESC(B ESC8 q` printed `q` not `─` | SavedCursor extended |
| 4 | Mode 47 erased alternate (1047 semantics) | `?47h HELLO ?47l ?47h` → blank | 47 preserves, 1047 clears, 1049 clears+saves |
| 5 | Alternate delayed wrap lost on resize | 4×2 `?47h ABCD`, resize 8×2, `E` overwrote `D` | Per-screen wrap preserved/reflowed |
| 6 | Backwards word/line selection truncated words | anchor right/focus left gave `o bar b` | Endpoints ordered before expansion |
| 7 | Rejected OSC 8 URI extended previous link; id map leaked across RIS | invalid UTF-8 URI kept old link | Rejected URI ends link; ids pruned to referenced set (RIS + at cap, amortized `a238152`) |
| 8 | Third ESC intermediate leaked final byte as text | `ESC(((8` printed `8` | New `EscapeIgnore` parser state drops whole sequence |

Each defect has a named regression test in `crates/izar-core`
(`bracketed_paste_strips_escape_*`, `bell_does_not_detach_*`,
`decsc_restores_charset_and_origin_mode`,
`mode_47_preserves_alternate_content_*`,
`alternate_pending_wrap_survives_a_geometry_resize`,
`backwards_word_and_line_selection_cover_whole_words`,
`osc8_rejected_uri_ends_the_current_link_*`,
`hyperlink_at_line_tracks_content_scrolled_into_history`,
`third_escape_intermediate_drops_the_sequence_*`).
All 8 (incl. the parser-adjacent hyperlink line test) failed before the
fix and pass after; the campaign proptest case that exposed the RIS
scrollback interaction is persisted in
`crates/izar-core/proptest-regressions/terminal/campaign.txt`.

## Still missing or partial (not claimed)

- Horizontal margins: DECLRMM (?69) and `CSI Pl;Pr s` unimplemented;
  `CSI s` always means save-cursor. UNVERIFIED against any app.
- DECALN (`ESC #8`), double-width/height lines (`#3`–`#6`), G2/G3
  designation/invocation, soft reset (`CSI !p`), tertiary DA (`CSI =c`),
  DSR 15–19/24: MISSING.
- Sixel and APC (Kitty graphics) payloads are consumed and discarded;
  DCS passthrough (tmux) unimplemented.
- OSC 4/10/11/12 *set* forms are swallowed (query-only support);
  OSC 1 icon title unhandled.
- Mouse 1005 (UTF-8) and 1015 (urxvt) modes: no encoding path.
- Semicolon truecolor with colourspace id (`38;2;0;r;g;b`) is ambiguous
  against the widespread `38;2;r;g;b` form (next attribute would be
  misread as colour component). Current code reads the first component
  as R. Changing this without a cross-terminal reference corpus risks
  breaking the common form; left as PARTIAL and documented here.
- SGR blink (5/6), framed/encircled/overline (51–53), super/subscript
  (73–75): no flag bits exist; ignored.
- `?2027` grapheme-clustering toggle: clustering always on.
- vttest was not available in the environment; conformance evidence is
  the unit/proptest/fuzz suites above, not vttest. NOT RUN.
