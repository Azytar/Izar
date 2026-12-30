# Contributing to IZAR

Start from `develop` and use the [build requirements](README.md#requirements).
The [architecture guide](docs/ARCHITECTURE.md) describes the six crates and
their dependencies. Keep changes focused and add a regression test for a bug
when possible.

## Verification

Run these commands from the repository root.

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features --locked
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --all-targets --all-features --locked -- --nocapture
cargo build --release --locked
```

For a parser-only change, start with `cargo test --locked -p izar-core`.
The [property tests](docs/TEST_CAMPAIGN.md) explain how to replay a failing
input and exercise the separate fuzz workspace.

### Vulkan and X11

Read test output for missing fonts, drivers and display prerequisites.
The offscreen tests can skip when Vulkan is unavailable. The
[Rust workflow](.github/workflows/rust.yml) uses Mesa Lavapipe, checks for
skips and runs native X11 tests on isolated Xvfb displays.

**Use a dedicated display.** Some tests change the keyboard layout, send
keystrokes or take focus. The X11 scripts use exit code 77 for a skip.

```sh
xvfb-run -a env IZAR_REQUIRE_GPU=1 IZAR_TEST_X11=1 cargo test --locked -p izar-render -- --nocapture
for suite in resize damage protocols daily_use; do
    xvfb-run -a -s '-screen 0 1920x1080x24 -nolisten tcp' \
        python3 "tests/x11_$suite.py" target/release/izar || exit $?
done
xvfb-run -a bash tests/e2e_shell_smoke.sh target/release/izar
```

The workflow lists X11 tools, fonts and packages for Ubuntu. For a physical
GPU test, record the driver, display server and workload. Software rendering
can verify output pixels but cannot establish physical display latency.

### Configuration and benchmarks

```sh
target/release/izar --config-file example/config.toml --check-config
target/release/izar --print-config | diff -u example/config.toml -
PYTHONDONTWRITEBYTECODE=1 python3 -m unittest discover -s tools/terminal-bench/tests -v
```

Keep generated reports, logs and machine-specific measurements outside Git.
Commit the smallest reproducible input for a regression. See the
[benchmark guide](docs/TERMINAL_BENCHMARKS.md) for recording and comparing runs.

## Commits and releases

Use a short imperative subject in the form `type(scope): summary`, for example
`fix(text): preserve the face index when matching a font collection`.
Explain observable effects, trade-offs and test coverage in the body when
they help a reviewer. Keep unrelated cleanup in separate commits.

Update the relevant guide and the unreleased section of the
[changelog](CHANGELOG.md) for user-visible changes. When preparing a version,
keep the six manifests, lockfiles, README, CLI and changelog in sync. Run
`cargo test --locked -p izar-app --test version_consistency` to verify the
version labels.

## Desktop icon

The launcher uses `crates/izar-app/assets/izar.svg`. X11 clients receive a
48 × 48 icon through `_NET_WM_ICON` even when IZAR runs directly from the build
directory. If you change the SVG, regenerate the embedded raster from the
repository root with Inkscape and ImageMagick 7.

```sh
assets=crates/izar-app/assets
inkscape "$assets/izar.svg" -w 48 --export-type=png --export-filename=- |
    magick png:- -depth 8 "BGRA:$assets/izar-48.bgra"
desktop-file-validate izar.desktop
```

The raw file must contain 9,216 bytes. The build checks the exact length.
Run the daily X11 suite to check the icon dimensions and default window class.
