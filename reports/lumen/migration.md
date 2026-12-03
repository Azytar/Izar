# Identity migration (Aura -> Izar)

Not completed. The repository still builds the `aura` binary from the
`aura-*` crates, uses `AURA_*` environment variables, `~/.config/aura` and the
`AURA Terminal` WM_CLASS. No rename was attempted partially, because a partial
rename is worse than none: it breaks configuration lookup, WM rules and
scripts at the same time.

Concrete prerequisites for a safe migration, none of which is a graphics
blocker:

- rename the six crates and the workspace members, then the binary and
  `WM_CLASS`;
- keep `~/.config/aura` as a documented fallback while preferring
  `~/.config/izar`, without deleting personal files;
- keep the historical changelog and license references;
- update desktop entry, scripts, tests, CI and docs;
- verify `izar --version`, `--help`, startup, config, PTY, clipboard, X11,
  Vulkan and the full suite.

The migration remains the largest outstanding deliverable.
