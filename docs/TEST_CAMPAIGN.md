# Property tests and fuzzing

The test runner exercises the parser, grid, font cache and Vulkan renderer.
Use the quick profile to reproduce failures, then increase the number of
cases or replay an individual sequence.

## Running it

Run from the repository root with Rust, `glslc` and Vulkan 1.3 available.
The font required by the text and GPU tests is
`/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf`. Native tests also need
Python 3, X11, `xdotool`, `xdpyinfo`, `xwd`, ImageMagick `magick` and
`vulkaninfo`. Use a **dedicated** X server: existing keyboard suites change
its layout. Output defaults to `target/campaign/<profile>`.

```sh
python3 tests/campaign/run.py quick --gpu required
python3 tests/campaign/run.py extended --gpu required
python3 tests/campaign/run.py exhaustive --gpu required --triples
```

`--gpu off` explicitly excludes GPU/native stages. `--gpu local` reports
missing prerequisites (including the controlled text font) as omissions; `--gpu required` fails instead. A safety
deadline kills the stage's process group and records `INCOMPLETE`, never a
successful random budget. Each property uses a fixed case count, not time.
The default deadline is 600 seconds per stage; change `--safety-seconds` on
slower machines. Do not run native or mutation suites concurrently.

| Profile | Cases per property | Max actions | Initial/max generated grid | Max generated history | Shrink iterations |
| --- | ---: | ---: | --- | ---: | ---: |
| quick | 64 | 32 | 12×6 | 32 | 1,024 |
| extended | 2,048 | 96 | 24×12 | 128 | 4,096 |
| exhaustive | 4,096 | 128 | 32×16 | 256 | 8,192 |

There are three generated core properties and one text property. The focused
combining property always has three actions. Widths/heights can shrink to
one; zero resize requests must fail without any state change. History can
be zero. Selection coordinates clamp to the *current viewport*, an explicit
semantics that survives shrinking. Other invalid replay syntax fails loudly.
Main-screen reflow may discard content under storage limits: arbitrary
shrink/grow conservation is deliberately not asserted.

All profiles enumerate all 65,536 braille pairs. `--triples` additionally
checks all 16,777,216 triples, reusing one tiny core terminal. It does not
initialize Vulkan for each combination. The profile name describes its
budget; only these finite domains and the stated short partitions are
exhaustively enumerated.

Override budgets with `--cases`, `--actions`, `--width`, `--height`,
`--history`, `--shrink`, `--seed` (decimal or hexadecimal) and `--rng`
(`chacha` or `xorshift`). Absolute caps are 65,536 cases, 512 actions,
128×64 cells, 4,096 history rows and 65,536 shrink iterations. Individual
random byte actions have at most 32 bytes. Replay files are at most 512 KiB,
512 actions and 8,192 bytes per byte action. GPU image configurations are
fixed and bounded. Each failure overwrites a property/seed-specific artifact
instead of emitting a file for every shrink attempt.

Default seed: `1096110657` (`0x41555241`). Its encoding is four little-endian
u64 words `seed + i`, wrapping. ChaCha receives all 32 bytes; XorShift the
first 16. The manifest records the effective configuration, exact commands,
exit codes, durations, compiler, lockfile/font/source SHA-256 and base commit.
Tests read process environment; they never change global environment in
concurrent Rust tests. `proptest = 1.6.0` is pinned, development-only, with
`std` and without fork/timeouts. Cargo.lock pins transitive dependencies.

## Properties and their boundaries

- **State/fragmentation:** structured VT actions plus arbitrary bytes,
  Unicode, resize, viewport movement, history limits, selection and clearing.
  After every action: cursor/margins/dimensions, wide ownership, graphemes,
  hyperlinks, history/viewport, selection bounds and bounded external queues.
  Compare the entire private terminal state (both screens, parser, attributes,
  modes, title, replies, sidecars and effect queues) against byte-at-a-time
  and varying chunks with empty calls. Concatenate replies; drain queues at
  equivalent checkpoints. A common suffix visits alternate/main screens and
  requests replies to expose latent divergence. Existing deterministic
  screen-isolation and restoration tests remain in the workspace suite.
- **Independent ASCII model:** ordinary nonwrapping writes, ECH, EL, ICH,
  DCH, SU, SD, IL and DL with explicit CUP, default attributes and full-screen
  margins. A small Vec-based model specifies row contents using insertion,
  removal and slicing. It does not model Unicode, reflow or partial margins;
  those are checked by invariants and existing examples, not an independent
  full VT emulator.
- **Combining/resize:** append a combining acute before versus after a resize
  and compare grid/cursor. This metamorphic property found a stale coordinate.
- **Text:** controlled DejaVu font at 12/17/23 px, styles and shaping context;
  repeated lookup IDs/metadata, no second upload, finite/bounded metrics/UVs,
  upload lengths and fallback/metadata caps. Cache pressure is recoverable;
  existing deterministic atlas-saturation/rebuild tests exercise the full path.
- **Unicode:** width and segmentation dependencies both report Unicode 17.0.0.
  Samples distinguish ASCII/NBSP/thin/ideographic spaces; combining sequences,
  CJK, emoji ZWJ/tone/flag/VS, Hangul Jamo, Arabic and Devanagari, malformed
  and truncated UTF-8. This checks storage/fragmentation and shaping contracts,
  not full bidi support or a Unicode conformance suite. Graphemes are capped
  at 256 UTF-8 bytes. Parser limits: CSI 128 bytes/32 parameters, strings
  4,096 bytes. Directed cases cross string/grapheme limits.
- **Short partitions:** all partitions of each directed input of at most
  eight bytes, including UTF-8/control sequences. Longer corpus entries use
  directed chunks; generated streams compare whole, byte and variable chunks.
  This does not enumerate every possible eight-byte input.

Production history defaults to 10,000 rows; the campaign uses smaller explicit
limits to reach eviction often. Font atlases are 1024×1024 grayscale and RGBA,
with at most 65,536 metadata entries and eight fallback faces. Existing tests
exercise saturation, visible replacement and recovery. No production
inspection APIs or unsafe blocks were added for this campaign.

## Stable replay

```sh
IZAR_REPLAY="$PWD/tests/campaign/cases/combining-resize.case" \
  cargo test -p izar-core terminal::campaign::replay_cases --locked -- --nocapture
IZAR_REPLAY="$PWD/tests/campaign/cases/insert-wide-link.case" \
  cargo test -p izar-core terminal::campaign::replay_cases --locked -- --nocapture
```

The header is `IZAR-CASE 1`, followed by `property state|model|combining`
and `size WIDTH HEIGHT HISTORY`. Each subsequent line is an action:
`bytes HEX` (`-` means empty), `resize W H`, `view SIGNED_ROWS`, `limit N`,
`select ROW COL ROW COL`, `clear`, or `edit OP ROW COL N`.
Edit operations 0..8 are write/ECH/EL/ICH/DCH/SU/SD/IL/DL; counts are
`N+1`, writes use `a + N%26`, and edit coordinates wrap modulo the current
grid dimensions. Positive `view` scrolls up, negative down. Comments start
with `#`. Replay needs no random generation. Without `IZAR_REPLAY`, the
replay test loads all tracked `.case` files in sorted order.

Failures report property, first failing action, seed/settings and save a
shrunk concrete case. The runner checks that encoding/decoding reproduces
the failure before reporting it. `proptest-regressions` retains its seeds;
reduced cases live in [the regression corpus](../tests/campaign/cases).
The text format is `IZAR-TEXT-1 SIZE_INDEX BOLD ITALIC UTF8_HEX` (indices
0..2, booleans 0/1); replay via `IZAR_TEXT_REPLAY=path cargo test -p izar-text
campaign:: --locked -- --nocapture`.

## Rendering and evaluating the tests

The CPU braille oracle reads Unicode dot names (assignments unchanged
since Unicode 3.0; fixture generated using Python Unicode 14.0) and the
paper diagram `14/25/36/78`. It checks eight on/off witnesses and connected
component counts for every pattern in nine configurations: sizes 17/18/23,
spacing (0,0)/(1,3)/(16,32), offsets -32/+32 at valid bounds. It does not
use the shader's bit table. Witness failures save actual, sparse expected
(witness corrections over actual pixels) and diff PPM images; sparse
expectations do not claim a full independently rasterized image.

Existing GPU tests additionally assert box continuity, blocks/fractions/
quadrants, colors/inverse, cursor/selection/decorations, padding, spacing,
wide overwrites, atlas recovery and font rebuilds. Cached-atlas comparisons
allocate a new renderer **and Font** for the reference. Native X11 tests
compare dirty-row rendering against a separate fresh process, then repeat
after font zoom/reset. An independent required blue background pixel prevents
blank frames in both paths from vacuously passing. Frames use the same
controlled font/driver and compare exactly: no tolerance was increased.
Failures save expected/actual/diff PPMs.

## Mutation testing

Use a disposable clean checkout and an isolated X11 display. The script
temporarily modifies source and shader files. Avoid concurrent edits or builds.

```sh
python3 tests/campaign/mutations.py target/campaign/mutations
```

The script swaps Braille dots, leaves an invalid wide cell and skips dirty-row
updates in separate runs. Each mutation must trigger the expected assertion.
The runner restores the original files and repeats the tests.

## Instrumented fuzzing

Use a nightly Rust toolchain and `cargo-fuzz`. The separate fuzz workspace
checks state and replies across different input chunkings, interleaved with
resizes, viewport changes and selection. Keep new inputs under `target/`.
Promote reduced failures to regression cases after review.

```sh
mkdir -p target/campaign/fuzz-corpus
cp crates/izar-core/fuzz/corpus/vt_parser/* target/campaign/fuzz-corpus/
cargo +nightly fuzz run --fuzz-dir crates/izar-core/fuzz \
  vt_parser target/campaign/fuzz-corpus -- \
  -runs=10000 -max_len=8192 -timeout=5 -seed=1096110657
cargo fmt --manifest-path crates/izar-core/fuzz/Cargo.toml -- --check
cargo +nightly check \
  --manifest-path crates/izar-core/fuzz/Cargo.toml --locked
```
