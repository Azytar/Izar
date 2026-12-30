# Compatibility matrix — before → after

Legend: VERIFIED implemented+tested · PARTIAL restricted · BROKEN
reproduced defect · MISSING absent · UNVERIFIED no evidence.
Details in the per-campaign reports in this directory.

| Area | Before (`1f96863`) | After (this branch) |
| --- | --- | --- |
| VT parser chunk invariance, bounds | VERIFIED | VERIFIED (unchanged) |
| DECSC charset/origin/autowrap | BROKEN (`q` printed) | VERIFIED (`bab15c0`) |
| Bracketed-paste injection safety | BROKEN (raw ESC) | VERIFIED, ESC stripped |
| BEL + combining mark | BROKEN (detached) | VERIFIED |
| Alt screen 47 vs 1047 | BROKEN (47 cleared) | VERIFIED |
| Alt delayed wrap across resize | BROKEN (overwrites) | VERIFIED |
| Backwards word/line selection | BROKEN (truncated) | VERIFIED |
| OSC 8 id lifecycle | BROKEN (stale link, leak) | VERIFIED + amortized prune |
| ESC 3rd intermediate leak | BROKEN (final byte printed) | VERIFIED (`29ea4d5`) |
| Horizontal margins (DECLRMM) | MISSING | MISSING (documented) |
| Sixel / Kitty graphics / DCS passthrough | MISSING (discarded) | MISSING (documented) |
| OSC 4/10/11/12 set, DECALN, soft reset | MISSING | MISSING (documented) |
| Fontconfig family/style resolution | MISSING | VERIFIED (`c5f06f4`, dlopen + walk fallback) |
| Fallback for arbitrary scripts | PARTIAL (fixed candidates) | VERIFIED via charset query (budget-bound) |
| Bidi / cross-cell joining | MISSING | MISSING (documented) |
| XKB + dead keys + Compose | VERIFIED | VERIFIED (+ spacing accents, two-pass reads) |
| IME (XIM/IBus/Fcitx5) | MISSING | MISSING — BLOCKED (no IM in env) |
| X11 clipboard/selection/mouse/focus | VERIFIED (INCR-out only) | VERIFIED (unchanged) |
| OSC 8 click-to-open | PARTIAL (stored, inert) | VERIFIED Ctrl+click http/https/mailto (`8644880`) |
| OSC 52 write policy | VERIFIED (reads denied) | VERIFIED (unchanged) |
| Child-exit reaping with grandchild holding slave | BROKEN (stall) | VERIFIED SIGCHLD wake (`f2f52ee`) |
| Present-mode live reload | BROKEN (inert) | VERIFIED immediate recreate (`bd37d39`) |
| Native Wayland | MISSING | MISSING — BLOCKED (design recorded) |
| Vulkan validation layers in app | MISSING | PARTIAL (loader-forced run clean; in-app opt-in TODO) |
| GPU tests on RADV | VERIFIED here | VERIFIED here (27/27 under validation layer) |
| Rust CI | MISSING | MISSING (workflow is Python-harness only) |
| Real apps (tmux/nvim/vim/htop/less/fish/zellij) | UNVERIFIED | PARTIAL launch+render+clean-exit 7/7; deep interaction UNVERIFIED |
