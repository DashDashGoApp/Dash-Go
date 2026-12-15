# dashgo-kiosk — the Dash-Go 2.0.0 native kiosk

`dashgo-kiosk` is a pure-Rust X11 client that paints the Dash-Go display without a browser engine.
It is launched by `kiosk.sh` inside the Dash-Go X session and talks to the unchanged Go server over
HTTP/JSON and SSE on `127.0.0.1:8090` only. The 1.5.26 browser display (surf/WebKitGTK) stays
installed as the automatic fallback. Deliberate differences from 1.5.26 are listed in
[`docs/Dash-Go_2.0.0_Quirks.md`](docs/Dash-Go_2.0.0_Quirks.md).

| path | what |
|---|---|
| `src/render/` | display-list painter (tiny-skia + swash + resvg): boxes, gradients, borders, radii, blurred shadows, WebKit-matched glyph placement, inline SVG; damage diff and partial repaint; exact fast compositing (`fast.rs`, byte-identical to the tiny-skia pipelines) |
| `src/layout/` | the 1.5.26 layout rules ported from the web UI (calendar grid, span bars, agenda, day timeline, sidebar, on-screen keyboard, Dashboard Control) |
| `src/scene_build/` | builds each surface's display list from the server data with the shipped paint tables |
| `src/kiosk/` | the live frame loop: data refresh, touch routing, popups, apps, the hang beacon and the one-time import of 1.5.x browser state |
| `src/x11.rs` | x11rb connection: override-redirect fullscreen window, MIT-SHM present with a PutImage fallback, XI2 touch |
| `fixtures/visual/styles_*.json`, `fixtures/themes/` | runtime paint tables, installed as `~/dashboard/kiosk-data/` |
| `fixtures/layout/`, `goldens/`, `tests/` | layout recordings, per-architecture frame digests and the test suite |
| `tests/size_guard.rs` | ≤ 400 lines per non-generated `.rs` file (same rule as the Go server) |

## Build and test

```sh
cd app/kiosk
cargo build --release --target aarch64-unknown-linux-musl     # static, rust-lld only (.cargo/config.toml)
DASHGO_KIOSK_FONTS=/path/to/fonts cargo test                   # fonts: DMMono-500, LibreFranklin-400/600/700/800, DejaVu Sans/Sans Mono (+Bold)
```

Timings (release build — `cargo test` keeps overflow checks on, which defeats vectorization):

```sh
DASHGO_KIOSK_FONTS=... DASHGO_KIOSK_BENCH_N=50 cargo test --release --test bench -- --ignored --nocapture --test-threads=1
cargo test --release --target aarch64-unknown-linux-musl --test bench --no-run   # then copy + run with DASHGO_KIOSK_ROOT on the device
```

Fonts are not in the repo; the installer downloads them (OFL). Font-dependent tests fail loudly without them.

**WebKit parity captures are not in the published source.** The parity suite compares the native
display lists with display lists captured from the 1.5.26 web UI in WebKitGTK 2.52.6
(`fixtures/visual/scenes/`, about 108 MB). Those captures, and the capture and device tooling that
produces them, are kept in the maintainer's development tree. Without them `build.rs` leaves
`cfg(dashgo_scenes)` unset: the parity tests that read the captures are compiled out, cargo prints
one warning saying so, and every other test runs. The shipped kiosk never reads the captures.

Cross-built test binaries run on the device or a 32-bit-capable host with `DASHGO_KIOSK_ROOT=<copied crate dir>`.
`DASHGO_KIOSK_BLESS=1` records missing digests/references — only for an intended frame change, never in CI.

Never enable x11rb's `allow-unsafe-code` feature: it links libxcb and breaks the rust-lld-only five-arch build.

## Supervision on the device

`dashboard-lite-session.sh` → `kiosk.sh` → `dashgo-kiosk`. The frame loop touches a 5 s beacon
(`$XDG_RUNTIME_DIR/dashgo-kiosk.alive`); `kiosk.sh`'s watchdog kills a child whose beacon is more
than 20 s stale (logging a two-sample per-thread `/proc` snapshot first — state, CPU, wchan — as
`WATCHDOG snapshot#` lines in `logs/kiosk.log`) and counts a strike; 3 strikes in 24 h for one binary
hand the display to the web runtime. Runtime state: `cache/kiosk-runtime-status.json`. Event log
(`SCENE`, `MSG`, `DATA`, `ACTION`, `FADEPROF`, `STATS`): `logs/openbox-session.log`; `logs/kiosk.log`
is the supervisor's.

## Diagnostic environment knobs (evidence only — all off by default)

| knob | effect |
|---|---|
| `DASHGO_KIOSK_STATS_MS=<ms>` | periodic `STATS` line (frames, CPU, RSS, HWM) |
| `DASHGO_KIOSK_FADE_PROF=1` | one `FADEPROF` line per message fade (steps, per-step eval/paint/present) |
| `DASHGO_KIOSK_FADE_LEGACY=1` | force the pre-P2.1 uncached fade path (A/B only) |
| `DASHGO_KIOSK_EVMAP_PROF=1` | per-phase event-map timeline (request, bytes, decode, pickup, present) |
| `DASHGO_KIOSK_EVMAP_CACHE=0` | disable the per-location map cache (FX24 A-side) |
| `DASHGO_KIOSK_EVMAP_POLL=1` | disable the self-pipe wake; pick map answers up on the 100 ms poll only (FX24 A-side) |
| `DASHGO_KIOSK_STATE_DIR` / `DASHGO_KIOSK_ALIVE_FILE` | redirect rotator state / the hang beacon (tests, side-by-side sessions) |

`dashgo-kiosk evmap-probe` times the event-map path headless against a running server without touching
the live panel.
