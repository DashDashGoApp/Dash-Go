# Dash-Go 2.0.0 — known deltas (quirks log)

Where the 2.0.0 native kiosk (`dashgo-kiosk`) deliberately differs from the 1.5.26 web display,
where it still has a known gap, and which 1.5.26 quirks it reproduces on purpose. The web display
(the fallback runtime) is unchanged unless an entry says otherwise. Entries are grouped by the
change that introduced them.

## F8 — launcher apps + the shared modal app shell

**Temporary: unbuilt apps show a placeholder body.** Opening any of the nine launcher tiles
mounts the app's real shell (scrim, panel geometry per tier, the app's own title, its close
control) but the body paints one line — `Not available in this build yet` — until that app's
own chunk registers a body builder. No tile is dead: every id resolves to an app
(`kiosk::apps::by_id`), the launcher closes, and `Escape` / the close control / a scrim tap all
dismiss it. This is a beta delta, not a 1.5.26 behaviour: 1.5.26 mounts each app's real body.

**Tiers other than the card tier are container approximations.** The width/height/radius/padding
constants for Chore Wheel (1080×860), Chalkboard (full-bleed, 18 px inset), Weather Radar
(full-bleed column with a top bar) and Dashboard Control (740 px × 88vh, radius 14) come from
their own CSS files; only the **card** tier (980×820, radius 24, close 52×16 — To Do, Grocery,
Family Board, Maintenance, Routines) is gated against a WebKit capture today
(`fixtures/visual/scenes/appshell_*.json`, unit `appshell`). Each tier is re-pinned by the chunk
that first mounts real content into it. The Control console's inner padding depends on the
`--ctrl-space-*` token sheet and is approximated until that chunk ports the tokens.

**The panel's `background-image` wash is painted from the CSS string.** `.mt-panel` is
`linear-gradient(var(--panel),var(--panel)),var(--bg)`; the renderer paints the top-to-bottom
layer, so the 2.4 % white wash is reproduced as one flat vertical gradient. Identical pixels at
these alphas; recorded because the *stack* (two layers) is not modelled.

**Radar (`Tier::Map`) has no centred panel.** `#radarfull` is a full-bleed opaque column and its
"head" is the `#radarbar` strip, so the shell paints the root + bar + close + body port with no
panel box. Its owner keys use the live DOM ids (`#radarfull` is `div[9]` of `<body>`).

**Chalkboard's root is created in JS.** `chalkboard.js` builds `#chalkboard` and appends it to
`<body>` on first launch (`:42,:55`), so its body index (17) is only correct for the order 1.5.26
appends in; the static apps' indices come straight from `index.html` (`#listsapp` 12,
`#chorewheel` 13, `#familyboard` 14, `#maintenance` 15, `#routines` 16, `#ctrl` 6, `#radarfull` 9).

## F21 — the interactive map (`#mapfull`) on OpenStreetMap tiles (D17)

**The Google embed is the OSM stage.** 1.5.26's map is an `iframe` on `maps.google.com`
(`map-interactive.js:57-68`); D17 replaces it with the server-proxied OSM tile layer
(`GET /api/map/tile?z=&x=&y=`, `internal/weather/export.go HandleMapTile`, the route the radar
stage already uses). The chrome (`#mapbar`/`#maptitle`/`#mapsearch`/`#mapgo`/`#mapclose`/
`#mapframewrap`/`#maphint`/`#maptools`/`#mapkeyboard`) is ported 1:1 from
`popups-alerts-maps.css:74-135` and proved against `fixtures/visual/scenes/map_*.json`
(`tests/map_capture.rs`: boxes <= 1 px, text origins <= 1.5 px). The capture stubs the iframe with
a flat box, so the stage's PIXELS are not gated — only its box.

**Brand strings name OpenStreetMap.** `#maptitle` reads "OpenStreetMap" where 1.5.26 painted
"Google Maps", and the field placeholder (`.locbtn` hint, `#mapsearch`) and `.maposkhint` say the
same. The title is 24.88 px wider, so `#mapsearch` (and only it — `#mapgo`/`#mapclose` are pushed
right by the shrinking field) moves by that width. The old label would be a false credit: the
imagery is OSM.

**Attribution is new.** `© OpenStreetMap contributors` (bottom-right pill on the stage) is required
by OSM's tile policy; 1.5.26 had none because Google drew its own.

**`.cbtn` loses its padding and tap height on the dashboard.** `control-overlay.css:48-53` sizes
the buttons with `--ctrl-space-3/4` and `--ctrl-tap-min`, and the DASHBOARD bundle ships no
`control/tokens.css`, so both declarations are invalid at computed-value time: the shipped
`#mapgo`/`#mapclose` are `text + 2 px border` wide and **22 px tall**, centred in the 52 px field
row, with radius 10 (not the rule's 9). `#mapsearch` likewise loses `--ctrl-radius-sm` (radius 0).

**The keyboard is FIVE rows and its own padding.** `DASH_OSK_LETTER_ROWS` is four rows and
`buildMapKeyboard` appends the action row, so the strip is `5*key_h + 5*gap + 17 px + 2*12 px`
(the trailing 17 = the half-collapsed `margin-bottom`/`margin-top` plus the hint line) = 401 px at
1080 and 283 px at 600. Its padding is `12px 16px` (`8px 10px`) — not the bar's 10/12.

**`space` resolves to grow 4.62, not 5.** The CSS says `flex:5 1 0`, but the captured layout gives
`space`/`wide` = 2.889 at both viewports (126.73 x 366.31 of a 1000 px row; 123.53 x 356.31 of
974). Ported as measured.

**`hasBase` is true before any lookup.** `updateMapTools` tests `mapCoord(baseLat)`, and
`mapCoord(null)` is `Number.isFinite(Number(null))` = true, so Center is always enabled and the
hint always takes its "returns to the searched location" branch. The "Center enables after local
lookup" string is dead code in 1.5.26.

**FX109 — deliberate native divergences (device report: slow, dead buttons, keyboard always up).**
WebKit (`map-interactive.js`) is unchanged; the native surface diverges on purpose:
* **Docked keyboard.** Opened on a query (every `.locbtn` open), `#mapkeyboard` is not painted and
  the stage runs to the bottom of the screen; a press on `#mapsearch` raises it (with the one-shot
  SHIFT dropped when the field already holds text). The action row gains a `Hide` key after
  `Search`, and a committed search docks the keyboard again. Opened empty, the keyboard is up.
* **Full-height bar buttons.** `#mapgo`/`#mapclose` are the field's 52 px row with 16 px side
  padding, not the 22 px quirk boxes above (`tests/map_capture.rs` KNOWN_OPEN rows).
* **No world-origin ocean.** While the geocode is out the stage says `Finding "…"…`; when it fails
  it says `Couldn't find "…". Try another search.` and requests no tiles (1.5.26's embed showed
  0,0). The state machine itself is unchanged (`layout::map_state`).
* **Reads are off the loop** (`kiosk::map_lane`, two workers, centre-out, a refused tile retried
  after 5 s), a pan is one draw per frame, and the pool is 54 tiles (13.5 MiB) for the taller
  docked stage. Server side, `/api/map/tile` serves cache hits before its 90/min upstream cap.
* **FX109b (device: "still not snappy; Street/Wide turn the stage black").** The base map has its
  own upstream budget (400/min, `mapTileRequestLimit`) — radar's 90 refused the third ~40-tile view
  in a minute. A refusal the view has left is forgotten (its past-due retry had made every frame a
  redraw). A zoom step paints pool stand-ins (resident parent up to 3 levels, or the 4 children)
  until its tiles land. Frame cost, measured on the Pi Zero 2 W reference device (`tests/bench_map_paint.rs`, 40-tile
  docked frame): **~303 ms → ~35 ms** — `ImgSrc::Ok` shares the pixmap (`Arc`) instead of copying
  every tile per build, tiles blit unclipped at integer offsets (the renderer's fast path) under
  opaque bar/keyboard underlays, `#mapframewrap`/`#mapframe` paint transparent (same pixels), and
  opaque runs blit as row copies (`render::fast::blit_layer_sub`).

**An unresolved query centres (0,0).** `setInteractiveMapQuery` nulls the coords and the embed form
always took the coord branch, asking Google for `0.000000,0.000000`. The ported STATE still centres
(0,0), but since FX109 the native stage paints a finding / not-found notice there instead of
fetching the origin's tiles (see the FX109 entry above); 1.5.26 painted no message (`:155`).

**Zoom 20 has no tiles.** `MAP_MAX_ZOOM` is 20, one level past OSM's pyramid: the ported state
machine keeps 20 but the RENDER clamps to 19 so the grid still resolves.

**The idle close is a 5-minute deadline, not a poll.** `armMapFullAutoClose` is re-armed on every
`noteMapFullInput`; the native loop wakes exactly at `last_input + MAPFULL_IDLE_MS`, and a pan/zoom
that the surface consumes counts as input.

## FX16 — Control > Calendars source join (1.5.26 quirk corrected)

The server lowercases `calendars[].url` (`SourceIdentity`, `app/internal/calendar/manifest.go:26-39`)
but not `privateCalendars.selected[].source` (`private_calendar_controls.go:80-85`); 1.5.26's
`ctrlCalendarManagerEnrichRows` (`control-calendars.js:157-171`) joins them with `===` and so counts
`0 two-way synced` on a device with writable calendars. The native console joins with the server's
identity rule (`src/data/calsource.rs`). Post-2.0.0 candidate: the server emits both sides canonical.

## FX19-FX26 — owner device round 3 (2026-11-28)

**Taps are hit-tested against the painted frame.** `overlay::compose` no longer translates scroll
regions (layers took over scrolling), so the composed list carries region items at their unscrolled
layout y. A press builds a hit list from each region's live `scroller.top()` (`kiosk/hitscene.rs`),
once per press, never per drag move.

**Rounded fills clamp to the target, not the page.** A scroll region's content layer is taller than the
screen; `render/fast.rs` now anchors fills in the larger of the page and the target's canvas, so the
`.ev` chip wash paints on every week row.

**The event map is armed by its worker task**, not by the toolbar the loading skeleton does not paint
yet (interactive maps off ⇒ no `.locbtn` either). Maps are cached per location (≤ 16 / 8 MiB) and the
worker wakes the loop through a self-pipe the X wait already selects on; the 100 ms poll stays as a
backstop.

**The moon's triple tap sizes on its painted descendants.** `span.moon` paints no item of its own (only
its `<svg>` child), so the tap-cluster tolerance came from the bare 24 px `moveTol` instead of the
element's diagonal; the element box is now the union of its descendants' boxes
(`getBoundingClientRect` semantics).

**First-tap pulse: not drawn** (owner ruling D49-3).

**Open-surface paint order.** The base pass paints the frame WITHOUT the slot's items
(`kiosk/surfpaint.rs`); the surface paints once over it. A cached content layer for the surface body
(D49-1) is not in the tree: the body builder clips to the port in screen coordinates, so a static layer
cannot reproduce the revealed edge rows byte-exactly.

## FX55 / FX57 / FX58 / FX59 — gaps found while moving the last requests off the frame thread (2026-11-30)

Appended as OPEN native items; none is a 1.5.26 quirk (the kiosk is the one that differs).

* **Inset box-shadow blur is not painted.** `render/boxes.rs` fills a hard outer-minus-inner ring
  and never reads `blur`. Latent only: all 174 committed scenes carry inset shadows with blur 0.
* **The calendar-writeback popup paints only the READY row.** 1.5.26's "Sync conflict",
  "Connection repair" and "Dashboard calendar edits are off" notes (`calendar-writeback.js:122-133`)
  have no arm, and no committed capture covers those states.
* **The Display page's cards have no pre-answer body.** Theme / Visual style / Dashboard display
  paint nothing until their lane read answers — the same class FX59 fixed on Settings (below).
* **`calwrite_tap` still resolves the calendar registry at PRESS time**; a cold cache can block up
  to the HTTP timeouts. The popup OPEN path no longer dials (the `calcap` lane).
* **A collided managed-schedule override keeps 1.5.26's `Done` / `Edit recurring schedule`, but both
  dismiss.** 1.5.26's `Edit recurring schedule` opens Dashboard Control on the Household Schedules
  card (`managed-schedules-popup.js:104-108`).
* **The chore-group popup's opening read is still synchronous** (`simplepop.rs`'s open): 1.5.26
  paints `Opening chores…` plus `Checking…` rows while it waits, which needs a new pending spec in
  `scene_build/simplepop_group.rs`.
* **Test-door and implementation notes.** `settle_ctl` cannot observe a submit that precedes
  `closeCtrl()` (the close bumps the lane) — gates for that shape must wait on the stub;
  `simplepop_managed`'s spec block order is not DOM order (the recurring-rule row is 4th, the
  custom-actions row last), so "replace the last block" destroys Save/Skip/Restore.

### FX59 — the Settings card's pre-answer body (parity, now matching)

Per card, from the 1.5.26 JS: profile/people/lists paint `ctrlSetLoading`/`ctrlStateCard`
synchronously, Location paints its whole `.loccard` from CONFIG before any read, and Security
empties its wrap only AFTER `await controlLockStatus()`. The port painted an empty body for all
five; `SettingsState.owed` (a 5-bit mask, set when `load()` submits a card read and cleared by that
card's own answer) plus `scene_build/control_set_pending.rs` now paint what 1.5.26 paints, and the
arriving body re-runs `focusCtrlSection` on the adopt's rebuild (1.5.26 defers that through
`ctrlAfterPaint`). Gate `tests/fx59_card_open_loop.rs`.

## FX60-FX69 — the button census round (2026-11-30)

Four census gates (`tests/button_census_{dash,popups,apps}.rs` and `tests/cx_census.rs`) press every painted control and
assert its 1.5.26 effect; a new painted control without a census row fails them.

**Closed from the FX55-FX59 list above:** the writeback notes (FX62-1, geometry from
`calendar-writeback.css`, no capture), the press-time registry read (FX62-2, request lane), the
Display pre-answer cards (FX63-1: Theme paints nothing — its wrapper is cleared after the await —
Weather & alerts / Event maps paint the `ctrlSetLoading` card, the other three paint synchronously),
`Edit recurring schedule` (FX62-4, routes to Calendars > Household Schedules), the chore-group read
(FX65, pre-answer body, close cancels), the managed block order (FX62-3: already built by id; pinned).
The inset-shadow blur stays OPEN (latent).

**Fixed dead/miswired controls:** the app-calendar group chip (a clamped title broke the owner
lookup; the owner now rides the key), the dock's `Open full list`, the family-board footer tap and
paint (FX68), Calendars `Try again`, Overview `Run health check` (lane + intro line), People Rename
and inbox PIN, the typography target picker, Monitor alerts / UV / AQI persistence (the settings save
now forwards keys it does not model), the Messages-page keyboard (12 fields) and every
Default-messages row (an open drawer grows the page; capture `controlbuiltinsopen_1920x1080`).

**Parity notes kept:**
* The inbox-PIN keypad's scrim has no handler in 1.5.26 (`control-people-pin-keypad.js:9-16`): it
  swallows every press but its own keys.
* `.people-pin-keypad-notice` reads `--warn`, which no stylesheet declares, so it inherits `--fg`.
* The day popup's ACTIVE view toggle is a no-op (`day-popup.js:189-190`).
* Radar timeline controls are inert with fewer than two frames (`radar-overlay.js:148,191`); the
  native paint does not dim them.
* `#familyboardfooter` is a `<button>`, so the message lane's triple tap ignores it
  (`messages-options.js:196-198`). Its alert-mode badge has no committed capture (CSS-derived).
* The group popup's failed read shows the server's `error`, else the popup's own `… unavailable.`.

**Cleanup notes (FX69):** `collate.rs`'s Plane-15 CJK range was an always-empty range and was
deleted (no behaviour change). `wbform.rs`'s `first = false` inside the `block!` macro is a clippy
false positive — removing it inserts a 12 px gap before every group.

## FX104-FX110 — the post-soak round (2026-12-08 to 2026-12-14)

**Sidebar weather row (fixed).** The `#wxnow` humidity line painted the feels/wind text a second
time and never showed humidity (the painter matched the first `.sub` span, which is the metrics
span); and when `Feels 40°` and a one-digit wind fit on ONE row, the wind token was placed at the
column's left edge and overprinted the feels text. Both are fixed: the humidity line reads its own
span, and a same-row wind token starts one `column-gap` after the feels token.

**A crowded day shortens titles before it hides events (owner rule since 2.1.2, JS and native).**
When a cell's events do not fit, two-line titles are cut to one line, from the last event up and
only until everything fits; `+N more` appears only when one-line titles are not enough, and `+1 more`
is allowed. This replaces the `+2 more` floor of 2.0.0 to 2.1.1. The native kiosk ends a cut title
with `…` at the last character that fits; WebKit places its own ellipsis.

**Day popup scrolling (native).** The all-day section and the timeline grid scroll with the
popup body instead of freezing at their build offset (FX104), and the `+ Add event` row and the
Timeline/List bar are a pinned header above the scroll port (FX105). In 1.5.26 the add row scrolls
away with the content; the native popup keeps it reachable.

**Calendar decals (JS and native).** Every decor kind has eight reviewed decals (was five; six
broken drawings were redrawn), and decals appear on lightly-booked days when the day's events
leave the decal corner clear — `standard` density decorates about every other eligible day,
`subtle` about every fourth. Events always win: a chip or `+N more` row that reaches the corner
hides the decal.

**Dashboard Control (native, 2.1.0).** The console no longer follows 1.5.26's folded cards. It has
six sections, a list of pages with their current state, and one page at a time; the painters are in
`src/scene_build/cx/`, the page table in `src/kiosk/apps/control_ui.rs`, and the second-tap rule in
`src/kiosk/apps/control_confirm.rs`. Requests to the server are the ones 1.5.26 sends, pinned by
`tests/cx_writes.rs`; `tests/cx_census.rs` presses every painted control. Notes above that describe
the Control cards apply to 2.0.x and to the web fallback.

**Weather sources card (native, FX110).** `Weather sources · N sources · tap to show` opens and
closes the card. Each provider row shows that provider's own `hi / lo`, rain, total, wind and UV
for the day (from `/api/weather`'s per-provider `sources[]`), or `Unavailable` with the provider's
error. **Known gap:** the `Excluded` row form and the double-tap that excludes a provider from the
blend are not in the native kiosk — the native display shows the server's own merge, so there is
no client-side re-blend to exclude a source from. Provider exclusions set on the web display are
imported but have no native effect.

**A failed data source keeps its last section (native, soak WATCH item).** Every refresh reads
fourteen sources in one pass (`data::load::SOURCES`); a source that fails that pass keeps the
section it last painted (`DashboardData::carry_forward`) instead of painting its empty default for
a whole refresh interval. For settings, the events cache, the message feeds and the theme this is
what 1.5.26 already did (each of its loaders skips the update on a failed fetch). **Deliberate
difference — weather:** on a failed weather fetch 1.5.26 replaces the sidebar with `Weather is
catching up` / `Forecast unavailable`; the native kiosk keeps the last forecast on screen. Both
retry on the same schedule — 15 s × the retry count, capped at 2 min, reset by a good fetch
(`refresh::weather_retry_ms`) — and the forecast's age stays
visible in Dashboard Control (Overview, `Weather data` · N min ago), which only advances on a
successful fetch. A 404 for `config/config.local.js` still means "no local
config" (the `basic` theme); only a transient failure (timeout, refused, 5xx) keeps the theme.
