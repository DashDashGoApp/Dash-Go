# Dash-Go — Current State

**Dash-Go** is pronounced **“Dash Dash Go.”**

## Current release candidate

- **Version:** `2.1.1` (`app/VERSION`, `app/release/release.json`, `app/release/source-features.json`, and the browser cache busters carry `2.1.1`)
- **Track:** stable
- **Promotion basis:** a validated `2.1.1` source handoff. Stable promotion synchronizes release identity, public documentation, cache busters, the source-feature contract, and one consolidated stable changelog section.
- **Primary scope:** corrections: 12-hour event times on the native kiosk, calendar colors written with `#`, passwordless `sudo` in the installer, and prompt pickup of saved settings (see the 2.1.1 section of `CHANGELOG.md`). No server API changed.
- **Carried from 2.1.0:** Dashboard Control on the native kiosk, redesigned as sections and pages (see the 2.1.0 section of `CHANGELOG.md`). The server API gained two read-only status fields, total memory and total storage, and a PIN-protected read of the saved location (`GET /api/location`); everything else is unchanged.
- **Carried from 2.0.0:** the display runtime. The browser kiosk (surf/WebKitGTK) is replaced by the native `dashgo-kiosk` binary, which paints the same interface as 1.5.26, apart from the deliberate changes listed in `app/kiosk/docs/Dash-Go_2.0.0_Quirks.md`, from the unchanged Go server’s HTTP/JSON and SSE. The web runtime stays installed as the fallback. The interactive map moves from the Google Maps embed to the server-proxied OpenStreetMap tile layer. A hang watchdog and a three-failure-in-24-hours rule hand the display to the web runtime instead of leaving a frozen screen; Doctor, the post-update verifier, and the updater now read the native kiosk’s state. The deliberate differences and known gaps are in `app/kiosk/docs/Dash-Go_2.0.0_Quirks.md`; the device performance comparison is in `app/kiosk/docs/Dash-Go_2.0.0_P20_Native_vs_P05.md`.
- **Measured device result:** on the Pi Zero 2 W reference device at 1080p with the automatically detected low-memory runtime, the native kiosk uses about half the CPU of the 1.5.26 display, holds about half its display memory, and removes the display’s swap use. The measured numbers and the method are in `app/kiosk/docs/Dash-Go_2.0.0_P20_Native_vs_P05.md`. A 24-hour clean-boot run is not part of this release (owner decision); that document records what such a run would add.
- **Required release proof:** Dash-Go Local Builder must use the pinned Go toolchain, extract and validate this exact repository-ready source handoff, prove the source-feature contract and focused JSON v2 lane, run `go mod tidy -diff`, `go mod verify`, vet, tests, Linux race coverage, all browser and Chromium layout gates, regenerate and verify minified JavaScript and CSS bundles, build all five Linux targets plus the native kiosk binary for each target architecture and its paint tables, derive the binary-linked SPDX inventory, and pass installer, package, checksum, catalog, and final-archive validation before publication.
- **Physical stable proof:** on the Pi kiosk, verify the display runtime is native and stays native across a reboot and an update, that the four boring numbers (server RSS, display RSS, zram used, server CPU time) show no regression, and that the fallback, the watchdog, and the update path behave as documented.
- **Compatibility:** existing settings, calendars, private-calendar mappings, provider configuration and keys, local apps, display schedules, four-digit PINs, and the repository-ready source workflow remain compatible. A 1.5.x device upgrades in place; settings, calendars, and app data are preserved, and the message rotation state, message category preferences, and disabled weather sources are imported once from the old browser store.
- **Release size:** the bundle now carries the native kiosk for every supported architecture and its paint tables, so it is larger than 1.5.26’s. The installer’s free-space floor is twice the payload plus 64 MB.
- **Current release boundary:** this is a stable source handoff. It is not a deployable or published release until the local Builder completes the pinned-toolchain, generated-asset, browser, package, architecture, catalog, checksum, SBOM, and final-ZIP gates.

## Current published stable release

- **Version:** `2.1.0`
- **Track:** stable
- **Minimum upgrade version:** `1.4.0`
- **Status:** the published stable release, and the upgrade source for 2.1.1.
- **Official distribution model:** the [Dash-Go GitHub repository](https://github.com/DashDashGoApp/Dash-Go) and immutable GitHub Releases.
- **Release asset contract:** each published release provides a versioned installation bundle, public source archive, SPDX SBOM, and `SHA256SUMS`.

## 2.0.0 release scope

- **Native kiosk:** `dashgo-kiosk` replaces the surf/WebKitGTK display. Same layout, popups, apps, Dashboard Control cards, theme, and fonts as 1.5.26, held to per-scene pixel and geometry gates against WebKitGTK captures (`app/kiosk/tests/`; the captures stay in the maintainer's tree, so those gates compile out of the published source); deliberate differences are listed in `app/kiosk/docs/Dash-Go_2.0.0_Quirks.md`.
- **Runtime selection:** `DASH_KIOSK_RUNTIME`, then `kioskRuntime` in `config/config.local.js`, then `auto` — native when the binary and its paint tables are present, web otherwise. A fresh 2.0.0 install and a 1.5.x upgrade both resolve to native.
- **Fallback and watchdog:** one strike counter for start failures, crashes, and watchdog hangs, three inside 24 hours for the same binary → web display, remembered across reboots; a new binary retries native. A 5 s heartbeat with a 20 s grace and a 20 s staleness limit bounds a frozen frame loop to about 25 s worst-case detection.
- **Machine-readable runtime state:** `cache/kiosk-runtime-status.json`, read by Doctor, the installer’s display recycle, and the post-update verifier. The nightly surf restart is emitted only on the web runtime.
- **Maps:** the interactive map is the native OSM slippy map on `/api/map/tile`; the Google embed is gone from the native path, and the OpenStreetMap attribution is drawn on the stage.
- **Payload contract:** a 2.x release manifest must declare `"kioskRuntime": "native"` and name `bin/dashgo-kiosk`, a per-architecture kiosk binary, `kiosk-data/themes/basic_palette.json`, and `kiosk-data/visual/styles_<W>x<H>.json`. The installer refuses a 2.x bundle that does not.
- **Upgrade and rollback:** the payload may add paths; a rollback removes paths that did not exist before, so a 1.5.x rollback deletes the kiosk binary and its paint tables and restores the 1.5.26 launcher and web bundle. Imported native state under `$XDG_CACHE_HOME/dashgo` is inert to 1.5.x and is not re-imported.

## 1.5.25 stable scope

- **Clock tick:** timing re-anchors to the wall-clock second boundary every tick, unchanged glyphs are never rewritten, and the clock box is layout- and paint-contained with a fixed-width seconds cell, so each tick repaints the clock area only.
- **Recurring work:** the minute-level health and night-dim cycle leaves the footer pill and page transform untouched when nothing changed, and the sidebar scroll-edge fade uses a static gradient overlay instead of a re-rasterizing mask.
- **Message fade:** on a Pi Zero-class device the fade advances in steps sized by a one-shot present-budget probe, the text swap lands on the next clock tick, and the fade window stays inside one second — the same work as before at a fast present budget, never more.
- **Press and shadow cost:** radar, weather, and button presses use plain opacity instead of software brightness filters, and the popup sheet, radar canvas, and sign-in panel drop their large soft shadows on Pi Zero-class devices.
- **Sign-in:** the dashboard long-polls the display endpoint until a display arms, so the kiosk shows the Google QR in the same present setup is started from the phone terminal.
- **Observability:** the Control memory snapshot reports pswpin/pswpout activity over a 2 s window, and the kiosk log records the WebKitGTK release it launched with.

## 1.5.24 stable scope

- **Installation size:** the 127 MB installation bundle shrank to 52 MB — 6.6% of the device's 800 MB ceiling instead of 24.8% — by packaging only what the installer stages.
- **Family Board writeback:** a note that already held its expiry no longer rewrote the note on every save, and an explicit duration or date choice still moved the expiry as expected.
- **Update resilience:** a failed update no longer auto-restarted the server; the running installation kept serving, and the recovery path stayed manual.
- **Calendar and smoke integrity:** the calendar pane gained a paint budget, the stable smoke suite runs at 118/120 with two known-bad browser smakes, and the 63-feature source contract and the single-source cache buster contract were carried forward.

## 1.5.17 stable scope

- **Standard radar opens faster:** the base map and the RainViewer frame index no longer wait for the local status response — all three start together, and the overlay renders as soon as its inputs land. An optimistic frame-index fetch is consumed only when the resolved provider is RainViewer; otherwise it is one bounded, unused list request.
- **Lite radar opens faster:** the base tile plan is prewarmed the moment the overlay opens, during the status and frame-index round trips. The builder awaits the very same bounded loads — no extra requests, the same two-request base pool — and the prewarm is cleared on rebuild and close. The frame index is also fetched optimistically and consumed by the Lite open path.
- **Keyed radar proxy:** one shared connection pool with warm TLS sessions replaces a fresh client per tile; the 12 s per-request deadline moved to the request context.
- **Smoke integrity:** the release-blocking `touch-radar-smoke` marker for the bounded Open-Meteo decoder had rotted in 1.5.13 (the bound moved to the shared `readWeatherResponse`); it now asserts the wiring and the shared bound where they actually live. Two radar markers follow the moved Lite base loader.

## 1.5.16 stable scope

- **Hybrid map speed:** the ArcGIS imagery and label export requests are issued concurrently over the shared transport, so the export provider's wall time is the slower request rather than the sum of both. The imagery failure remains the render failure, a label failure remains tolerated, and the SVG output is byte-for-byte the same shape. A test proves the two requests are in flight together and that neither failure semantic changed.

## 1.5.15 stable scope

- **Map speed:** tiles are fetched in parallel (capped at three in flight) over one shared connection pool with warm TLS sessions, so a hybrid preview no longer pays a fresh handshake per tile; each render attempt is bounded by a total deadline instead of stacked per-tile timeouts; the first imagery failure aborts the remaining fetches; and draw order is preserved.
- **Map cache efficiency:** the full image/tile cleanup directory scans now run at most once every twelve hours instead of after every render; successful geocode results are memoized in memory (invalidated by any on-disk cache change) so repeated popups skip the 33 KB cache re-read; cached map images answer `If-None-Match` with a 304 instead of re-downloading up to ~400 KB; and prewarm renders the configured style and its zooms before the rarer variants.
- **Lifecycle integrity:** a regression test now proves a shutdown whose grace period expires still exits cleanly (the shape behind the historical `context deadline exceeded` unit restart), and interrupted-update recovery logging no longer reports a benign missing action-history entry as a fault.
- **Disk reclamation:** housekeeping prunes update-rollback payload trees older than fourteen days — keeping the newest failed snapshot of each kind and its tiny metadata evidence — and caps doctor-set-aside weather caches to the newest one. A smoke test proves a fresh pending snapshot (a running update) is never touched.
- **Source structure:** the HTTP static file was split from the server lifecycle file with no behaviour change, keeping both well inside the navigability guards.

## 1.5.14 stable scope

- **Weather correctness:** a guarded feels-like metric so a provider that omits apparent temperature cannot render a false `0°`; a corrected Visual Crossing hourly clock (time-only entries joined to their parent day) that previously dropped every row while reporting success, now covered by mapper and regression fixtures; an air-quality failure cooldown that keeps the last good reading and stops doomed retries; and credential redaction, so a stored or displayed provider error cannot carry an API key.
- **Calendar and popup responsiveness:** gesture-aware refresh-time scroll restoration in both panes (a rebuild that lands mid-gesture no longer snaps the agenda to the top or writes over the viewer on the calendar); live re-render of an open day or event popup when calendar data is committed; bounded List-view staging in the Lite day popup; app-owned household popups that paint the calendar's own rows while their projection is in flight and cancel reads but never a completion; and Lite popup latency marks measured against a stated shell/content budget.
- **Pi performance:** the Lite calendar's row-culling and list-overscan controllers re-arm their settle timers inside the animation frame they already coalesce, so a scroll burst costs no timer churn, with a fast-flick fixture proving the prewarm window rather than assuming it.
- **Source structure:** the weather and calendar-grid sources were split into focused modules with no behaviour change, with the bundle manifest, asset-manifest test, and every dependent smoke updated to follow the moved code; the weather review surface now covers current-condition disagreement and hourly provenance.

## 1.5.10 stable scope

- **Calendar correctness:** truthful schema-2 last-known snapshots, broader ICS parity, stable occurrence identity, source diagnostics, conditional reads, bounded rebuild serialization, and periodic source rehash protection.
- **Weather reliability:** same-origin browser access, nonblocking cached AQI, partial and parallel provider work, freshness-aware blending, canonical-unit caches, stable location caches, and corrected precipitation/wind conversions.
- **Security:** loopback Host/Origin enforcement, narrowed CSP, rooted static and map serving, post-validation operation limiting, stricter POST fetch metadata, provider-data DOM hardening, and comprehensive custom-endpoint address policy including mapped and translation forms.
- **Pi performance:** scoped settings invalidation, sleep-aware minute work, stable no-store URLs, bounded diagnostics, provider/cache reuse, and serialized heavy refresh paths.
- **Release assurance:** a 24-feature lineage contract, JSON v2 lane, typed closed boundaries, Go/browser Calendar parity corpus, behavior-backed security and display-sleep tests, and one repository-ready handoff contract.

## Recommended operating model

- **Fresh base:** Raspberry Pi OS Lite written with Raspberry Pi Imager, with hostname, normal user, localisation, network, and SSH configured before first boot.
- **Runtime:** the Go dashboard control server listens on loopback and the native `dashgo-kiosk` paints the interface; the web runtime (surf/WebKit) remains installed as the fallback.
- **Primary reliability target:** Raspberry Pi Zero 2 W, which is detected automatically and runs the low-memory runtime (there is no profile to choose).
- **Managed application tree:** `~/dashboard`.

## Product posture

- Dashboard Control opens on Overview: device health, connection, and quick actions. Every other page is read only when it is opened.
- Household apps are local-first, touch-first, and loaded only when opened.
- Provider connections are optional enhancements. Local calendar, list, message, and household workflows remain useful while offline or unlinked.
- Weather radar is on-demand; Lite keeps its work and retained visual state bounded.
- The shared on-screen keyboard starts Shift-active, supplies the focused field’s affirmative action, and reserves and releases its own layout space cleanly.
- The Family Message Board maintains normal form scrolling while the on-screen keyboard is open without letting a native scrollbar draw above it.

## Operational guarantees

- Installation and updates stage, validate, and atomically replace managed files while preserving user configuration, calendars, app data, secrets, and household history.
- Normal updates restart the local service, confirm readiness, and return the kiosk to Dash-Go rather than the login screen; the display process is recycled whichever runtime is active.
- The display runtime fails closed. A native kiosk that cannot start, crashes three times in 24 hours, or stops answering its heartbeat hands the display to the web runtime, which serves the same interface from the same server and data.
- Doctor and repair distinguish narrow application-file recovery from wider service, kiosk, scheduler, and package recovery.
- Lite work remains bounded across memory, network activity, DOM lifecycle, background jobs, and display recovery.
- Visible **Check soon** notices remain reserved for actionable risk rather than expected post-update or normal background recovery behavior.

## Current implementation boundaries

- `cmd/dashboard-control-server` owns process startup, route and CLI composition, lifecycle wiring, and release orchestration.
- `internal/*` packages own their domain state, persistence, bounded services, locks, and domain-specific behavior.
- `app/kiosk` owns the native kiosk: the X11 presenter and frame loop, the scene builder, the data client, the runtime state it records, and its per-scene fixtures and pixel gates.
- `kiosk.sh` and `bin/dashboard-kiosk-lib.sh` own display-runtime selection and supervision — the native launch, the hang watchdog, the strike counter, and the web fallback — so the launcher, Doctor, and the cron writer cannot disagree about which runtime is active.
- `internal/release` owns GitHub release version parsing, track selection, public-asset validation, and release metadata resolution.
- Internal packages do not import `package main`, and cross-domain coordination uses narrow ports or callbacks instead of a whole-application dependency.
- Browser source order is manifest-owned; browser bundles and compiled binaries are generated by the local release builder rather than hand-edited source.

## Documentation and release discipline

- `README.md` is the user-facing setup and operating guide.
- `CHANGELOG.md` records concise stable-release history.
- `INTEGRATIONS.md` documents optional outside services and their local/offline behavior.
- `PRIVACY.md` documents local storage, optional network sharing, backups, and administrator responsibilities.
- `THIRD_PARTY_NOTICES.md` records distributed third-party software and asset notices.
- `AI.md` contains durable assistant guidance only and is intentionally excluded from source handoffs and release assets.
- The local release builder remains authoritative for generated assets, compiled binaries, package validation, checksums, SPDX SBOM generation, and GitHub Release asset preparation.

This file is an immediate operating snapshot. Do not add beta journals, completed project history, detailed test logs, or prior-release issue lists here.
