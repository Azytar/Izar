# IZAR documentation

[Build and run IZAR](../README.md#build-and-run) · [Release notes](../CHANGELOG.md) · [Contributing](../CONTRIBUTING.md)

## Using IZAR

| Task | Guide |
| --- | --- |
| Set fonts, colors, shortcuts and shell options | [Configuration](CONFIGURATION.md) and [complete TOML example](../example/config.toml) |
| Change clipboard permissions or open links | [Clipboard and links](CONFIGURATION.md#clipboard-and-links) |
| Understand font fallback, Braille and box drawing | [Cell graphics and font routing](CELL_GRAPHICS.md) |
| Diagnose startup problems | [Troubleshooting](../README.md#troubleshooting) |

## Developing IZAR

| Task | Guide |
| --- | --- |
| Follow data from the PTY to the renderer | [Architecture](ARCHITECTURE.md) |
| Run the workspace and X11 checks | [Verification](../CONTRIBUTING.md#verification) |
| Replay a failing input or fuzz the parser | [Property tests and fuzzing](TEST_CAMPAIGN.md) |
| Measure parser, font or renderer costs | [Measuring performance](PERFORMANCE.md) |
| Compare terminal emulators on X11 | [Terminal benchmarks](TERMINAL_BENCHMARKS.md) |
| Look up terminal protocols and other implementations | [Implementation references](TERMINAL_REFERENCES.md) |
