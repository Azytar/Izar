# Identity migration (Aura -> Izar)

Completed in this campaign, on `engineering/izar-final-light`.

## Renamed

| Surface | Before | After |
|---|---|---|
| Binary (`crates/aura-app`) | `aura` | `izar` |
| X11 WM_CLASS res_name | `aura` | `izar` |
| Default window class | `AURA Terminal` | `IZAR Terminal` |
| Desktop entry (Name/Exec/TryExec) | `AURA Terminal` / `aura` | `IZAR Terminal` / `izar` |
| Config directory | `~/.config/aura` | `~/.config/izar` |
| Environment flags | `AURA_PERF`, `AURA_PERF_SAMPLES`, `AURA_GPU_PROFILE`, `AURA_DEBUG_KEYBOARD`, `AURA_DAMAGE` | `IZAR_PERF`, ... (legacy `AURA_*` still read) |
| Perf output prefix | `aura perf:` / `aura perf-sample:` | `izar perf:` / `izar perf-sample:` |
| CLI text, error prefix, Vulkan app name | `aura ...` | `izar ...` |
| Test harness config dirs | `$XDG_CONFIG_HOME/aura` | `$XDG_CONFIG_HOME/izar` |
| Docs and scripts binary path | `target/release/aura` | `target/release/izar` |

## Compatibility

- `IZAR_*` takes precedence; when it is unset the pre-rename `AURA_*`
  spelling is read, so existing scripts keep working (`perf::flag`).
- On first run `~/.config/aura/config.toml` (and its imported files) is
  copied once to `~/.config/izar/config.toml` if the target does not exist
  and the legacy file validates. The legacy directory is never modified or
  deleted. Covered by `legacy_config_migrates_once_and_is_never_modified`.
- `tests/x11_diagnostics.py` parses the new `izar perf:` prefix; the legacy
  `AURA_PERF` variable it sets still drives the flag.

## Kept as historical names

- The six crate names (`aura-core`, `aura-pty`, `aura-text`, `aura-render`,
  `aura-config`, `aura-app`) and the project directory: crate renames are a
  separate, larger change with no user-visible effect.
- `CHANGELOG.md` history, license, and past campaign reports.
- The terminal-bench adapter `kind = "aura"` (a harness identifier, not the
  product name).

## Verified

`izar --version`, `--help`, `--check-config`, `--print-config`, config
migration test, workspace tests, clippy `-D warnings`, release build.
