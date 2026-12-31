## [2.1.2] — 2026-12-31

Dash-Go 2.1.2 shows more of a busy day on the calendar and fixes agenda titles that
printed over each other.

### Improvements

- **Busy days show more events.** When a day's events do not fit in its calendar
  cell, long titles shorten from two lines to one, starting with the last event and
  only as far as needed. Events are hidden only when that is not enough. At
  1920 × 1080 with a row height of 240, a day with six long titles shows all six
  instead of three. Days with room look the same as before.
- **`+1 more` is allowed.** A cell no longer hides a second event to avoid showing
  `+1 more`.

### Bug fixes

- **Agenda titles no longer print over the next event.** Titles of certain lengths,
  and any title longer than two lines, ran into the row below on the native kiosk.
  A title now takes at most two lines and ends in `…` when there is more.
- The installer no longer reports a skipped or failed step when the device already
  has its own automatic-update policy. It names the file and leaves it alone.
- An installation that finished with a step to review no longer ends with "Install
  stopped".

### Upgrade notes

- Nothing needs to be set up again.

## [2.1.1] — 2026-12-31

Dash-Go 2.1.1 is a correction release. Event times follow the 12-hour setting
everywhere on the native kiosk, calendars with a `#` color no longer disappear,
and setup asks fewer questions it does not need to.

### Bug fixes

- **The 12-hour clock applies to event times.** Calendar cells, multi-day bars, the
  agenda, the event, day, and weather popups, weather alerts, and the times in
  Dashboard Control kept showing 24-hour times on the native kiosk when the
  dashboard was set to 12-hour. The agenda's time column is wide enough for a time
  such as 12:30 PM, and event titles stay lined up.
- **Calendars with a color like `#2986CC` show their events.** Such a color, typed or
  suggested by the calendar provider, hid the calendar from the dashboard even
  though setup reported a successful sync. New calendars store the color without
  the `#`, and updating repairs private calendars that were already saved.
- Dashboard Control can add a private calendar whose provider sends an eight-digit
  color. It answered "Invalid calendar selection" before.
- The end time on a multi-day bar is no longer cut off at its last character.
- Setup accepts `n` when it asks whether Dash-Go may edit a calendar, and keeps that
  calendar view-only.
- The installer, repair, and uninstall no longer ask for a password on an account
  whose `sudo` never needs one.

### Improvements

- Display settings saved in Dashboard Control reach the native dashboard right
  away. Settings saved another way, such as through the settings API, arrive
  within about a minute. Both could take ten minutes before.

### Upgrade notes

- Nothing needs to be set up again. A read-only calendar link that was saved with a
  `#` color starts showing after the update without being changed.

## [2.1.0] — 2026-12-23

Dash-Go 2.1.0 redesigns Dashboard Control on the native kiosk. Every setting is
still there, but each one now has its own page: sections down the side, a list of
pages beside them that shows each page's current state, and the page itself. There
are no more folded cards to open and scroll through, and at 1920 × 1080 almost
every page fits on the screen at once.

### Features

- **A new Dashboard Control.** Overview, Display, Calendars, Messages, Settings,
  and System each list their pages with a one-line status, so you can see that a
  calendar needs attention or that the screen sleeps at 22:30 without opening
  anything. On and off settings are switches, and choices are shown side by side.
- **Previews before you change something.** Themes show the dashboard in
  miniature and apply only when you say so; the calendar grid, text, and icon
  pages draw the result; the sleep schedule shows the night on a 24-hour bar; the
  Location page shows a map of the saved place.
- **Next dates while editing a schedule.** The payday and pickup editor shows the
  next three dates for the rule on screen, including weekend moves, before you
  save it. Holiday moves appear after saving.
- **One Messages page.** Personal, temporary, and scheduled messages share one
  list with search and filters, and one form that asks when to show the message.
  Birthdays and celebrations are listed together in the order they come up.
- **Memory and storage as a share of the total.** Overview now shows how much of
  the device's memory and storage is in use, not only what is free.

### Improvements

- **The same second tap everywhere.** Anything that deletes, clears, restarts, or
  powers off changes its own button to ask for a second tap, and lets go after
  five seconds or when you touch something else. Clearing saved events and map
  downloads now ask too.
- **Every control shows that it was pressed**, including tabs, switches, and
  choices.
- **Plainer wording** in Dashboard Control, with the current value next to each
  setting.

### Bug fixes

These controls were missing or did nothing on the native kiosk in 2.0.0 and 2.0.1:

- The Control PIN can be set, changed, and removed from the screen again.
- Restoring or deleting a backup now sends the right backup name.
- A calendar conflict can be settled in favor of the dashboard's version, not only
  the calendar provider's.
- Removing a person asks who takes over their work, instead of showing the archive
  question. Someone with private messages is archived rather than removed.
- To Do and Grocery can be pointed at a different list.
- The **Add** button beside a new person's name works, and **Create list** no
  longer picks up text typed into another field.
- Screen sleep times can be set to the exact minute, and scheduled messages can
  repeat every few weeks or months.
- The Location page shows the saved place. It reported "Location unavailable"
  before, because the server had no way to read the location back.
- Every theme group opens.
- A muted alert shows the time it is muted until.
- Overview shows the health check result as soon as Dashboard Control opens.
- **Repair keeps your settings.** `install.sh --repair` could replace
  `config.local.js` (theme, location, and display runtime) with the copy from an
  older settings backup. It now fills in only what is missing or damaged, and no
  longer reports failure after a successful repair.
- A long update log containing accented or non-English text no longer risks
  restarting the display.

### Performance and reliability

- Drawing the calendars page takes about 4,000 memory allocations instead of about
  72,000, and scrolling still moves the page without redrawing it.

### Upgrade notes

- Nothing needs to be set up again: settings, calendars, messages, people, and PINs
  are unchanged, and Dashboard Control sends the server the same requests as before.
- The browser fallback display keeps the earlier Dashboard Control layout.

## [2.0.1] — 2026-12-15

Dash-Go 2.0.1 removes the optional Microsoft To Do synchronization, because
Microsoft is retiring the To Do apps on 30 June 2027, and updates the
notification library to Apprise-Go 0.4.1. To Do and Grocery stay exactly where
they were: local lists on the dashboard.

### Removals

- **Microsoft To Do synchronization.** Dashboard Control no longer offers
  Microsoft sign-in, a list source switch, list migration between Local and
  Microsoft, or **Sync now**; the Lists app no longer shows Microsoft sync
  states; the Bottom Lists dock no longer shows a sync warning. The server no
  longer contacts `login.microsoftonline.com` or `graph.microsoft.com`, and its
  Microsoft-only routes answer `unknown todo endpoint`.
- **Installer Microsoft To Do setup.** Menu option 12 (Microsoft To Do / Graph
  setup), the client-ID prompt, the Azure CLI install and Entra app-registration
  path, and the setup guide are gone. The options after it move up by one:
  Theme is now 12 and Exit is 24.

### Improvements

- **Apprise-Go 0.4.1** (from 0.2.6): provider behavior synced to upstream
  Apprise 2.1.0, notification attachments, HTML and Markdown message formats,
  and the upstream provider fixes in between.

### Upgrade notes

- **Synced lists become local lists, automatically.** On the first server start
  after the update, every list that was synchronized with Microsoft To Do
  becomes a local list with the same name, launcher mapping, items, and
  responsibility assignments the dashboard last held. A change that was still
  waiting to be sent to Microsoft is already applied to the local copy. Items
  that only existed in Microsoft and had not yet reached the dashboard stay in
  your Microsoft account; Microsoft has said it will offer an export before
  the apps retire.
- **The saved Microsoft sign-in is deleted.** The update removes
  `~/.dashboard-todo.json` (refresh token, access token, account, application
  ID) and the Microsoft settings from `settings.json`. Backups no longer carry
  that file, and restoring an older backup does not bring it back. The private
  Entra app registration, if you created one, lives in your Microsoft tenant;
  delete it there if you no longer want it. An Azure CLI package or apt source
  that the 2.0.0 installer added for that registration is left in place.
- **Apprise routes.** Apprise-Go 0.3.0 removed the `msteams://` and
  `popcorn://` services, matching upstream Apprise. A Family Message Board
  route that uses either one stops delivering; replace it with another
  service.
- The arm64 control-server binary is about 5.8 MB larger, from the transports
  Apprise-Go 0.4 links in (AMQP, XMPP, OpenPGP).

## [2.0.0] — 2026-12-14

Dash-Go 2.0.0 replaces the browser display with a native kiosk. `dashgo-kiosk`
paints the dashboard, popups, apps, and Dashboard Control itself, from the same
local Go server and the same settings, without a browser engine on the display
path. On the Pi Zero 2 W reference device it uses about half the CPU and about
half the display memory of the 1.5.26 browser display, and the display no longer
swaps. The 1.5.26 browser display stays installed as an automatic fallback.

### Features

- **Native kiosk display.** `dashgo-kiosk` draws the interface on X11 and reads
  the local server over HTTP/JSON and SSE. Layout, popups, apps, themes, touch
  targets, and fonts follow 1.5.26, held to per-scene pixel and geometry gates
  against WebKitGTK captures; the deliberate differences are listed in
  `app/kiosk/docs/Dash-Go_2.0.0_Quirks.md`.
- **Defined fallback and hang watchdog.** A native kiosk that fails to start,
  crashes, or stops answering is relaunched; three such failures inside 24 hours
  for the same binary switch the device to the browser display and keep it
  there until the next update installs a new binary. A heartbeat watchdog bounds
  a frozen display to about 25 seconds. The active runtime and the reason are
  recorded in `cache/kiosk-runtime-status.json`, which Doctor, the updater, and
  the post-update verifier read.
- **OpenStreetMap interactive map.** The full-screen map and event maps are
  drawn by the kiosk from OpenStreetMap tiles proxied and cached by the local
  server, with OpenStreetMap attribution on the stage; the Google Maps embed is
  gone from the native display. The map keeps its keyboard docked until the
  search field is tapped, has full-height Search and Close buttons, and says
  when a search finds nothing instead of showing an empty ocean.
- **More calendar decals.** Every decor kind now has eight reviewed decals, and
  decals also appear on lightly-booked days when the day's events leave the
  corner clear (`standard` about every other eligible day, `subtle` about every
  fourth). Events always take precedence over decor.
- **One performance tier.** The Lite/Balanced/Enhanced picker is gone: every
  device runs the Balanced look, and Pi Zero-class boards get low-memory process
  settings automatically.

### Improvements

- Every calendar day opens its day popup, including days with no events, so
  `+ Add event` is reachable from any day on a writable calendar.
- A calendar cell never shows `+1 more` while two or more events are visible;
  it hides one more and shows `+2 more`.
- The day popup's `+ Add event` row and Timeline/List bar stay pinned above the
  scrolling content, and all-day events scroll with the popup body.
- Dashboard Control visual cleanup: readable dimmer text on every theme, one
  radius and one control height, a consistent type scale, a visible scroll
  thumb on small screens, and disclosures (`More device details`,
  `Cache details`, `Provider details`, Default messages) that grow their card
  when opened instead of overflowing it.
- The weather popup's `Weather sources` card opens and shows each provider's
  own high/low, rain, total, wind, and UV for the day.
- Control > Calendars counts two-way synced calendars correctly when calendar
  URLs differ only in letter case.
- A locked install's message options ask for the PIN before Remove or Skip.

### Bug fixes

- The sidebar weather panel shows humidity again; it previously repeated the
  feels-like and wind text in its place.
- The wind reading no longer overlaps the feels-like temperature when both fit
  on one line.
- Health ages in Dashboard Control are never negative (also fixed on the
  browser display).
- The Chore Wheel's unassigned card shows the chore name once; it was printed
  twice since 1.5 (also fixed on the browser display).
- Multi-day events span every day they cover: an all-day trip draws one
  continuous bar across its days and weeks, and the day's other events start
  under the bars instead of being drawn over them.
- Events after the spring daylight-saving change stay on their own day; they
  were drawn one day early, and the day popup mixed two days, while today was
  still before the change.
- Long To Do and Grocery item titles wrap onto more lines instead of running
  under the item's buttons.
- Button labels in Family Message Board, Maintenance, and Routines sit centred
  in their buttons.
- The Weather sources card's row backgrounds span the full row text.
- A data source that fails one refresh no longer blanks its part of the
  dashboard until the next one: the calendar, weather, messages and the other
  sections keep what they last showed, and a missed settings or theme read no
  longer drops the display to the default settings or the basic theme for a
  refresh interval. Seen on about 3–4 % of refreshes during the 7-day soak.
- After a failed weather fetch the native display tries again within 15
  seconds, backing off to every 2 minutes, as the browser display always did;
  it previously waited a full weather interval (30 minutes by default).

### Performance and reliability

- Measured on the Pi Zero 2 W reference device at 1080p against 1.5.26: about
  half the CPU, about half the display memory, and no display swap use; the
  method and runs are in `app/kiosk/docs/Dash-Go_2.0.0_P20_Native_vs_P05.md`.
- One display process replaces `surf` plus the WebKit web and network processes,
  and the nightly browser restart is written only when the browser display is in
  use.
- Interactive map frames on the reference device dropped from about 300 ms to
  about 35 ms; tile and geocode reads run off the display loop, and cached map
  tiles no longer count against the upstream request budget.

### Security

- **The release moves to Go 1.26.12.** Advisories GO-2026-7049, GO-2026-7051 and
  GO-2026-7052 (`net/http`: HTTPS-proxy HTTP/2 connection pooling, IDNA CPU
  exhaustion, and excessive CPU in `ReverseProxy` when forwarding many trailers) were published after 1.5.26 with the
  fixes in the go1.26.12 patch; the server binary embeds the standard library, so
  the fixes ship to the device in this release.
- `github.com/gomarkdown/markdown` (used by Apprise-Go notifications) moves to
  `v0.0.0-20260724235538-61af6e1e6971` for GO-2026-6803 (`IsSafeURL` panic on
  short URLs), and `golang.org/x/net` / `golang.org/x/crypto` move to v0.64.0 /
  v0.60.0. The pinned `govulncheck` (v1.5.0) reports no known vulnerabilities,
  reachable or not, on the release tree.
- The native kiosk's JSON parser, `serde_json`, moves to 1.0.157 (RUSTSEC-2026-0650:
  stack overflow when parsing deeply nested untrusted input; also
  RUSTSEC-2026-0649 and RUSTSEC-2026-0659), and `serde` moves from the yanked
  1.0.229 to 1.0.230. The pinned `cargo-audit` reports no advisories.
- The radar tile proxy's RainViewer host check matches `rainviewer.com` and its
  subdomains only; a look-alike domain such as `evilrainviewer.com` in a
  tampered frame index is refused instead of fetched.

### Upgrade notes

- 2.0.0 is an ordinary update from any release at or above `1.4.0`. Settings,
  calendars, private-calendar mappings, provider keys, app data, schedules, and
  PINs are kept. Message rotation state, message category preferences, and
  disabled weather sources are imported once from the browser's local store.
- The retired performance `profile` setting is removed on upgrade; every value
  it used to control is kept as saved.
- A 2.x release must declare the native kiosk runtime in its manifest; the
  installer and updater refuse a 2.x bundle that does not. The release bundle
  carries the kiosk for all five architectures, so it is larger than 1.5.26's.
- A failed 2.0.0 update rolls back to the 1.5.x browser display automatically.
  To choose the browser display deliberately, set `kioskRuntime: "web"` in
  `config/config.local.js` and reboot.
- A 1.5.x device is updated by its own 1.5.x updater, whose kiosk launcher keeps
  running until the session restarts. The 2.0.0 post-update check ends that old
  launcher so the session starts the 2.0.0 one, and the display moves to the
  native kiosk without a reboot. From 2.0.0 on, the updater's last line names
  the display runtime in use.

### Known issues

- On the native display, weather providers cannot be excluded by double-tapping
  their row in the `Weather sources` card; exclusions made on the browser
  display are imported but do not affect the native display's forecast.
- The first tap of a triple tap no longer pulses the moon, weather panel, or
  health pill; the triple taps themselves work as before.

## [1.5.26] — 2026-11-16

Dash-Go 1.5.26 is a correctness point release for the calendar recurrence
engine, wind-unit conversion, and birthday persistence: it stops inventing
dates in months that do not contain the event's day, converts wind speeds to
m/s correctly, and stores names containing "$" verbatim.

### Bug fixes

- **Recurrence no longer clamps missing days.** A monthly or yearly event whose
  day of month does not exist in a given month (a 31st-starting monthly event
  in February, a Feb 29 yearly event in a common year) is skipped rather than
  landing on the month's last day, matching RFC 5545 and the browser engine's
  existing behavior; both engines now agree.
- **The browser weekly engine honors WKST.** When a weekly rule declares a
  week start (e.g. `WKST=MO`), its week grid is anchored to that day instead
  of always using the house first-day-of-week setting, so the server and the
  browser produce the same dates for rules with an explicit WKST.
- **Wind speeds convert to m/s.** With `windUnit` set to `ms`, provider
  readings in mph or km/h are now actually converted (20 mph is 8.94 m/s);
  previously the raw number was labeled m/s, which also skewed the
  provider-agreement check in the weather blend.
- **Birthday names keep "$".** Names containing a dollar sign (e.g. "Toy $100
  Fund") are stored verbatim; previously, re-saving the birthday list expanded
  "$" as a regex capture group and silently corrupted the stored name.

## [1.5.25] — 2026-11-11

Dash-Go 1.5.25 is a performance point release for the software-rendered kiosk:
it makes the once-per-second clock tick cheap, stops recurring UI work from
repainting the whole page, and shows the Google sign-in QR in the same present
it is armed.

### Performance and reliability

- **The clock tick no longer repaints the dashboard.** Tick timing now
  re-anchors to the wall-clock second boundary every tick (it no longer drifts
  after page stalls, NTP steps, or overlay pauses), unchanged glyphs are never
  written (a seconds-only update touches one text node), and the clock box is
  layout- and paint-contained with a fixed-width seconds cell, so each tick
  repaints the clock area only.
- **Recurring work writes only on change.** The minute-level health and
  night-dim cycle leaves the footer pill and the page transform untouched when
  nothing changed, and the sidebar's scroll-edge fade uses a static gradient
  overlay instead of a mask that forced the whole list to re-raster on every
  repaint.
- **The message fade and swap share the tick's present.** On the Lite profile
  the compliment fade advances in steps sized by a one-shot present-budget
  probe (how many frames the engine can actually show), the text swap lands on
  the next clock tick, and the fade window is scheduled to stay inside one
  second — a 170 ms present budget costs the same work as before, never more.
- **Press feedback and shadows cost less on Lite.** Radar, weather, and button
  presses use plain opacity instead of software brightness filters, and the
  popup sheet, radar canvas, and sign-in panel drop their large soft shadows on
  the Lite profile where the border already defines the edge.

### Improvements

- **The Google sign-in QR appears in the same present it is armed.** The
  dashboard now long-polls the display endpoint (held up to 30 seconds until a
  display arms) instead of sweeping it every 5 seconds, so the kiosk shows the
  QR immediately when setup is started from the phone terminal.
- **The memory snapshot reports swap activity.** Control → Memory snapshot now
  includes a pswpin/pswpout rate sampled over 2 seconds from /proc/vmstat, so
  sustained memory pressure is visible instead of discovered later.
- **The kiosk log records the WebKitGTK release it launched with**, so a later
  performance complaint can be traced to the engine that produced it.

### Security

- **The release moves to Go 1.26.11.** Advisory GO-2026-6859 (an HTTP/1 `MaxBytesReader` header race that can crash a `net/http` server) was published after 1.5.24, with the fix in the **go1.26.11** patch. The server binary embeds the standard library, so the fix ships to the device in this release rather than only clearing the build gate. The pinned `govulncheck` (v1.5.0) reports no reachable known vulnerabilities on the bumped tree; the gate is fail-closed and had blocked this release until the patch release landed.

### Known issues

- On WebKitGTK 2.54.x the dashboard's base rendering costs roughly a
  whole-window repaint per update. This release removes the application's
  share of that cost but cannot change the engine itself; Dash-Go keeps
  running the 2.52 series on its managed devices, and every change here keeps
  working there.


## [1.5.24] — 2026-11-05

Dash-Go 1.5.24 continues the stabilization work against the kiosk's software-rendered WebKit: it removes the remaining compositor-era layer hints from the dashboard's resident panes, replaces the alert bar's infinite `filter` pulse with an opacity pulse, and closes the silent-failure class — refresh CLIs that reported success while the calendar manifest or event cache had failed to refresh, and three loaders that swallowed corrupt state files and presented the damage as "signed out" or "no feeds". On the server side, `/api/calendars` no longer rescans the calendar directory on every GET, the weather payload and the Content-Security-Policy header stop being re-read and rebuilt per request, and geocoding reuses one HTTP client instead of paying a new TLS handshake per call. The message schedule's end-before-start rollover is now DST-safe.

### Bug fixes

- **Refresh CLIs no longer report success when the refresh failed.** The holiday and ISS-pass one-shot jobs discarded errors from the manifest regeneration and the event-cache refresh and exited 0 regardless, so the dashboard kept serving stale events with no signal. Both CLIs now print the failure to stderr and exit non-zero (consumers are cron lines and a `|| true` wrapper, so no new alerting behaviour), and the event-cache refresh logs a failed manifest regeneration instead of discarding it.
- **A corrupt state file no longer looks like a signed-out or empty dashboard.** The todo token store, the todo list index, and the cached event-source metadata silently swallowed decode errors and fell back to empty state. Each now writes one diagnostic line before falling back, so the log shows why the state was reset.
- **A calendar-manifest regeneration failure is logged.** The calendar service previously discarded the regeneration error and served whatever was on disk; it now records the failure and keeps serving the previous manifest.
- **A message schedule whose end time precedes its start survives a daylight-saving changeover.** The one-off rollover added a fixed 24-hour span, which on a 25-hour fall-back day expired the message an hour early; it now rolls to the next calendar day.

### Performance and reliability

- **Resident panes no longer carry compositor layer hints.** The calendar scroll container and the sidebar's Agenda and 14-day panes carried `will-change:scroll-position` and `translateZ(0)` from a compositor-based rationale. The kiosk runs WebKit with compositing disabled, where the hints cannot buy a fast path but can force a separate raster surface; they are removed and the panes keep their paint containment.
- **An extreme-weather alert pulses opacity, not `filter`.** The alert bar and tab pulsed `filter:brightness()` continuously for as long as an extreme alert was displayed — a continuous software repaint under the disabled compositor. The pulse now animates opacity with the same 2.2 s rhythm, and under the Lite profile the tap pulse drops its `filter` stage as well.
- **`/api/calendars` stops rescanning the calendar directory on every GET.** The endpoint regenerated the whole manifest — directory scan, per-file headers, compare, possible rewrite — on each request. It now serves the cached manifest, validated by one file stat per GET, so a manifest rewritten by an external refresh job is still picked up on the next request; regeneration still runs on the mutation and refresh paths.
- **The weather payload and the Content-Security-Policy header are cached.** `/api/weather` re-read and re-parsed the weather cache file on every call, and the security middleware rebuilt the CSP — settings read, URL parses, sort, string build — on every request including each static asset at boot. Both now hold a parsed/immutable value keyed by the file's mtime and size and rebuild only when the source changes.
- **Geocoding reuses one HTTP client.** The three geocode call sites constructed a fresh `http.Client` per request, paying a TLS handshake on every cold geocode; they now share one client with the same 8-second timeout.
- **The calendar header stops constructing a locale formatter per render.** `renderCalHead()` built a new `Intl.DateTimeFormat` for the abbreviated weekday on every render; it is now built once alongside the long formatter.

### Build and release integrity

- **Race-detector pass over the concurrency-sensitive packages.** The SSE fan-out, calendar service, todo stores, settings service, and weather packages were run under `go test -race` before this release; no races were found.

## [1.5.23] — 2026-11-05

Dash-Go 1.5.23 fixes the calendar header that named the same weekday twice when the visible week crossed a daylight-saving changeover, and stops the calendar pane from re-rasterizing its whole grid every time another part of the dashboard repaints. It also makes four date-arithmetic paths DST-safe and removes two sources of needless style invalidation.

### Bug fixes

- **The weekday header no longer repeats a day.** The header row stepped by `i × 86400000` milliseconds, so a week containing a DST changeover landed column two at 23:00 of the previous day and printed `Sunday Sunday Monday …` for the whole week (Nov 1 2026 was the fall-back Sunday). It now steps by calendar days. The Agenda's day list used the same arithmetic and stepped the same way; it now shares the calendar-day helper.
- **Weekly and bi-weekly message schedules count weeks by calendar days.** The week index was floor-divided from a millisecond span, so a span crossing a changeover could report one week index too low and skip a scheduled message. The index is now computed from a rounded day count.
- **Unbounded `DAILY`/`WEEKLY` recurrence series no longer skip an occurrence after a changeover.** The fast-forward step that jumps a series into the visible window rounds the day count before dividing, so a 25-hour day cannot land the series one step short.

### Security

- **`golang.org/x/net` is bumped to v0.62.0 for GO-2026-6860.** The advisory is reachable from the notification dispatcher through Apprise's HTML parsing (`html.Parse`); `govulncheck` now reports no reachable known vulnerabilities.

### Performance and reliability

- **The calendar pane's edge fade is a static overlay, not a mask on the scrolling grid.** With compositing disabled on the Pi, a `mask-image` on a scroll container re-rasterizes the entire masked subtree on every repaint of the window — the calendar repainted its whole grid whenever the rotating message refreshed, which is what made event tags flicker and land a pixel off. The fade is now one flat gradient painted over the pane, with the same 26 px band and the same colour.
- **The Lists dock writes its visibility only when it changes.** The dock rewrote the same `hidden` and `aria-hidden` attributes on every stream frame; an attribute write is a style invalidation even when the value is identical.

## [1.5.22] — 2026-10-23

Dash-Go 1.5.22 fixes three things the kiosk made visible in the field: the weather sidebar's UV and air-quality pills no longer clip at the edge of the column when both pills do not fit one line — they wrap to a second line instead; two rotating-message sources stop leaking raw HTML markup into the ticker line; and the message refresh schedule gains a second daily window plus a boot-time catch-up, so a day when the 05:17 refresh is missed (the device was down, or it rebooted afterwards) heals itself at the next window or the next boot instead of leaving the section stale for a full day.

### Bug fixes

- **The air-quality and UV pills no longer clip.** The pill row in the current-conditions block wraps to a second line when the sidebar column is too narrow to hold both pills, instead of being cut off at the edge of the block.
- **HTML markup no longer leaks into the rotating messages.** The ZenQuotes source now reads the feed's plain-text field (its HTML variant was surfacing as tags on screen), and the Wikimedia featured-article line now uses the plain page title (the feed's display-title field carries HTML markup).

### Improvements

- **The message refresh heals a missed day.** Alongside the 05:17 refresh, the scheduler now runs a second daily refresh at 17:17 and a boot-time catch-up 120 seconds after any boot, both through the same low-priority, bounded refresh job. No new resident process and no new work on the running server: the existing one-shot job simply has two more windows to run in.

## [1.5.21] — 2026-10-14

Dash-Go 1.5.21 makes the rotating Messages band readable by construction. Instead of forcing every line to fit at whatever size the screen allows, the kiosk now targets a per-tier readable floor (16 px and up for long lines) and, when a non-priority message cannot reach that floor within three lines, it is dropped and replaced — up to four re-picks, then the shortest remaining candidate as the last chance, and if even that is unreadable the current message stays. The work itself moved off the visible moment: the pick and its fit now complete while the previous line is fully visible and static, and the new text is written only after the fade-out, with the fade-in starting one frame after the layout verifies. The same band now carries more of the household's own content: a built-in pool of 278 verified, household-safe quotes, facts, trivia, history, riddles, wellbeing, and family lines ships inside the binary (so the section works with no internet at all), and two new kid-safe online sources join the rotation alongside the trivia and history sources that were already there.

### Features

- **Unreadable messages are dropped, never forced.** Non-priority lines that cannot reach their tier's reading floor within three lines are replaced by readable ones (bounded at four re-picks, with a shortest-remaining last chance); the kiosk never displays an unreadable line and never loops forever.
- **Built-in household content pool.** A reviewable, source-attributed pool of 278 quotes, facts, trivia, history, riddles, wellbeing, family, and warm compliment lines is embedded in the binary and fills the rotation when the online feeds are slow, stale, or offline.
- **New kid-safe online sources.** The trivia and history sources join the rotation by default on fresh installs, and two family-safe providers (positive messages and kid-friendly activities) add to the wellbeing and family pools.

### Improvements

- **The rotation works while the line is still.** The pick and its measurement now run while the previous message is fully visible and static; the new text is written only after the fade-out completes, and the fade-in begins one frame after the new layout verifies. No new timers, and no new work on the visible frame.
- **Readable-size tiers.** Long lines target 16 px or larger and may use up to three lines; the base (non-Lite) rendering path is unchanged — it still fits up to five lines at 26 px and down, exactly as before.
- **Family board lines are bigger.** The family board's small text steps up from 12 px to 14 px, and the compliment lines gain a small layout containment hint so a text change cannot ripple into the rest of the sidebar.
- **Rotating feeds are capped before display.** Quotes, trivia, facts, and history lines longer than 200 characters are dropped before they are shown, so a long feed line can never crowd out the weather or force a mid-line break.

### Bug fixes

- **Long lines can no longer break in the middle of a character.** The text limiter now counts characters the way the screen renders them, so an accented, multibyte, or emoji line is never cut in half of a character.
- **Duplicated and unused front-end code removed.** A second copy of the compliment styling block, an unused spacer element, and two unused helper paths were deleted, keeping the change set small.

### Upgrade notes

- The front-end bundle grows by about 13.6 KB net (owner-approved): this is the size of the new readable-fit contract and the hidden Lite color-fade modes, offset as far as the plan allows by the removed dead code. The base dashboard's fade behavior is unchanged, and a controlled A/B on the kiosk found no measurable difference between the current fade and none, so the existing fade remains the default.

## [1.5.20] — 2026-10-11

Dash-Go 1.5.20 adds a household-safety content filter to the rotating Messages section so that poor-taste jokes and quotes are removed before they ever reach the screen. It is one check at the single point every message passes through on its way to the kiosk, scoped to the joke and quote feeds: any line that names sexual violence or a person publicly identified with it is dropped — in the clean, joke, and opt-in adult feeds alike, and in owner-edited text too, so re-adding a blocked phrase through the editor does not surface it. The list ships with a deliberately tight built-in set (the sexual-violence terms and the quoted names Bill Cosby, Jared Fogel, and Harvey Weinstein, each chosen to carry little chance of colliding with an innocent line), and the owner can extend it without a code change: keywords appended to the JSON array at `message-keywords.json` next to the other message settings take effect on the next read of the cached feed. Matching is case-insensitive and whitespace-tolerant; a single word must match as a whole word so "rape" never fires inside "grape", while a multi-word name matches the phrase as written.

### Features

- **A content filter blocks poor-taste jokes and quotes before display.** Every item in the joke, quote, and opt-in adult feeds is checked against the content blocklist at the one shared choke point it passes through on its way to the screen. A match drops the item for that read — it is not shown on the kiosk and is not replaced with a visible error.

- **The filter is scoped to the feeds it guards.** Only the `jokes`, `quotes`, and `nsfw-jokes` categories are filtered, so a legitimate trivia answer, "this day in history" line, riddle, fact, or wellbeing nudge can never be eaten by the filter.

- **The blocklist ships with built-in household-safety defaults.** The first list covers the examples the owner named: the words "rape", "rapist", "pedophile", "pedo", and "molester"; the phrases "child abuse", "child molestation", "child molester", "child grooming", and "underage"; and the quoted names "Bill Cosby", "Jared Fogel", and "Harvey Weinstein". The set is deliberately tight so it collides with no innocent line; broader netting (e.g. "predator", "groomer") is left to the owner to add.

- **The owner can extend the list without a release.** A JSON array of keyword strings at `message-keywords.json` in the message settings directory adds to (never replaces) the built-ins, is deduplicated against them, and takes effect on the next read of the cached feed. Invalid or blank entries are ignored.

### Improvements

- **Matching is whole-word for single keywords and phrase-based for names.** A single-word pattern must match as a whole word so "rape" does not fire inside "grape" or "rap", while a multi-word pattern matches the phrase as written because it is already specific. The check is case-insensitive and tolerant of irregular spacing.

### Upgrade notes

- The filter runs on the final displayed text, including owner edits: editing a joke or quote to re-introduce a blocked phrase is dropped rather than surfaced. No settings or device layout change; the existing remove/edit message controls are unchanged.

## [1.5.19] — 2026-10-10

Dash-Go 1.5.19 removes per-frame work from the calendar's scroll path on Lite. The week-row culling controller rewrote its cull marker on all thirteen week rows on every scroll frame, then again on the post-scroll settle, and again when the warm window was released — even though the window was usually identical, in which case every one of those writes was pure overhead. A marker write is an attribute mutation, so it invalidates style on the row; on the single-core Pi Zero 2 W that was the dominant steady-state cost of scrolling the calendar, and it is what the owner reports as "slow to start". This release writes a marker only when a row genuinely enters or leaves the warm window, and a scroll event that moved nothing no longer rebuilds the window it just discarded. The cull window, the 250 ms warm hold, the pane-edge fade, and the snap-back timing are all unchanged, and nothing new runs on the device. The release also moves the build to Go 1.26.9 and `golang.org/x/net` v0.60.0, closing standard-library and `x/net` advisories published since 1.5.18.

### Performance and reliability

- **The calendar's week-row cull no longer rewrites markers it already set.** `calendarWeekCullApply` computed the warm window and then wrote `data-cull-near` across every one of the thirteen week rows whether or not it had changed. It now writes only the rows that actually entered or left the window — the same membership test the Agenda/Weather list path (`dashboardListOverscanApply`) has always used. The guaranteed no-op passes (the warm release after a settle, and any frame where the window did not change) now cost zero DOM writes instead of thirteen.
- **A scroll event that moved nothing now costs nothing.** `calendarWeekCullOnScroll` treated an event with no measurable movement as real work: it cancelled the warm release timer, dropped the warm window, and re-armed the settle timer — tearing down and rebuilding the identical window. It now returns immediately when the container has not moved and no frame is already queued, leaving the armed warm window intact. Pi touch gestures open with sub-pixel scroll events, so those are exactly the first frames of a gesture.
- **Removed a wasted geometry search from every frame.** `calendarWeekCullTarget` computed the visible range and then discarded it, because the row-window helper recomputes it from the same cached metrics. The dead computation is gone. As before, the scroll path reads only cached geometry and never forces layout.

### Improvements

- **One idle-window constant instead of two coincidences.** With no scroll direction established, the cull window borrowed the behind-travel overscan constant for its forward edge, while a dedicated `CALENDAR_WEEK_CULL_IDLE_OVERSCAN` sat unused. The idle path now reads the idle constant. The value is the same (one row either side), so the window is unchanged; the two windows simply can no longer drift apart if one is tuned later.
- **Removed the now-unreachable `calendarWeekCullVisibleRange`** helper.

### Security

- **The release moves to Go 1.26.9 and `golang.org/x/net` v0.60.0.** Eleven advisories published since 1.5.18 cover the Go standard library's `net/http`, `crypto/tls`, `mime/multipart`, and `os` (GO-2026-6603 through GO-2026-6617) with fixes in **go1.26.9**, and `golang.org/x/net` with fixes in **v0.60.0**. The server binary embeds the standard library and `x/net`, so these fixes ship to the device in this release rather than only clearing the build gate. `golang.org/x/crypto` moved v0.53.0 → **v0.57.0** as a transitive requirement of the new `x/net`. The pinned `govulncheck` (v1.5.0) reports no reachable known vulnerabilities on the bumped tree; the gate is fail-closed and had blocked this release until the patch releases landed.

### Build and release integrity

- **The no-rewrite guarantee is asserted, not assumed.** `calendar-week-cull-overscan-smoke.mjs` now wraps each fixture row's dataset in a counting proxy and proves that re-applying an unchanged warm window performs zero marker writes, and that a zero-delta scroll event performs neither a marker write nor a timer schedule. Run against the 1.5.18 controller, the same assertions report 24 writes and fail — so the test measures the fix rather than passing vacuously. All existing cull assertions (idle window, directional 1-behind/2-ahead travel, prewarm, settle, warm release) still pass.
- **The Doctor release smoke no longer inspects the build host's live state (found, not caused).** `doctor-smoke.sh` judges a synthetic fixture, but it sealed only the fixture's own config paths (`DOCTOR_XSESSION_FILE`, `DOCTOR_AUTOLOGIN_FILE`) while the managed LightDM lookup kept reading the machine's real `/etc/lightdm` and `/usr/share/lightdm/lightdm.conf.d`. On a Linux build host that has a display manager installed and its own autologin configuration, the post-repair scan reported a planned LightDM repair, so the smoke's "no automatic repairs are currently planned" assertion failed and the build stopped at the packaging gate; it had passed on hosts without `pgrep`/`lightdm` by accident. The smoke now seals `DASH_LIGHTDM_ROOT` and `DASH_LIGHTDM_VENDOR_DIR` to empty fixture paths, so it tests the fixture on any build host. Test-hermeticity only: no shipped script, installer, or kiosk behaviour changes.

### Upgrade notes

- No configuration or data change, and no user-visible change. The cull window (one row behind and two ahead while travelling, symmetric one row either side at rest, 250 ms warm hold after scrolling stops), the calendar's pane-edge fade, and the idle snap-back timing are all as they were.

## [1.5.18] — 2026-10-01

Dash-Go 1.5.18 widens the rotating-message section's offline content. The local fallback pools — the lines that keep the sidebar rotating when the dashboard has no network — were the thinnest content in the section, so the quote, joke, and fact pools grew substantially. This is a pure data change to the server's local pools: the same nine categories and twenty-nine providers, the same measured fit and fade, the same local-first rotation — and no new process, timer, code path, or JavaScript on the device.

### Features

- **More offline quotes and inspiration.** The local quote pool grew from 20 to 30 lines, adding steady, household-calibre affirmations (on pace, rest, small kindness, and gratitude) so the sidebar keeps offering something warm even fully offline.

### Improvements

- **More offline jokes.** The local joke pool grew from 16 to 28 clean, dad-joke-style lines, so the joke rotation has more variety before it repeats in a low-signal household.
- **More offline fun facts.** The local fact pool grew from 16 to 25 verified, household-safe facts (animals, space, the human body, and everyday science). Entries were kept to statements that are true and free of internal punctuation the measured fit would have to re-wrap.

### Build and release integrity

- **No device-visible behavior change.** The change touches only `internal/messages` local pool data; provider chains, the 25 s refresh budget, the local-fallback selection, and the message fit/fade contract are all unchanged and re-verified by the message source, fade, and holiday catalog smoke tests.

## [1.5.17] — 2026-10-01

Dash-Go 1.5.17 makes the radar popup open faster in both profiles. The standard overlay and the Lite snapshot no longer pay their provider-independent round trips one after another: the base map and the RainViewer frame index start downloading at the same moment as the local status request, so the first painted frame arrives sooner. Nothing about what is shown changes — the same tiles, the same frames, the same bounded pools, and no new processes, timers, or persistent code.

### Performance and reliability

- **Standard radar starts three round trips instead of finishing them in series.** The OSM base tiles, the RainViewer frame index, and the local status request are issued together at overlay open; the radar layer renders as soon as its inputs land. On the reference Wi-Fi this removes roughly the frame-index round trip (~0.5 s) from every open. An optimistic frame index is consumed only when the resolved provider is RainViewer; a failed optimistic fetch falls back to exactly the previous single-attempt behavior.
- **Lite radar prewarms its base while the status and frame-index round trips are in flight.** The bounded base tile plan depends on neither response, so its detached loads are kicked at open and the compositor awaits the very same promises — no extra requests, the same two-request base pool, the same complete-coverage and partial-failure semantics. The prewarm is cancelled and cleared on rebuild and close.
- **The keyed radar tile proxy reuses one connection pool.** Tomorrow.io, Weatherbit, and Xweather households no longer pay a fresh TCP/TLS handshake per tile; the per-request 12 s deadline moved from a throwaway client to the request context.

### Build and release integrity

- **A release-blocking smoke marker had rotted.** The `touch-radar-smoke` assertion for the bounded Open-Meteo decoder still pointed at an `io.LimitReader` that moved into the shared `readWeatherResponse` decoder in 1.5.13; it now asserts the wiring and the shared bound where they actually live. Two radar markers follow the moved Lite base loader.

## [1.5.16] — 2026-10-01

Dash-Go 1.5.16 makes the hybrid map preview faster. The ArcGIS export provider fetches its imagery and label layers concurrently instead of one after the other, so a hybrid preview now pays the slower of the two requests rather than their sum. Nothing else changes: the rendered image is identical, a missing label layer is still tolerated, an imagery failure still fails the render, and no new process, timer, or code path runs on the device.

### Performance and reliability

- **Hybrid map previews render in roughly the time of one export instead of two.** The imagery and boundary-label export requests are issued together over the shared connection pool, cutting the export provider's wall time by about the label round trip on every cold hybrid render and every prewarm pass. A test proves the two requests are genuinely in flight together and that both failure semantics — imagery failure fails the render, label failure is skipped — are unchanged from 1.5.15.

## [1.5.15] — 2026-10-01

Dash-Go 1.5.15 removes work and reclaims disk. Map previews fetch their tiles in parallel over one shared connection pool instead of one fresh connection per tile, every render is bounded by a single deadline instead of stacked timeouts, and the map caches stop paying full directory scans and cache re-reads on every popup. Housekeeping now prunes the multi-hundred-megabyte update-rollback leftovers that had been sitting on the device since June.

### Performance and reliability

- **Map previews load several times faster cold.** Tiles are fetched in parallel — capped at three in flight, draw order preserved — over one shared transport with warm TLS sessions, so a hybrid preview no longer pays a fresh handshake for each of up to twelve tiles. The first imagery failure aborts the remaining fetches instead of waiting out each one.
- **One bounded render deadline replaces stacked timeouts.** Each provider attempt is capped by a total ~6 s deadline, so a dead provider costs its own budget once rather than a per-tile timeout on every render.
- **Map caches stop rescanning after every render.** The image and tile cleanup directory scans now run at most once every twelve hours; caps, ages, and explicit clears are unchanged.
- **Repeated map popups skip the geocode cache re-read.** Successful geocode results are memoized in memory, validated against the on-disk cache file so any external change wins immediately.
- **Re-opened map popups revalidate instead of re-downloading.** Cached map images now carry an ETag, so a second open answers `If-None-Match` with a 304 rather than shipping up to ~400 KB again.
- **Prewarm renders the configured style first.** The mapImageStyle the household actually sees is generated before the rarer variants, so the most-used image is ready earliest.

### Bug fixes

- **A shutdown whose grace period expires is no longer a failed unit.** A regression test now proves the fixed 1.5.14 behavior end-to-end: a planned stop that outlives its drain window still exits cleanly, the shape behind the historical `context deadline exceeded → status=1/FAILURE` restart recorded on the device.
- **Interrupted-update recovery no longer logs a benign condition as an error.** Crash recovery for an externally launched update job regularly finds no matching action-history entry; that is context, not a fault, and the log line now says so.

### Improvements

- **Housekeeping reclaims stale update-rollback disk.** Failed and pending rollback payload trees older than fourteen days are pruned, keeping the newest snapshot of each kind and preserving the tiny `failure-reason.txt` / `payload-files.txt` evidence from pruned trees. A fresh pending snapshot — the running update — is never touched, and a smoke test proves it.
- **Doctor set-aside weather caches are capped to the newest one** instead of accumulating indefinitely.
- **The HTTP static handler moved to its own file** with no behaviour change, keeping both server sources comfortably inside the navigability limits.

## [1.5.14] — 2026-09-30

Dash-Go 1.5.14 is a correctness-and-responsiveness release. It fixes a wrong temperature shown to National Weather Service households, makes an open day or event popup follow the data it is actually showing, and removes work from the two surfaces the household touches every day.

### Bug fixes

- **A wrong number on the kiosk.** The feels-like metric is now guarded, so a source that omits apparent temperature — the National Weather Service does — can no longer render a false `Feels 0°` beside a correct temperature. The guard keeps the value as one atomic metric token, and a test now asserts the unguarded form cannot return.
- **Visual Crossing hourly data was silently empty.** Its hourly entries publish a time-only clock (`00:00:00`) that belongs to the day above them; the shared normalizer needed a full stamp, so every row was dropped and the source reported success while contributing nothing. The adapter now joins the day's date to the hour's clock, accepts a full stamp unchanged, and refuses to invent a date when one is missing.
- **Air quality no longer retries a dead endpoint on every refresh.** A failing air-quality request now keeps serving the last good reading and opens a short cooldown (shorter than the cache's own freshness window) instead of being re-attempted on every weather refresh and again on each browser retry.
- **A refresh no longer snaps the agenda to the top.** A gesture that arrives while the agenda is rebuilding used to abandon the scroll restore entirely, and because the list is cleared before it is rebuilt, the restore left the viewer at the top. The restore now skips the element anchor for that rebuild but still restores the captured offset — and if the viewer has moved the list themselves, it does not touch it.
- **The calendar no longer writes over a live gesture.** The calendar captured its scroll position and wrote it back with no input check at all, while the agenda had one. The same rule now covers both panes: a gesture that lands during a rebuild owns the position.

### Improvements

- **An open popup now follows the data.** A day or event popup held across a calendar commit re-renders from the new data instead of continuing to show events that no longer match the grid behind it. The day popup rebuilds in place, keeping the active view and the reader's scroll position; the event popup swaps only the details that data can change, leaving the deferred map and the writeback row alone, and reopens when the event's location moved. A deleted event closes the popup, but only when the calendar actually has data.
- **The Lite day popup's List view stages in bounded chunks.** Its first sixteen rows commit with the shell, so rows and the initial position exist immediately, and the remainder lands in bounded frames — a busy day no longer builds in one frame.
- **App-owned household popups paint before the round trip.** Chores and maintenance popups now show the rows the calendar already named while the day projection is in flight, labelled as still checking and not actionable until the server supplies its identifiers. Their reads are cancelled when the popup closes; a completion the household just asked for deliberately is not, because closing the popup must not discard it.
- **The weather review surface explains more of the blend.** Source notes now cover current-condition disagreement (temperature, feels-like, humidity) and hourly provenance, so an hourly view that quietly fell back to a single provider is visible rather than implied.
- **Popup shell and content latency is measurable on the device.** Lite profiles now emit bounded timing marks for the shell, first content, settled state, deferred map, and late writeback actions, against a stated budget, so the next round of tuning is measured rather than guessed.
- **Provider failures keep credentials out of local records.** A provider error quotes the full request URL, and Go renders a timeout that way, so a stored error used to carry the API key in cleartext into the rate-state file and onto the Control surface. Credential query values are now redacted at the point of capture.

### Performance and reliability

- The Lite calendar's row-culling and list-overscan controllers now re-arm their settle timers inside the animation frame they already coalesce, so a scroll burst costs no timer churn instead of one re-arm per scroll event.
- The cull prewarm window is now covered by a fast-flick fixture rather than an assumption: a four-row jump in one event leaves every row intersecting the viewport warm, which is why the window was left unchanged.

### Build and release integrity

- `ui/js/weather.js` and `ui/js/calendar-grid.js` were split into focused modules — `weather-now.js`, `weather-moon.js`, `weather-review-notes.js`, `calendar-grid-spans.js`, and `calendar-grid-rows.js` — with no behaviour change, and the bundle manifest, asset-manifest test, and every smoke that reads those files were updated to follow the moved code.
- Added mapper coverage for the Visual Crossing hourly clock and the air-quality failure cooldown, plus behavioural tests for gesture-aware scroll restoration, popup live refresh, popup latency marks, and List staging.

## [1.5.13] — 2026-09-30

Dash-Go 1.5.13 brings hourly weather to every provider that offers it, adds two rotating-message categories from keyless public sources, and closes the message-feed and blending defects found while reviewing both sections.

### Features

- Added a **This day in history** message category using Wikipedia's keyless "on this day" feed, in two forms: curated anniversary entries and notable births, each shown with its year. Entries rotate through the section instead of repeating the same first lines, and the feed's uncurated event list is deliberately unused because it carries death and disaster lines a household kiosk should not rotate.
- Added a **Trivia** message category using Open Trivia DB, request-encoded so punctuation survives intact, restricted to household-safe subjects (science, computers, mathematics, mythology, sports, geography, history, animals, vehicles), with the rate limit reported as an ordinary provider error rather than a failure.
- Both new categories ship with local fallback pools, stay off until enabled in Dashboard Control, and rotate offline: the history pool holds prompts rather than invented anniversaries, and every trivia entry states its answer.

### Improvements

- **Hourly weather now comes from every provider that can supply it.** OpenWeather, Tomorrow.io, Pirate Weather, WeatherAPI, Visual Crossing, Weatherbit, AccuWeather, Xweather, Google Weather, and the National Weather Service all feed the hourly view, and six of them cost no additional provider request: five already returned hourly in the response Dash-Go was fetching and discarding, and Visual Crossing needs one added parameter that its plan counts as a single forecast record. Only NWS adds a request, and it is free and keyless.
- Hourly values are normalized to one local wall-clock shape before blending. Providers describe the same hour as a naive local time, an offset-bearing timestamp, or a bare UTC epoch; the browser unions hours by exact time identity, so mismatched strings previously collapsed the whole hourly view to a single provider. Every adapter now resolves its own zone, with the device zone as the fallback for providers that publish bare UTC.
- The blended hourly block is bounded to the three-day horizon the dashboard actually shows, so a sixteen-day hourly payload no longer reaches a Pi Zero browser, and it publishes its own provenance (contributing sources, row count, fallback state) like the daily block already did.
- Sunrise and sunset are now derived from the configured coordinates when a provider omits them. WeatherAPI, Weatherbit, and NWS return neither, so a household running those sources alone saw an empty sun row; provider-supplied values are still preferred when present.
- A two-source disagreement is now flagged at the field's disagreement threshold instead of one and a half times it, so the review surface stops presenting an averaged split as agreement.
- A single active weather source now publishes per-field provenance for current and daily values instead of an empty review surface.
- Weather source descriptions now state hourly availability and paid-plan requirements accurately, including Weatherbit's paid-only hourly endpoint.
- The rotating-message refresh now runs under one bounded deadline, so many enabled categories on a slow network cannot stretch the section past its normal cadence.
- The rotating-message provider chain was repaired after a live health audit: the quotes chain now leads with a verified live source, and a verified live community Quotable mirror, Stoic Quotes, and The Quotes Hub were added as additional quote sources. A quote feed that mixes aphorisms with long novel excerpts is bounded to a ticker line rather than clamped mid-sentence.

### Removals

- Removed the Numbers API provider. Both its `http` and `https` endpoints stopped answering with a usable payload, and no verified keyless replacement exists, so facts now rely on the remaining providers and the local pool.
- Removed the always-empty weather `alerts` field from the Go payload. No Go provider ever populated it; Dash-Go's severe-weather banners come from the browser's own NWS request, so publishing the field only advertised data that could never arrive.

### Build and release integrity

- Fixed the intermittent OAuth loopback test failures that made a 1.5.12 prepublication proof fail and pass on identical source. The two tests gave the local callback server the same one-second window they then polled for, so a loaded race-instrumented runner could lose to the server's deferred listener close and report a false `connection refused`. The server wait now outlasts the poll deadline by construction.
- Added a rotating-message catalog smoke that fails when a category loses its local pool, a provider loses its label or dispatch branch, an adult category is reached by a non-adult provider, a removed provider returns, or a fallback pool starts inventing dated content.
- Extended the weather blending smoke with cross-provider hourly union, the hourly horizon cap, hourly provenance, the two-source disagreement threshold, and single-source provenance.
- Added eight required source capabilities for this line, from message provider health and the refresh budget to hourly provider coverage, the hourly horizon, derived sun times, and the loopback test stability fix.

### Upgrade notes

- No manual migration is required. Existing settings, calendars, weather sources and keys, message selections, and local data remain compatible.
- The two new message categories are available but disabled until selected in Dashboard Control.
- Hourly weather appears automatically for every enabled source that provides it. Sources whose hourly data requires a paid plan (Weatherbit) continue to work daily-only until that plan is active; AccuWeather hourly uses the 12-hour endpoint available on its trial entitlement.
- Weather provider caches refresh naturally; no cache schema changed.

## [1.5.12] — 2026-09-30

Dash-Go 1.5.12 fixes a shutdown defect that made every application update record a failed dashboard-server unit, and turns off two pieces of background work a kiosk never needs.

### Bug fixes

- The dashboard server now exits cleanly when an update or restart stops it. A long-lived dashboard stream stays open by design, so the graceful shutdown always expired its grace period, logged `context deadline exceeded`, and exited 1 — which systemd recorded as a failed unit and a restart on every update. The server now releases long-lived streams as shutdown begins and treats an expired grace period as a normal stop. Measured on a Raspberry Pi Zero 2 W, stopping the server with a live stream went from an 8.0 s drain ending in a failed unit to an 11 ms clean exit.

### Improvements

- The installer now turns off two pieces of background work a kiosk never needs: the daily `man-db` man-page re-index, and `cloud-init`, which only provisions cloud and headless images on first boot. Dash-Go's managed security-maintenance policy is deliberately unchanged — `apt-daily` and `apt-daily-upgrade` stay enabled and scheduled on the nightly window the security helpers render.

## [1.5.11] — 2026-09-30

Dash-Go 1.5.11 removes the non-functional Word of the day message category and tightens the rotating-message section: local fallback pools are larger so offline days vary more, and multi-call fact providers now run under a bounded total deadline so a slow endpoint cannot stall the message refresh.

### Improvements

- Expanded the local fallback message pools for quotes, jokes, facts, riddles, wellbeing, and family prompts so offline and provider-failure days rotate through more variety instead of repeating the same handful of lines.
- Bounded the multi-call fact providers (Useless Facts and Numbers API) with a total request deadline so up to four sequential lookups can no longer exceed the refresh budget and block the rotating message section.

### Removals

- Removed the Word of the day message category and its random-word providers, which fetched a bare word and appended a hardcoded "a useful word to look up together" line without any real dictionary lookup.

## [1.5.10] — 2026-07-11

Dash-Go 1.5.10 strengthens Calendar and Weather reliability, hardens loopback and outbound-network security, reduces unnecessary Pi Zero 2 W work, and adds durable release-lineage checks while preserving existing user-visible workflows and data.

### Improvements

- Consolidated household-app lazy loading, Lite/Pi Zero profile recognition, destructive-action arming, shared on-screen keyboard rows, semantic JSON comparison, and major shell visibility state without changing existing interactions.
- Added source-aware Weather detail and telemetry, freshness-aware multi-provider blending, precipitation-resistant aggregation, condition-family voting, and median-nearest sunrise and sunset selection.
- Added per-source Calendar diagnostics for accepted, dropped, cancelled, superseded, and expanded events plus bounded parse timing and source errors.
- Added an explicit advanced control for private custom Open-Meteo endpoints while keeping normal Weather traffic and secrets behind the dashboard control server.
- Updated new-PIN guidance to recommend six to eight digits while retaining compatibility with existing four-digit PINs.
- Corrected Seasonal Décor descriptions to match placement in empty days and event days with measured clear space.

### Bug fixes

- Prevented last-known Calendar snapshots from renewing their own freshness timestamp when merely displayed and upgraded the browser snapshot to a versioned schema with truthful coverage metadata.
- Corrected Calendar invalidation for same-length description or location edits, stabilized generated occurrence identifiers, and added cancellation, revision selection, detached override, `DURATION`, and recurrence-exclusion parity across Go and browser parsers.
- Corrected imperial precipitation totals, Visual Crossing metric wind conversion, WeatherAPI snow probability, and Pirate Weather liquid-water-equivalent accumulation.
- Preserved successful current or daily Weather data when another call for the same provider fails, with explicit partial-result metadata instead of discarding the entire provider response.
- Made AQI nonblocking so forecast data paints immediately while a bounded same-origin follow-up adds cached air quality when available.
- Corrected Weather unit and detail controls to save settings before refreshing, with UI rollback when persistence fails.
- Added defensive clock and date element guards for optional or partial browser shells.
- Replaced the display-sleep boolean shortcut with a success-based, request-serial state machine covering failed screen-off requests, manual and scheduled wake, physical input, visibility return, schedule disable, and one bounded post-wake reconciliation.
- Moved expensive-operation cooldown acquisition behind authentication and semantic validation so malformed or unauthorized requests cannot block legitimate maintenance actions.

### Performance and reliability

- Restored patch-aware settings invalidation so narrow changes update only the affected Calendar, Agenda, Weather, alerts, clock, launcher, or geometry surfaces.
- Added server-cached AQI, parallel multi-call provider work, partial-result preservation, and stable NWS grid and AccuWeather location-key caches.
- Canonicalized provider caches to Celsius, metres per second, and millimetres so display-unit changes work immediately and do not trigger unnecessary provider requests.
- Serialized in-process Calendar cache generation and aggregate Weather refreshes, with bounded cross-process Calendar locking and provider cooldown persistence.
- Added conditional Calendar cache loading through ETag/304, source-digest reuse for unchanged files, and periodic full rehashing to detect same-size replacements with preserved modification times.
- Deferred minute-level visual writes while the display is asleep and performs one reconciliation after a confirmed wake.
- Reworked diagnostics probes to avoid login shells and stage bounded concurrent work while preserving the existing response fields.
- Removed redundant no-store URL timestamps, enabled deterministic builder-owned CSS minification, and removed a per-request static alias-map allocation.

### Security

- Added strict loopback Host and Origin validation, same-origin browser isolation headers, and a narrowed Content Security Policy with the first-paint bootstrap moved to a versioned external script.
- Replaced request-derived static file serving with rooted `os.Root` access and `ServeContent`, including the map cache and mutable ETag boundary.
- Hardened custom Weather networking with scheme and redirect validation, guarded DNS resolution, fallback across validated IPv4/IPv6 addresses, and explicit private-endpoint opt-in.
- Denied loopback, link-local, metadata, CGNAT, protocol-assignment, translation, tunneling, benchmark, documentation, multicast, site-local, and other special-purpose IPv4/IPv6 destinations, including mapped, NAT64, and 6to4 representations.
- Tightened mutating API fetch metadata so browser POST requests require same-origin while retaining headerless local administration tools.
- Replaced data-bearing Calendar and Weather HTML interpolation with text and DOM property updates while retaining reviewed internal SVG constants.
- Replaced local SHA-1 identifiers with versioned SHA-256 identifiers and safe compatibility/rebuild behavior.

### Build and release integrity

- Added a 24-capability source-feature contract covering the complete 1.5.10 line so later handoffs cannot silently omit accepted settings, Weather, Calendar, security, display-sleep, or release-workflow changes.
- Added focused `GOEXPERIMENT=jsonv2` validation, typed closed JSON boundaries, `omitzero` coverage, deterministic Weather cache keys, shared Go/browser ICS parity fixtures, and exact semantic/golden tests.
- Added direct cooldown-abuse, outbound-address, DNS-rebinding, rooted-serving, CSP, display-wake, Calendar rehash, source-handoff, and stable version/cache-buster coverage.
- Established one repository-ready source-handoff layout shared by CI, the Local Builder, and the GitHub Publisher while excluding AI guidance, generated bundles, binaries, mutable data, release artifacts, and builder-owned tooling.
- Split changed Weather, Calendar serialization, and POST-route sources by responsibility to remain within project navigability limits.

### Upgrade notes

- No manual migration is required. Existing settings, calendars, private-calendar mappings, provider configuration, local apps, display schedules, and four-digit PINs remain compatible.
- Calendar event caches rebuild once for cache schema 11 and fingerprint version 9; last-known browser snapshots migrate to schema 2 after the next successful current-data load.
- Existing Weather caches refresh naturally into canonical-unit entries. Display-unit changes no longer alter provider cache identity.
- Private custom Weather endpoints require the advanced opt-in and must resolve directly to RFC1918 or IPv6 ULA space; loopback, link-local, metadata, translation, benchmark, documentation, and other special-purpose destinations remain blocked.

## [1.5.9] — 2026-07-10

Dash-Go 1.5.9 expands the native Showcase contract, improves Debian security-maintenance recognition, refreshes calendar and weather artwork, and reduces background work on the Pi Zero 2 W while strengthening the source, builder, SBOM, and GitHub release workflow.

### Features

- Added the dormant-by-default native `dashgo-showcase/v1` contract for Dash-Go Showcase Studio, with an immutable application tree, isolated disposable scenario data, manifest-owned calendars, bounded cache preparation, an authoritative readiness endpoint, and a package-contract probe. Ordinary Dash-Go installations remain outside Showcase mode.

### Improvements

- Made the Showcase contract portable to Windows by isolating platform-specific locking, process, signal, directory-durability, disk-reporting, and detached-process behavior behind native helpers while preserving Linux appliance behavior.
- Expanded managed Debian security-maintenance eligibility to authenticated country mirrors, caching proxies, and mirrored local archives when their enabled base and `trixie-security` metadata is current and Debian-signed. Explicit repair remains opt-in and rolls back Dash-Go-owned source changes on failure.
- Refreshed seasonal, holiday, and observance calendar artwork together with every weather icon style and weather-summary metric icon while preserving static inline-SVG, five-artwork, and Lite-profile constraints.

### Bug fixes

- Corrected Showcase static-data routing on Windows by canonicalizing URL paths before applying the isolated-data allowlist and filesystem conversion, while continuing to reject drive-qualified and ambiguous paths.
- Corrected fixed local-calendar labels in event-edit states so calendar names and providers render as structured elements rather than stringified markup.

### Performance and reliability

- Minified builder-generated JavaScript without renaming classic-script bindings, reducing browser source volume while preserving cross-file identifiers.
- Reduced unchanged Calendar cache work by persisting validated summary and file-stat metadata, safely upgrading older metadata after one fallback parse, and avoiding a complete event-cache reparse when the source fingerprint and cache file are unchanged.
- Moved compact event-cache output onto the durable atomic-write path and removed the redundant timestamp query from browser cache requests.
- Added a `GOMEMLIMIT=96MiB` soft runtime target to both dashboard-service generation paths to keep Go memory growth bounded on low-memory appliances without imposing a hard systemd cap.
- Normalized floating-point artifacts in generated weather SVG coordinates without changing their rendered geometry.

### Security

- Hardened Debian source qualification by refusing insecure, trusted-without-verification, wrong-suite, missing-metadata, and incompatible Raspbian layouts with explicit Doctor reasons.
- Preserved strict Showcase static-data isolation and no-store behavior while adding URL-path canonicalization and regression coverage for Windows-shaped separators and native scenario delivery.

### Build and release integrity

- Added the Contract v1 Windows cross-compile and built-binary release probes so a source handoff cannot publish an undeclared, unbuildable, or misidentified native Showcase runtime.
- Made the public source handoff carry its full local/CI gate, GitHub verification workflow, and maintainer release instructions together.
- Standardized ShellCheck 0.9.0 policy, added an exact `go mod tidy -diff` gate, and retained fail-closed formatting, module, vet, test, race, browser, installer, package, checksum, and archive validation.
- Improved SPDX accuracy by deriving the Go runtime dependency inventory from authenticated module metadata embedded in all five released Linux binaries rather than treating graph-only or upstream test modules as shipped runtime dependencies.
- Added structured GitHub release notes sourced from the exact current-version changelog section, including canonical optional categories, pre-draft preview, source-asset agreement, and initial GitHub-body verification.

### Upgrade notes

- Existing event-cache metadata is accepted and upgraded automatically after one safe fallback parse; the browser-facing `events.cache.json` format remains unchanged.
- The dashboard service now uses a 96 MiB soft Go memory target. It is not a hard memory cap, and normal systemd restart behavior remains unchanged.

## [1.5.8] — 2026-07-04

### Calendar access and guided private accounts

- Clarified the calendar setup boundary: read-only iCalendar links remain view-only, while owned Google, iCloud, and compatible CalDAV calendars can use explicitly selected two-way synchronization.
- Added account-first private calendar setup with discovered calendar names, per-calendar read-only or editable state, first-sync-before-activation, and provider-aware migration guidance.
- Added Go-native Google OAuth for both computer-browser loopback and kiosk phone/tablet paste-back flows, plus guided iCloud and compatible CalDAV setup with owner-only credentials and draft cleanup.
- Hardened the vdirsyncer tool ladder with supported package, pipx, isolated Dash-Go virtual-environment, and explicitly approved user-level fallback paths; routine calendar work remains bounded and low priority.

### Update integrity, maintenance, and diagnostics

- Added managed Debian security maintenance for supported Debian and compatible 64-bit Raspberry Pi OS systems: security-only unattended upgrades, dormant backports pinning, bounded maintenance timers, and Doctor repair coverage without general feature upgrades.
- Corrected Doctor weather-cache location validation and kiosk duplicate detection so normal Pi launcher trees and healthy current cache schemas are not misreported as faults.
- Made payload replacement manifest-safe: package-owned selectors are preserved, post-commit and rollback trees are verified, and missing legacy selectors can be reconstructed for every shipped architecture.
- Added a one-time beta.6 selector-integrity bridge. A device still on `1.5.8-beta.6` can refresh its updater from the verified 1.5.8 bundle before its first ordinary stable update, so selector drift is repaired from the manifest-owned payload.
- Hardened installer-owned configuration editing: multiline `config.local.js` values are replaced safely, field names are treated literally, explicit JSON/string modes avoid accidental type coercion, and malformed JSON paths refuse silent data loss.

### Installer and kiosk resilience

- Added bounded retry behavior for verified release downloads and APT work, including clear package-lock guidance while preserving Dashboard Control’s narrow sudo permissions.
- Added pre-commit update storage checks, home/dashboard write probes, Lite-aware RAM guidance, and an explicit validated time-zone prompt for UTC or unset systems; Dash-Go never guesses a time zone silently.
- Prevented duplicate interactive installer runs, kept an approved sudo session alive through longer system work, and added clear reboot guidance after boot-affecting changes.
- Hardened the deliberate X11/LightDM/Openbox kiosk policy for Trixie-era systems by handling `greetd`, reporting active Wayland mismatches, and verifying LightDM’s configured/enabled state. Wayland kiosk support is not introduced.
- Added a concise local black/frozen-screen rescue route in the installer and README.

### Release assurance

- Added a required local/CI source gate covering Go module/vet/test/build work, formatting, ShellCheck, shell smokes, and Node/browser smokes, with a GitHub Actions verification workflow.
- Added regression coverage for selector recovery on all shipped architectures, beta.6 migration, update rollback, OAuth route behavior, Debian platform fallback, installer guardrails, and release identity/cache-buster consistency.

## [1.5.7] — 2026-07-03

### Calendar writeback safety and recurrence correctness

- Corrected recurring-series EXDATE remapping when a UTC-form DTSTART time edit crosses UTC midnight, preserving the excluded occurrence rather than allowing it to reappear. Explicit TZID/DST and floating-time recurrence coverage remains in place.
- Restricted vdirsyncer’s one-run empty-collection override to a verified final local-event delete for the exact selected source, pair, and collection. Ordinary deletes continue to use the normal empty-collection guard.
- Persisted that verified final-delete authorization for one bounded automatic retry across a failed targeted run or server restart. Every retry rechecks that the registered collection remains empty, and later non-final mutations or successful synchronization clear the authorization.
- Corrected writeback status reporting so zero-exit authorization skips and unrecognized wrapper outcomes are shown as attention rather than falsely reported as synchronized.

### Release documentation

- Updated the stable release contract, runtime cache-buster references, installation example, integration documentation, current-state record, and this changelog for 1.5.7.

## [1.5.6] — 2026-07-03

### Private calendar management and safe two-way synchronization

- Added user-led discovery and explicit per-collection activation for Google, iCloud, and compatible CalDAV calendars. Discovery remains review-only; every selected collection receives an exact local vdir mapping and an independently managed Dashboard source. Broad legacy mirrors remain read-only and preserved.
- Added local-first create, edit, delete, one-occurrence recurrence changes, and constrained simple-series management for eligible exact private calendars. Unsupported advanced recurrence, attendee/organizer, invitation, URL-feed, generated, and ambiguous provider-managed events stay explicitly read-only with clear guidance.
- Added targeted per-calendar vdirsyncer work, serial coalescing, low-priority execution, per-source status, and durable cron outcome reporting. A routine sync never performs broad discovery and never stores a permanent automatic conflict winner.
- Added Calendar Manager recovery for exact selected sources: targeted repair discovery, provider-specific authorization guidance, and PIN-gated one-shot conflict resolution that deliberately retains either the remote or Dashboard side for one affected calendar pair. Resolver configuration is temporary and owner-only; a bounded local snapshot precedes a remote-winner run.
- Hardened recurrence and vdir behavior: direct EXDATE values are preserved/remapped for supported series changes, detached overrides are matched safely, skip refuses an already-overridden occurrence, new overrides inherit the master sequence, duplicate UIDs remain fail-closed, and one Dashboard-initiated final-event delete may cross vdirsyncer’s empty-local guard for that single targeted run only.

### Update safety, installer clarity, and kiosk resilience

- Normal SSH and Dashboard Control updates now require a strictly newer compatible release. Equal versions are successful no-ops, lower versions do not downgrade a device, and repair remains the explicit same-version recovery path.
- Removed the unrelated weather-provider internet probe from private-calendar setup. Network failures are now diagnosed at the actual APT, pipx, Google OAuth/CalDAV, iCloud, or selected CalDAV operation with bounded, secret-safe wording.
- Retained Go-owned shutdown, durable file replacement, bounded background work, exact architecture staging, and Pi Zero 2 W-oriented low-memory safeguards across installer, service, kiosk, and calendar paths.

### Calendar experience and visual consistency

- Reworked Calendar Manager into one page-owned scroll surface, added clear healthy/neutral/warning/conflict semantics, and made selected-calendar editing state and live event capability updates consistent.
- Added Manage event and Manage recurring event flows, quick start and length controls, inclusive all-day editing, and theme-consistent conflict/recovery guidance.
- Replaced browser-native event-calendar selection with Dash-Go-owned touch-safe ownership and picker surfaces. Improved state hierarchy, focus treatment, pressed states, quick-time grouping, popup error emphasis, and theme-safe styling without WebKit-dependent color functions.

## [1.5.5] — 2026-07-02

### Responsive rendering across landscape and portrait showcase resolutions

- **Calendar event chips:** on displays narrower than 1500 CSS pixels the event time now sits on its own line, so titles wrap at word boundaries instead of splitting mid-word beside a wide time chip, and titles hyphenate cleanly when a long word must break. Event and span-bar titles step down two pixels at these widths for better density.
- **Weekday header:** header cells no longer spill into neighboring columns, and portrait displays up to 1150 CSS pixels wide show abbreviated weekday names so all seven days stay visible on narrow columns (previously Friday and Saturday could be clipped on 1080×1920 portrait walls).
- **Clock:** the sidebar clock caps its size against the actual sidebar width, so the seconds and AM/PM suffix can no longer overflow off the panel edge on squeezed layouts; default layouts are pixel-identical.
- **Scroll edges:** the calendar week rows, agenda list, and 14-day weather list fade out at their pane edges instead of cutting text mid-glyph.
- **Sidebar text:** agenda titles and weather descriptions break only at word boundaries with hyphenation, replacing eager anywhere-breaks.

## [1.5.4] — 2026-07-01

### Dashboard Control and installation clarity

- Consolidated Dashboard Control’s competing styling layers, restored visible selected and pressed touch states in every theme, stabilized the six-tab rail, renamed the household/preferences tab to Settings, and made card accordion behavior consistent.
- Replaced accidental auto-fit layouts with count-aware touch grids: five choices balance as centered 3 + 2, six as 3 + 3, and Quick Actions keeps an intrinsic content height.
- Restored the advertised installer menu actions for Control PIN, dashboard service, and SSH; made Demo Mode non-destructive by default; corrected Control gesture and setup wording; and made menu routing, timeout retention, customization retry, and weather-provider selection self-consistent.

### Security, diagnostics, and repair resilience

- Hardened Control and personal-inbox PIN state machines with strict verifier semantics, fail-closed configuration reads, persistent escalating lockouts, server-enforced every-open expiry, safer credential changes, and cross-origin API rejection.
- Corrected Doctor repair-number selection and non-interactive fix safety, added privacy-preserving rotating-message fit diagnostics, and made repair backups external to the application tree with actionable verified-bundle recovery guidance for a damaged server binary.

### Weather and generated-calendar correctness

- Canonicalized daily precipitation to millimetres before source blending, retained the browser as the single robust blend authority, and added daily low/high coherence protection.
- Fixed DST-safe every-N-days chore cadence, ISS error-payload preservation, stale schedule-override resilience, bounded/collision-aware occurrence moves, duplicate month-end payday generation, holiday landing correction, truthful seasonal and leap-day observances, and moon-output reporting.

## [1.5.3] — 2026-07-01

### Calendar décor and visual clarity

- Added five static calendar decals for every seasonal, holiday, and calendar-aware observance theme, with richer user-selected décor density retained on every performance profile, including Lite.
- Refined Bold and High Contrast weather SVGs and modest crescent earthshine detail while preserving the established theme and calendar rendering model.

### Low-power rendering discipline

- Kept the new décor static and render-bound: no decoration polling, added network work, animation, external SVG assets, raster images, SVG filters, masks, or gradients.
- Decals are inserted only during a normal calendar render or an explicit visual or theme setting change, preserving the existing Lite memory and background-work posture.

## [1.5.2] — 2026-06-30

### Household experience

- Improved Lite message fitting and footer safety, refreshed the built-in household message catalog, and added calendar-aware observance wording that respects configured holiday sources.
- Added editable local Household Schedules for Payday, Trash Pickup, and Recycling Pickup, including safe one-time day-popup corrections for Dash-Go-owned occurrences.
- Made Dash-Go-owned Chore Wheel, Maintenance, and Routine completion controls reversible when the durable household record can safely return to its prior state.

### Themes and calendar clarity

- Curated the theme picker into purposeful groups, retired the More catchall, intentionally excluded Back to School and Game Day, and retained touch-safe four-to-six-column preview grids with Seasons fixed at four columns.
- Added event-backed Holidays & Observances themes, including gated Hanukkah and Kwanzaa availability, and improved calendar-legibility tokens across selected existing palettes.

### Reliability, privacy, and maintenance

- Hardened weather cache identity, backup selection, trusted calendar-link backup/restore, runtime font delivery, control previews, and fixed local fallbacks without adding background dashboard work.
- Preserved trusted calendar-link targets under the Dash-Go user home and `/Calendars`; unsafe paths, special files, and unsafe link chains fail before live restore replacement.
- Corrected backup ordering to compare full timestamps directly and extended focused source coverage around the new behavior.

### Documentation and release workflow

- Updated installation examples and current-release documentation for the public GitHub Releases workflow.
- Consolidated the 1.5.2 beta development record into this stable release entry.

## [1.5.1] — 2026-06-29

### Documentation and showcase assets

- Added repository-owned Dash-Go Showcase Studio screenshots for the dashboard, weather details, radar, Apps launcher, Family Message Board, Dashboard Control, themes, and future gallery use.
- Re-encoded every repository screenshot as a uniform `2034 × 1144` RGB PNG with no EXIF, XMP, ICC, text, timestamp, author, comment, GPS, or software metadata.
- Added a focused README screenshot gallery and linked the complete project screenshot set under `docs/screenshots`.
- Reduced the Raspberry Pi Imager visual walkthrough to one retained orientation image while preserving the full written headless-installation workflow.
- Preserved the 1.5.0 functional application, installer, updater, and UI baseline; only normal stable-release identity, browser-cache, and map user-agent references changed.

## [1.5.0] — 2026-06-29

### Product and interface

- Refined Dashboard Control, the shared on-screen keyboard, controls, buttons, and input styling for a more consistent touch workflow.
- Made the shared keyboard start with Shift active and added a context-aware affirmative key that completes the field’s existing action before closing the keyboard.
- Corrected light-theme input treatment and Family Message Board keyboard/scroll layering so normal form scrolling remains usable without a native scrollbar drawing over the keyboard.
- Kept Dashboard Control calm at opening, with cards collapsed until the user chooses a section.

### Reliability and household data

- Hardened calendar recurrence handling, including imported recurrence exceptions, timezone/DST behavior, recurrence-cache invalidation, and bounded generated feeds.
- Strengthened update coordination, stale-job recovery, rollback truthfulness, package-update locking, and kiosk return-to-dashboard behavior.
- Added tighter HTTP request/body limits and durable-write guards without changing normal loopback, PIN, or household-action behavior.
- Removed obsolete internal façades and verified that retained runtime paths remain purposeful.

### Architecture and maintainability

- Completed the 1.5 domain-boundary cleanup: semantic browser source names, manifest-owned browser order, and focused Go internal packages with narrower service boundaries.
- Preserved the local builder as the owner of generated browser assets, binaries, package validation, checksums, and GitHub Release asset preparation.
- Retired release-numbered test naming and the completed in-source architecture/refactor ledger in favor of domain/outcome test names and durable AI guidance.

### Setup and documentation

- Made fresh installations default to the stable release track.
- Rewrote the README around Raspberry Pi OS Lite and Raspberry Pi Imager, including an SSH-first visual setup path for a new headless Pi.
- Condensed current-state and release-history documentation around immediate operational truth and stable milestones.

## [1.4.4]

- Improved low-power dashboard rendering, calendar geometry, directional scroll overscan, idle return behavior, message fitting, and Dashboard Control layout stability.
- Deepened app lifecycle, touch, OSK, local-first data, and provider-integration safeguards across household tools.
- Strengthened package, installer, and browser source-structure checks for the local builder.

## [1.4.3]

- Added and matured household tools including People, Family Message Board inboxes, Chore Wheel, Maintenance, Routines, local To Do, Grocery, and optional Microsoft To Do synchronization.
- Improved update progress, backup/restore, Calendar Visibility, installer repair behavior, theme polish, diagnostics, and terminal access controls.
- Added optional Apprise-Go notifications with server-side secret handling and bounded delivery behavior.

## [1.4.2]

- Improved radar behavior, event/day overlays, Dashboard Control organization, display responsiveness, and kiosk resilience.
- Expanded Doctor/repair coverage and strengthened the transition to Go-owned runtime behavior.

## [1.4.1]

- Focused on stable operation: installer recovery, Doctor/repair clarity, autologin and kiosk recovery, health reporting, and low-memory appliance behavior.

## [1.4.0]

- Established the Go dashboard control server as the active runtime and release baseline.
- Preserved the kiosk-oriented browser experience while moving runtime control, update, diagnostics, and configuration behavior away from the retired Python service.

## Earlier releases

Earlier Dash-Go releases established the calendar/dashboard foundation, weather and message experience, theme system, local calendars, performance profiles, and touchscreen kiosk workflow.
