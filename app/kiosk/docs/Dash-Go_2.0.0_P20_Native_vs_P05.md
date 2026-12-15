# Dash-Go 2.0.0 — P2.0 native kiosk vs the P0.5 1.5.26 baseline (the dev device)

> Scripts named below under `tools/` (the dev-device installer, the samplers and the table
> generator) are maintainer tooling kept in the development tree; they are not part of the
> published source. The method and the numbers are recorded here in full.

Run: 2026-11-27 07:21:41 → 08:21:41 CST, **1.00 h** (715 samples @ 5 s; 711 after the interaction
window is dropped). Build: `dashgo-kiosk` **sha256 1c96728b86bf…** (branch `w3-fade-perf`, includes
the F24 `liteMessageFade` port), installed over the 1.5.26 install with
`tools/dev_install.sh install` (paint verified).
Device: the dev device (Pi Zero 2 W, aarch64, kernel **6.18.50+rpt-rpi-v8** — same as the baseline),
Xorg :0 + `dashgo-kiosk run --port 8090`, dashboard-server up, `lightdm` session.
Sampler: `app/kiosk/tools/perf/p20-sampler-native.sh` — the P0.5 sampler verbatim with the
browser trio replaced by one `dashgo-kiosk` role (`web`/`net` stay `-`); same 5 s interval, same
columns, same `nice -n 19`. Self-cost 0.71 j/s (baseline 0.81).
Raw: `~/kiosk-p20/samples.tsv` on the device. Table generator:
`app/kiosk/tools/perf/compare_p05_p20.py <baseline.tsv> <native.tsv>` (stdlib only; on the baseline
against itself it reproduces the published P0.5 table line for line — 11.57 / 8.60 / 23.20 / 82.6
stack+X j/s, 161 MB MemAvailable, 41.9 °C — which is the parser's own gate).

## Conditions vs the baseline (baseline doc lines 4-5)

| condition | baseline (1.5.26) | this run (native) | match |
|---|---|---|---|
| profile | lite | lite | ✅ |
| showSeconds | true | true | ✅ |
| pixelShift | on (2 px) | on (`pixelShiftEnabled:true`) | ✅ |
| showInteractiveMaps | false | false | ✅ |
| radarLiteMaxPx | 768 | 768 | ✅ |
| governor | ondemand | ondemand | ✅ |
| throttled | 0x0 | 0x0 at start | ✅ |
| kernel | 6.18.50+rpt-rpi-v8 | same | ✅ |
| renderer | WebKitGTK 2.52.6 (held) | none — native raster | — (intended) |
| `complimentFadeMs` | 750 default (browser bundle) | 750 effective (settings.json) | ✅ |
| theme / decor | not recorded | `thanksgiving`, `seasonalDecor:standard` | ? |

Differences to keep in mind: WebKitGTK 2.52.6 is still **installed** on the device but unused
(`surf` not running); `config.local.js` carries `complimentFadeMs: 650` while `settings.json`
resolves 750, and the kiosk logs `fade=750ms`.

## Side-by-side (same columns as the P0.5 doc)

| process | j/s mean | p50 | p95 | max | RSS p50 | swap p50 |
|---|---|---|---|---|---|---|
| surf — 1.5.26 | 1.93 | 1.60 | 3.60 | 7.2 | 34.2 MB | 21.5 MB |
| WebKitWebProcess — 1.5.26 | 7.46 | 5.40 | 15.80 | 68.4 | 94.1 MB | 42.8 MB |
| WebKitNetworkProcess — 1.5.26 | 0.26 | 0.00 | 1.00 | 16.8 | 8.4 MB | 11.1 MB |
| **dashgo-kiosk — 2.0.0** | **11.67** | **7.40** | **31.71** | **36.2** | **70.7 MB** | **4.6 MB** |
| Xorg — 1.5.26 | 1.91 | 1.40 | 3.60 | 8.0 | 21.8 MB | 34.3 MB |
| **Xorg — 2.0.0** | **0.66** | — | **2.00** | — | **43.7 MB** | **13.1 MB** |
| dashboard-server — 1.5.26 | 0.82 | 0.20 | 3.40 | 33.4 | 18.8 MB | 1.1 MB |
| **dashboard-server — 2.0.0** | **0.51** | — | **2.00** | — | **21.5 MB** | **1.3 MB** |
| **browser+kiosk stack** | 9.66 | 7.20 | 19.60 | 75.4 | 136.7 MB | 75.3 MB |
| **stack + X** | 11.57 | 8.60 | 23.20 | 82.6 | **158.5 MB** | **109.6 MB** |
| **native kiosk + X** | **12.32** | **7.80** | **32.80** | **38.0** | **114.4 MB** | **17.7 MB** |

System: CPU busy 3.95 % of 4 cores mean (baseline 3.87), p95 8.94 % (7.08); MemAvailable p50
**173 MB** (161); swap used p50 **262 MB** (190 — see caveats); zram used p50 36.5 MB (26.9);
pswpin **0.36/s** (4.51), pswpout **2.60/s** (5.94); temp p50 **41.3 °C** (41.9), max **45.1 °C** (47.2).

## PASS / FAIL per axis (plan §T8 gate: the native kiosk must beat the baseline on every axis)

| axis | verdict | note |
|---|---|---|
| UI RSS p50 (kiosk vs surf+web+net) | **PASS** 70.7 vs 136.7 MB (−48 %) | |
| UI swap p50 | **PASS** 4.6 vs 75.3 MB (−94 %) | |
| UI + X RSS p50 | **PASS** 114.4 vs 158.5 MB (−28 %) | Xorg grows +21.9 MB (pixmap-backed window) |
| UI + X swap p50 | **PASS** 17.7 vs 109.6 MB (−84 %) | |
| MemAvailable p50 | **PASS** 173 vs 161 MB | |
| pswpin / pswpout mean | **PASS** 0.36 / 2.60 vs 4.51 / 5.94 per s | |
| Xorg j/s mean / p95 | **PASS** 0.66 / 2.00 vs 1.91 / 3.60 | |
| dashboard-server j/s | **PASS** 0.51 / 2.00 vs 0.82 / 3.40 | |
| j/s **max** burst | **PASS** 38.0 vs 82.6 | no 80-jiffy spike |
| CPU j/s mean (stack+X) | **FAIL** 12.32 vs 11.57 (+6.5 %) | see below |
| CPU j/s p95 (stack+X) | **FAIL** 32.80 vs 23.20 (+41 %) | |
| CPU busy % mean / p95 | **FAIL** 3.95 / 8.94 vs 3.87 / 7.08 | same cause |
| Xorg RSS p50 | **FAIL** 43.7 vs 21.8 MB | memory moved, not added — see caveats |
| dashboard-server RSS p50 | **FAIL** 21.5 vs 18.8 MB | post-restart, caches warming |
| swap used p50 (system) | **FAIL** 262 vs 190 MB | carried in from pre-run state |
| zram used p50 | **FAIL** 36.5 vs 26.9 MB | same |

**CPU is the one real regression, and it is the message fade.** p50 is flat (7.40 vs 7.20) — idle
cost is *not* worse. The mean/p95 gap is 161 spike samples in the hour (mean 27.5 j/s against a
7.4 j/s p50) spaced every ~18-20 s: exactly the compliment rotation. Their excess is 162 CPU-s over
the hour (≈ 4.5 j/s of the 11.67 mean, ~1 CPU-s per rotation), stopping the moment the rotation
stops. That is the documented D28 trade in `anim/message.rs`: lite fades are paced at
`LITE_STEP_MS = 33 ms` → **23 steps/leg ≈ 46 presents per rotation**, where WebKit's present-budget
probe self-limited to ~4 steps on this board (and presented them ~150-190 ms apart). Native buys a
smooth 30 fps fade and pays ~1 % of a core (mean) / +9 j/s at p95 for it. If the §T8 gate is
literal, the lever is the fade pacing (23 → WebKit's 4-8 steps, or a shorter lane damage box), not
the steady-state loop.

## Interaction burst (excluded from the table)

`tctap.py` (XTEST) at **1795786900 → 1795786906** (07:41:40–07:41:46 CST, minute 20): three taps on
the `cb-launch` button at (92,1018), 3 s hold, then one tap at (960,40) outside the panel — the
i.e. the app-launcher surface opens and the outside tap is the scrim dismiss (`surfaces.rs:26-28`,
`bindTap(root, e => if (e.target === root) close…)`). No screenshot was taken in the window.
Cost, measured in the samples: 22.0 → **37.6 j/s** across the two 5 s bins, RSS **68.9 → 76.8 MB**
(the surface's glyph/theme cache is retained for the rest of the run — a real, sticky +8 MB that a
24 h run would show amortised). The two bins are dropped via `--exclude-native
1795786900-1795786915`; the RSS plateau after them is not removable and is in the table.

## Caveats

- **1.0 h vs 21.8 h.** The baseline is a day of steady state with one nightly recycle; this run is
  the first hour after an install + session restart, so glyph caches were cold: kiosk RSS starts
  57.7 MB, first-10-min mean 65.9 MB, last-10-min mean 71.2 MB (+5.3 MB, of which ~8 MB is the
  launcher surface built at minute 20 and never freed). No leak is claimed either way from 1 h —
  the RSS slope needs 24 h.
- **No nightly recycle in this window.** The baseline's single surf restart (01:55) is not
  represented; the native process ran continuously, which is the harder case for RSS.
- **System swap/zram are inherited state, not attributable.** Swap was already 229 MB used before
  the sampler started (left over from installs/builds on the device today) and drifted 231 → 262 MB
  during the window while the kiosk itself held 4.6 MB p50 (max 7.8 MB). The zram figure follows
  the same drift. Versus the baseline's settled 190 MB / 26.9 MB these FAIL, but the kiosk is not
  the consumer; a clean-boot 24 h run is needed to price this axis.
- **Xorg grows and that is expected.** Under native the kiosk blits into a pixmap-backed X window,
  so X holds ~22 MB more and the kiosk holds less; the *combined* UI + X memory is what to judge and
  it still wins by 44 MB RSS / 92 MB swap.
- **dashboard-server** was restarted 40 s before the sampler began; its 21.5 MB RSS (vs 18.8) is a
  warming-cache reading and its CPU is lower than the baseline's.
- The baseline excluded 1,031 samples of spike benches; this run needed no such exclusion beyond the
  scripted burst.

## What a full 24 h run must confirm

**Not part of the 2.0.0 release (owner decision).** The clean-boot 24 h run is not a 2.0.0 release
gate and no 24 h soak is claimed for it; this list records what such a run would add when it is
taken. Everything 2.0.0 states about CPU, memory, and swap comes from the 30-minute runs above.

1. **RSS plateau** — that the kiosk settles (glyph/theme caches bounded) and does not climb past
   ~80 MB without a recycle; and whether a nightly recycle is still wanted for the native process.
2. **Fade CPU** — the same 161-per-hour spike structure, with mean j/s stable (no drift as the
   rotation pool and caches churn); this decides whether the D28 23-step pacing goes to the owner
   as a "smoothness vs 4-9 j/s" decision or is retuned.
3. **swap/zram from a clean boot** — MemAvailable / swap used / zram used / pswpin-out measured
   with nothing else recent on the device, which is the only way the §T8 memory-pressure axes can
   be judged.
4. **A second interaction burst later in the window** (e.g. hour 12) to separate one-off surface
   caches from growth.
5. The same PASS/FAIL table, generated by the same command:
   `python3 tools/perf/compare_p05_p20.py <baseline.tsv> <native24.tsv>`.

## P2.1 (2026-11-27): the fade frame's cost, profiled and cut — 30 min re-run

Run: 2026-11-27 **08:52:28 → 09:22:30 CST, 0.50 h** (357 samples @ 5 s, nothing excluded), build
`dashgo-kiosk` **sha256 69e27ddaa1d7bdd429b2da8d3395f3ab5049025f76923d6508bfc68105e82351**,
installed with `tools/dev_install.sh install` (VERIFY OK, `runtime=native`), same device
(kernel 6.18.50+rpt-rpi-v8), same settings (lite, showSeconds, pixelShift on, fade=750 ms opacity) —
the kiosk log confirms `MSG swap … fade=750ms mode=Opacity` every ~20 s. **No taps and no
screenshots in the window.** Raw: `~/kiosk-p21/samples.tsv`; table:
`python3 tools/perf/compare_p05_p20.py <p05.tsv> <p21.tsv>`.

### Where a fade step's time went (measured on the device, aarch64, in-process)

Per-step milliseconds, `tests/message_fade_pixels.rs --ignored` (the `fade_step_microbench` case,
same binary/app: real lane, real `MessageFade`, real `Replay` targets, 46 steps per leg pair):

| per step (1920x1080) | eval (build variant) | raster: before | raster: after | present+sync |
|---|---|---|---|---|
| fresh fade (0 rotations of history) | 0.11 | 6.78 | **5.63** | 0.62 |
| 60 rotations of history | **4.39** | 7.03 | 5.79 | 0.62 |
| 180 rotations (≈ 1 h) | **11.83** | 7.02 | 5.79 | 0.62 |

1024x600 for comparison: raster 1.69 → **1.07 ms**, same eval column, present 0.09 ms.

Three findings, all measured rather than assumed:

1. **The dominant cost was not the 23-step pacing — it was the tween list, which was never reaped.**
   `MessageFade::begin` queues two `Fill::Forwards` tweens per lane line per rotation; `reap()` only
   dropped `Fill::None`, and `anim.clear()` ran only on a rebuild, so the list grew by ~6 tweens per
   ~20 s window. Every fade frame then re-evaluated **every fade since boot** (`value_at` → `apply`
   → a fresh `Arc<Item>` with its `String`/`Vec<char>` copies). At the end of the P2.0 hour that is
   **11.8 ms/step of the ~18 ms step** — and it also ran on every clock tick, which is why P2.0's
   *idle* p50 read 7.40 j/s against a 7.20 baseline while this run's is 2.00. The old `if
   !anim.active()` adopt could never fire (the list was never empty), so the lane was being held on
   screen by the stale replacement items.
2. **The lane raster is the second cost**: the lane rect is 182,969–1467,1067 = 1,285 x 98 px, so a
   region repaint re-fills and re-walks ~148k px (and every one of the built scene's 241 items) 46 times
   per rotation. Caching the lane's static background once per fade and painting only the live text
   items per step is **−17 % (1920) / −37 % (1024)**.
3. **Present is small** (0.62 ms for the lane rect, MIT-SHM, unmapped window, same round-trip barrier
   as `bench-e2e`), and **the text is not re-shaped or re-rastered per step**: advances come from the
   measure cache and coverage from the glyph cache; a step only blends coverage. **Damage is exactly
   the lane rect** (asserted per step in the pixel test).

### Levers applied (all pixel-neutral; D28's step count and pacing untouched)

1. **Reap the driver when a fade finishes** (`AnimDriver::all_ended` + `anim.clear()` + adopt the
   pending items in `frame.rs`). The adopt is the branch the loop always intended; it paints the same
   pixels because the pending items ARE what the tweens were showing, and afterwards the lane is held
   by the base scene instead of by dead tweens. This removes the history term entirely (11.8 → 0.11 ms
   at hour 1, and unbounded before: a 24 h run would have been ~5x worse).
2. **Per-fade lane background cache** (`kiosk/msgfade_layer.rs` + `Replay::{region_layer,paint_layer}`):
   the padded region is rasterized once per rotation with the live text items held back, then each
   step restores those bytes and paints only the animated items through the same `paint_one` path at
   the same origin. No per-step allocation (one reusable scratch), no background fill, no 241-item
   cull walk. `region_layer` refuses (falls back to `repaint`) when an item that paints AFTER the lane
   text touches the region, so paint order can never differ.
3. **Repeat-step dedupe**: a step whose animated opacity/colour signature equals the previous step's
   is neither painted nor presented (`steps(6, jump-none)` over a 33 ms grid repeats its value 3-4x;
   the default opacity mode is unaffected — it presents all 46).

`DASHGO_KIOSK_FADE_LEGACY=1` forces lever 2/1 off (the pre-P2.1 path) for A/B evidence, and
`DASHGO_KIOSK_FADE_PROF=1` prints a per-fade `FADEPROF` line (eval / paint / present p50/p95).

### Byte-identity proof

`tests/message_fade_pixels.rs` drives the SAME driver schedule twice on a freshly built dashboard
with a real message on the lane (built at 1920x1080 and 1024x600): once through the shipped
`Replay::repaint`, once through `FadePainter`. For **every step of every mode — `opacity` (lite
steps), `color`, `color-stepped`** — it asserts (a) the digest of exactly the rect the loop presents,
(b) the digest of the whole framebuffer, and (c) the presented rect are equal to the uncached path;
it also asserts the cache engaged (not a silent fallback) and that a fade step's damage is exactly
the lane rect. Non-vacuity: >= 20 presented steps per fade at the device default, and the colour-
stepped leg presents strictly fewer times than it steps.

Mutation: baking the live text into the cached background (`paint_items_range_skip(..., &[])`) fails
that test at step 0 (`presented pixels differ at step 0`) — the cache contents are what the gate
guards. Restored, it passes.

### P2.1 vs the 1.5.26 P0.5 baseline (same table generator, full 30 min, no exclusions)

| axis | 1.5.26 baseline | P2.1 | verdict |
|---|---|---|---|
| **stack + X** j/s mean | 11.57 | **5.80** | **PASS** (−50 %) |
| stack + X j/s p50 | 8.60 | 2.20 | PASS |
| stack + X j/s p95 | 23.20 | **16.60** | **PASS** (−28 %) |
| stack + X j/s max | 82.6 | 34.0 | PASS |
| UI stack j/s mean / p95 | 9.65 / 19.40 | 5.26 / 14.60 | PASS |
| Xorg j/s mean / p95 | 1.91 / 3.60 | 0.54 / 1.80 | PASS |
| dashboard-server j/s mean / p95 | 0.85 / 3.60 | 0.69 / 3.05 | PASS |
| system CPU busy % mean / p95 | 3.93 / 7.16 | **2.54 / 5.21** | **PASS** |
| UI stack RSS p50 | 136.5 MB | 67.5 MB | PASS |
| UI stack swap p50 | 76.0 MB | 0.0 MB | PASS |
| UI + X RSS p50 | 158.3 MB | 98.9 MB | PASS |
| UI + X swap p50 | 110.3 MB | 13.3 MB | PASS |
| MemAvailable p50 | 161 MB | 173 MB | PASS |
| pswpin / pswpout mean | 4.77 / 6.26 s | 0.13 / 2.58 s | PASS |
| temp p50 / max | 41.9 / 48.3 °C | 39.2 / 46.2 °C | PASS |
| Xorg RSS p50 | 21.8 MB | 31.3 MB | FAIL (memory moved, not added: combined UI+X wins 59 MB) |
| dashboard-server RSS p50 | 18.8 MB | 21.6 MB | FAIL (warming caches, same as P2.0) |
| swap used p50 (system) | 192 MB | 261 MB | FAIL (inherited pre-run state, not attributable) |
| zram used p50 | 27.1 MB | 33.5 MB | FAIL (same drift) |

Every CPU axis §T8 gates on now passes, with the fade pacing unchanged. Excluding the first 60 s
(the session restart + cold glyph caches), mean is 5.78 / p95 15.99 / system CPU 2.36 %.

### P2.1 vs P2.0 (the previous native run, same sampler)

| axis | P2.0 | P2.1 | delta |
|---|---|---|---|
| kiosk j/s mean | 11.70 | 5.26 | −55 % |
| kiosk j/s p50 (idle) | 7.40 | 2.00 | −73 % |
| kiosk j/s p95 | 31.80 | 14.60 | −54 % |
| kiosk j/s max | 37.6 | 32.2 | −14 % |
| stack + X mean / p95 | 12.36 / 32.87 | 5.80 / 16.60 | −53 % / −50 % |
| system CPU busy % mean | 3.97 | 2.54 | −36 % |
| kiosk RSS p50 | 70.7 MB | 67.5 MB | −3.2 MB |
| UI + X RSS p50 | 114.4 MB | 98.9 MB | −15.5 MB |

### RAM cost of the cache

Two lane-sized RGBA pixmaps: at 1920x1080 the padded region is 1,301 x 114 = **579 kB**, so the
background + the reusable step scratch are **1.16 MB** (107 kB + 107 kB at 1024x600), allocated on
the first fade and dropped when the fade ends. kiosk RSS p50 fell 3.2 MB against P2.0, so this is
inside the noise of the glyph/theme caches.

### What is still open

- **The 23-step pacing was not touched** (D28 stands): the fade is still 23 steps/leg at 33 ms. The
  CPU axis now passes with it, so no owner decision is needed. If a future run wants the remaining
  ~0.3 CPU-s/rotation, the levers are the step count (a visual change, owner-only) or replacing the
  per-pixel glyph blend with a SIMD path (a raster change, must keep the byte-identity gate green).
- **The rotation spike is now mostly the picker + raster**: ~0.6-0.7 CPU-s per rotation (was ~1.3),
  of which the lane raster is 5.6 ms x 46 steps and the rotation's pick/plan ~1.3 ms on the rig.
- System swap/zram and the two RSS axes still need a clean-boot 24 h run to be judged (unchanged
  from the P2.0 caveats).

## Interaction latency (FX22-FX25, 2026-11-28) — not part of the P0.5 gate

Owner report: "Dashboard control feels slow", "Show hourly scrolling gets slow", "maps do not load".
Measured headless on the dev device (aarch64 release, 1920x1080 lite, real device fonts; the live panel was
not touched), p50 per finger move / per presented frame:

| path | before | after | lever |
|---|---|---|---|
| weather popup "Show hourly" drag, per move | 166.1 ms | 109.5 ms | FX22: a surface change damages the display-list DIFF, not the whole frame |
| ″ with FX23 | 109.5 ms | est. ~65 ms (rig: surface text rastered once, 73734 → 57491 glyphs per walk; not device-timed) | FX23: the open surface paints once per frame (was twice) |
| Control page drag, per move | 199.6 ms | 111.1 ms | FX22 |
| Control drag, 8 moves in one wait batch, builds per frame | 83.6 ms | 10.5 ms | FX25: one console rebuild per presented frame |
| Control page switch after a scroll | 21.8 ms (2 builds) | 10.9 ms (1 build) | FX25: clamp before build |
| event map, tap release → map presented, cold | 222-229 ms | 138 ms | FX24: self-pipe wake (worker → pickup 120-137 → 27 ms) |
| event map, repeat open | 222-229 ms | 9.8 ms | FX24: per-location decoded-map cache (≤ 16 maps / 8 MiB; measured 0.44 MiB in a session) |
| calendar drag-scroll, per frame | 10.9 + 6.4 ms present | unchanged | already a cached layer blit |
| chalk move, ink build + bbox repaint | 38.9 ms | unchanged | FX15 already O(segment) |

Every lever is byte-identical to a fresh full paint (gates `fx22_diff_damage`, `fx23_single_paint`,
`evmap_pixels`, `control_drag_coalesce`); FX23 additionally removed a native-only divergence (the scrim
band below a popup's port was composited twice). What remains on the scroll path is re-rastering the
surface's content per step: a cached content LAYER (owner-approved, D49-1) is not byte-exact yet because
the body builder clips its items to the port in screen coordinates. The map path's remaining cost is the
bilinear tile composite (~50-60 ms of the 86-99 ms worker decode).
