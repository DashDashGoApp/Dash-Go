# Dash-Go

**Dash-Go** — pronounced **“Dash Dash Go”** — is a touch-first shared-household dashboard for a Raspberry Pi or small Debian kiosk. It brings calendars, weather, rotating household messages, and focused local household tools together on one calm wall-mounted display.

The dashboard control server is a local Go service. Since 2.0.0 the display is a native Rust kiosk (`dashgo-kiosk`) that draws the interface itself, with the earlier browser kiosk (surf/WebKitGTK) kept as an automatic fallback. Both displays get their data only from `127.0.0.1:8090`; the one exception is the browser fallback's event map, which still embeds Google Maps (see [Maps](#maps)).

## What Dash-Go includes

- Calendar month view, Agenda, day popups, multiday events, week numbers, visibility controls, and adjustable event typography.
- Weather forecasts, alerts, OpenStreetMap previews, and an on-demand radar overlay.
- Large rotating household messages sized for the available display area.
- A native kiosk that paints the same interface without a browser engine, with an automatic fallback to the web display when it cannot run.
- Dashboard Control for display, calendars, weather, themes, backups, updates, diagnostics, and safe system actions.
- One performance tier on every device: the Balanced look everywhere, with low-memory process settings selected automatically on Pi Zero-class boards.
- Local-first Apps: Chalkboard, Weather Radar, To Do, Grocery, Family Message Board, Chore Wheel, Maintenance, and Routines.
- Local backup, Doctor, repair, terminal access, and optional Control PIN protection.

## The native kiosk (2.0.0)

2.0.0 replaces the browser kiosk with a native kiosk binary, `dashgo-kiosk`. The interface is the one you already have: the same layout, popups, apps, themes, touch targets, and fonts as 1.5.26, held to per-scene pixel and geometry gates against WebKitGTK captures (the captures themselves stay in the maintainer's tree and are not part of the published source). Where 2.0.0 deliberately differs — fixed 1.5.26 quirks, the OpenStreetMap map, the `+2 more` rule, more calendar decals, the Dashboard Control cleanup — the change is listed in [`app/kiosk/docs/Dash-Go_2.0.0_Quirks.md`](app/kiosk/docs/Dash-Go_2.0.0_Quirks.md) and in the 2.0.0 section of [`CHANGELOG.md`](CHANGELOG.md). The browser kiosk is not removed — it stays installed and runs the display when the native kiosk cannot.

- **No browser engine on the display path.** `dashgo-kiosk` paints the interface directly on X11 and reads its data from the same local Go server over HTTP/JSON and SSE. The dashboard server, its API, settings, calendars, and apps are unchanged.
- **Lower memory and CPU on the same hardware.** On the same device and scene the native kiosk uses about half the CPU and about half the display memory of the 1.5.x web display, and it no longer swaps.
- **A hang watchdog and a defined fallback.** A native kiosk that will not start, keeps crashing, or stops answering is replaced by the web display instead of leaving a frozen screen.
- **OpenStreetMap instead of the Google Maps embed.** Event maps and the full-screen map are drawn by the kiosk from tiles the local server proxies.
- **1.5.x devices update in place.** No re-pairing, no re-adding calendars, no data migration step.

### Measured on a Raspberry Pi Zero 2 W

Same device, same settings, same 1080p scene, 1.5.26 web kiosk against 2.0.0 native kiosk: the native display uses **about half the CPU**, holds roughly half the resident memory of the 1.5.x display stack, and takes that stack's swap use to zero. It is also one process where 1.5.26 ran `surf` plus the WebKit web and network processes.

Read that as a measured comparison on one board, not as a guaranteed saving on every board. The measured numbers, the sampling method, and the exact two runs behind them are recorded in `app/kiosk/docs/Dash-Go_2.0.0_P20_Native_vs_P05.md`, section “P2.1 vs the 1.5.26 P0.5 baseline”.

### Fallback behaviour

- A native kiosk that fails to start, dies inside the start probe, crashes, or has to be killed by the watchdog is restarted normally.
- Three such failures inside 24 hours for the same binary switch the device to the web display and keep it there. The count belongs to that exact binary, so the next update retries native automatically.
- The hang watchdog kills a kiosk whose once-per-5-second heartbeat is older than 20 seconds. The heartbeat keeps running while the display sleeps, so a sleeping screen is not read as a hang; worst-case detection is about 25 seconds, then the ordinary relaunch.
- A wrong-architecture or non-executable binary is rejected before launch, so it never produces a black frame.

Which runtime is active, and why, is recorded in `~/dashboard/cache/kiosk-runtime-status.json`, which Doctor reads. To go back to the web display deliberately, add `kioskRuntime: "web"` to `~/dashboard/config/config.local.js` and reboot. To retry the native kiosk after a fallback, delete `~/dashboard/cache/kiosk-native-fallback` and reboot — an update does the same thing by installing a new binary.

### Maps

The full-screen map and event maps are rendered by the kiosk from OpenStreetMap tiles that the local server fetches and caches through the same tile proxy the radar uses. The kiosk itself names no map host, the map title and attribution read OpenStreetMap, and the Google Maps embed is gone. The web fallback keeps 1.5.26’s map behaviour — the Google Maps embed, which the browser loads from Google directly — since it runs that release’s interface bundle.

## Screenshots

Dash-Go is designed for a shared wall-mounted display: calendar-first, glanceable, touch-friendly, and useful without external accounts. The screenshots below are frames rendered by the 2.0.0 native kiosk at 1920 × 1080 with generic Dash-Go Showcase Studio fixture data only.

<p align="center">
  <img src="docs/screenshots/dashboard-dark.png" alt="Dash-Go dashboard in the default dark theme" width="100%">
</p>

| Weather details | Weather sources |
| --- | --- |
| <img src="docs/screenshots/weather-details.png" alt="Dash-Go forecast-day popup with the hourly strip"> | <img src="docs/screenshots/weather-sources.png" alt="Dash-Go forecast-day popup with the Weather Sources card open"> |

| Weather radar | Event map |
| --- | --- |
| <img src="docs/screenshots/weather-radar.png" alt="Dash-Go Weather Radar app"> | <img src="docs/screenshots/event-detail-map.png" alt="Dash-Go event popup with an OpenStreetMap location map"> |

| Apps launcher | Family Message Board |
| --- | --- |
| <img src="docs/screenshots/apps-launcher.png" alt="Dash-Go Apps launcher"> | <img src="docs/screenshots/family-message-board.png" alt="Dash-Go Family Message Board"> |

| Paper theme | Dashboard Control (Paper) |
| --- | --- |
| <img src="docs/screenshots/dashboard-paper.png" alt="Dash-Go dashboard in the Paper light theme"> | <img src="docs/screenshots/dashboard-control-themes-paper.png" alt="Dash-Go Dashboard Control Display tab in the Paper theme"> |

More screenshots — Chalkboard, Chore Wheel, Grocery, and Dashboard Control's Display tab in the dark theme — are in [`docs/screenshots`](docs/screenshots).

## Recommended fresh installation: Raspberry Pi OS Lite

For a new Dash-Go device, start with **Raspberry Pi OS Lite** written with **Raspberry Pi Imager**. This is the preferred headless setup because Imager can create the user account, Wi-Fi connection, hostname, time zone, and SSH access before the Pi boots for the first time.

Use a reliable microSD card, a proper Raspberry Pi power supply, and another computer with an SD-card reader. A Raspberry Pi Zero 2 W uses 2.4 GHz Wi-Fi, so select a 2.4 GHz or dual-band network that exposes a compatible 2.4 GHz SSID.

> **Why Lite?** Dash-Go installs and manages its own kiosk session. A desktop image adds software and background work that the Dash-Go appliance does not need.

### What you need

- Raspberry Pi Zero 2 W or another supported Raspberry Pi / Debian kiosk device running Raspberry Pi OS or Debian **Bookworm** (supported) or **Trixie** (recommended). Bullseye and older are not fresh-install targets. A Raspberry Pi Zero 2 W (512 MB) is the reference device Dash-Go is measured on; it is detected automatically and runs the low-memory runtime, so there is nothing to select.
- One of the five architectures this release builds: **64-bit PC** (`linux/amd64`), **32-bit PC** (`linux/386`), **64-bit ARM** — for example Pi 3, Pi 4, Pi 5, or a Pi Zero 2 W running a 64-bit OS (`linux/arm64`), **32-bit ARMv7** (`linux/armv7`), and **ARMv6** — for example Pi Zero or Pi 1 (`linux/armv6`). These are the same five targets as the Dash-Go server, and 2.0.0 ships the native kiosk and its paint tables for each of them.
- A microSD card and card reader.
- A computer running Windows, macOS, or Linux.
- A local network. Ethernet is fine where available; Pi Zero 2 W users normally configure Wi-Fi.
- An SSH client. Windows Terminal, PowerShell, macOS Terminal, and most Linux terminals already include one.

### 1. Install Raspberry Pi Imager and select the device

Download [Raspberry Pi Imager](https://www.raspberrypi.com/software/), insert the microSD card, and open Imager. The current Imager wizard walks through **Device**, **OS**, **Storage**, **Customisation**, and **Writing**.

Choose the Raspberry Pi model you are preparing. For the usual Dash-Go appliance, select **Raspberry Pi Zero 2 W**.

<img src="https://www.raspberrypi.com/documentation/computers/images/imager/device-tab.png?hash=2707195a54689aa0401edfdf10f8fb17" alt="Raspberry Pi Imager Device step" width="760">

### 2. Choose Raspberry Pi OS Lite and the microSD card

In **OS**, choose **Raspberry Pi OS Lite** for the selected device. On a Pi Zero 2 W, choose the current 64-bit Lite option when Imager offers it. Do not choose a desktop image for a normal Dash-Go installation.

In **Storage**, choose the intended microSD card. Verify the drive by capacity before continuing; writing erases that drive.

### 3. Configure the Pi before the first boot

Do **not** skip Customisation. Complete these pages before writing the card:

1. **Hostname** — use a simple, unique name such as `dash-go`. Use only letters, numbers, and hyphens. You will normally connect to `dash-go.local` after the first boot.
2. **Localisation** — set your country, time zone, and keyboard layout correctly. The country setting also establishes the Wi-Fi regulatory domain.
3. **User** — create the normal Linux user that will own the Dash-Go installation. Do not use `root`.
4. **Wi-Fi** — enter the correct SSID and password. For a Pi Zero 2 W, use a 2.4 GHz-capable SSID. Skip this page only when the Pi will be connected by Ethernet during first boot.
5. **Remote access** — turn on **Enable SSH**. Prefer **public key authentication** when you already use SSH keys; password authentication is acceptable for a private home network when paired with a strong unique password.

Dash-Go keeps an SSH activation and recovery path in the installer for an existing OS or another imaging workflow. That is a fallback, not the preferred path for a new headless Pi: configure SSH in Imager so the device is reachable on its first boot.

### 4. Review, write, verify, and boot

Review the summary, select **Write**, accept the erase warning, and allow Imager to complete verification. Insert the finished card into the Pi, connect power, and allow a few minutes for the first boot and network join.

### 5. Connect over SSH

From your regular computer, connect with the username and hostname chosen in Imager:

```bash
ssh YOUR_USER@dash-go.local
```

If `dash-go.local` does not resolve on your network, find the device IP address in your router or DHCP client list and connect with that address instead:

```bash
ssh YOUR_USER@192.0.2.50
```

The official Raspberry Pi documentation is the source for the Imager workflow and the screenshot above. The retained screenshot is © Raspberry Pi Ltd and licensed under [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/).

## Install Dash-Go

Install Dash-Go as the normal user created in Raspberry Pi Imager, not as `root`.

Dash-Go installers and releases are published through the [official Dash-Go GitHub Releases page](https://github.com/DashDashGoApp/Dash-Go/releases). Each published release includes a versioned installation bundle and its checksum file.

### Download and verify a release

Set the official repository path and the release version you want to install:

```bash
REPOSITORY="DashDashGoApp/Dash-Go"
VERSION="2.0.0"
TAG="v${VERSION}"
ARCHIVE="Dash-Go_${VERSION}_release.tar.gz"
RELEASE_BASE="https://github.com/${REPOSITORY}/releases/download/${TAG}"
```

Create a temporary download directory, download the release bundle and checksum file, then verify the bundle before extracting or running it:

```bash
mkdir -p ~/dash-go-install
cd ~/dash-go-install

curl --fail --location --proto '=https' --tlsv1.2 --retry 3 \
  -O "${RELEASE_BASE}/${ARCHIVE}"

curl --fail --location --proto '=https' --tlsv1.2 --retry 3 \
  -O "${RELEASE_BASE}/SHA256SUMS"

sha256sum --ignore-missing --check SHA256SUMS
```

A successful check reports:

```text
Dash-Go_2.0.0_release.tar.gz: OK
```

Do not continue if checksum verification fails.

Extract the verified release bundle and run its installer:

```bash
tar -xzf "${ARCHIVE}"
cd "Dash-Go_${VERSION}"
chmod +x install.sh
./install.sh
```

Dash-Go installs its local dashboard files, the native kiosk binary and its paint tables, the kiosk session, service, and maintenance helpers. It keeps Dash-Go settings and secrets outside the served dashboard content with owner-only permissions where Dash-Go manages those files.

Do not use `curl | bash` or install Dash-Go from unverified mirrors, copied scripts, pull requests, forks, or release assets that are not published through the official Dash-Go GitHub repository.

### Release integrity

Dash-Go releases are published as immutable GitHub Releases. The downloaded bundle is checked against the release checksum file before it is extracted.

During installation and normal updates, Dash-Go also validates the staged release contents, the selected architecture binary, the generated browser assets, and the managed-file replacement process before replacing the running dashboard. A 2.0.0 or later manifest has to declare the native kiosk runtime and name the kiosk binary, its per-architecture build, and its paint tables; a bundle that does not is refused before any live file is replaced.

### Maintainer release process

Dash-Go is distributed publicly through the official GitHub repository and GitHub Releases. The installed updater remains anonymous: do not put a GitHub token on a Dash-Go VM or Pi.

Maintainers build release assets locally, verify `SHA256SUMS` and GitHub-reported asset digests, create a draft release for review, then publish and run the public-release probe. The concise current workflow is in [`RELEASING.md`](RELEASING.md).

## First dashboard setup

The installer begins with a short device checklist before it asks any questions. Run it as the normal Linux user you created in Raspberry Pi Imager, never as `root` or through `sudo`.

For most homes, choose **Express setup**. It uses safe defaults and asks only for the details Dash-Go cannot infer, such as your location and an optional PIN. Choose **Custom setup** only when you deliberately want to change kiosk, network, calendar, or system details during installation; all routine settings remain available later in **Dashboard Control**.

If installation is interrupted or a check fails, Dash-Go leaves the existing dashboard and personal settings safe. The terminal tells you the next action, and rerunning `~/install.sh` resumes through the normal safe path.

Afterwards, open **Apps** from the dashboard footer, then choose **Dashboard Control**.

- **Status / Control** — device tier, quick actions, system and power actions.
- **Calendars** — Manage Calendars first, then layout, health, cache, schedules, and event text. Manage Calendars combines visibility, source, health, and read-only/two-way access.
- **Weather / Display / Themes** — weather behavior, typography, sleep/dim behavior, and visual settings.
- **Lists** — local To Do and Grocery destinations, optional Microsoft To Do, and the optional Bottom Lists dock.
- **Update / Backup / Restore** — updates, local configuration backups, restore, and concise update history.
- **Diagnostics / Terminal** — Doctor evidence, memory inspection, repair planning, private diagnostics export, and the local maintenance terminal.

Dashboard Control opens with **Device status** ready for a glance. All other cards stay collapsed and lazy until you open the section you need.

### One performance tier

There is no performance-profile picker. Every device runs the same Balanced look and behaviour, and Dash-Go derives the runtime tier from the board: a Raspberry Pi Zero-class device gets the low-memory process settings (quieter calendar refresh, staggered background helpers, allocator bounds) with no user knob, and every other board runs the standard tier. The web fallback picks Lite the same way on Pi Zero-class hardware.

1.5.26 installs upgrade without losing a setting: the retired `profile` name is dropped from `settings.json` and its last-good snapshot, and the `profile:` line in `config.local.js` becomes a generated value the server rewrites with the automatically chosen tier. Every value the presets used to own — clock seconds, calendar weeks, row height, sidebar width, interactive maps, weather alerts — is kept exactly as saved.

The native kiosk measured in [`app/kiosk/docs`](app/kiosk/docs) is paired with the Pi Zero-class runtime. Dash-Go does not change display memory or the display driver: modern Raspberry Pi OS KMS settings are left alone, and the installer never sets `gpu_mem` or a legacy FKMS overlay on Bookworm or Trixie. Doctor reports a legacy Dash-Go FKMS override if one is found.

## Updates, Doctor, and repair

Dash-Go updates use the official Dash-Go GitHub Releases page for the installed release track. Normal updates preserve personal settings, calendars, themes, weather choices, messages, location, PIN/security settings, and household-app data.

| Command | Use it for |
| --- | --- |
| `~/install.sh --update` | Check GitHub Releases and install a newer compatible Dash-Go release. |
| `~/install.sh --doctor` | Run a quiet health scan, then offer safe fixes. |
| `~/install.sh --doctor --full` | Show a detailed health report with individual fixes. |
| `~/install.sh --repair` | Restore the exact installed Dash-Go release while preserving personal settings and calendars. |
| `~/install.sh --repair --update` | Explicitly repair using the newest eligible GitHub Release. |
| `~/install.sh --repair --system` | Also repair Dash-Go’s service, autologin, kiosk wiring, scheduler, and managed Debian security-maintenance policy. |
| `~/install.sh --repair --system --packages` | Also install missing runtime packages; requires network and sudo. |
| `~/install.sh --repair --full` | Alias for `--repair --system --packages`. |
| `~/install.sh --remove` | Run the offline Dash-Go-only uninstall workflow. |
| `~/install.sh --remove --dry-run` | Show project-owned artifacts without changing anything. |

Use plain `--repair` first for damaged application files when you need to restore the currently installed version exactly. Use `--repair --update` only when you deliberately want the newest eligible release. Add `--system` when service, autologin, kiosk launch, scheduled maintenance, or Dash-Go-managed Debian security maintenance needs repair. Add `--packages` only when Doctor identifies missing operating-system dependencies.

### Upgrading a 1.5.x device to 2.0.0

2.0.0 is an ordinary update from any release at or above the published minimum upgrade version (currently `1.4.0`, in `app/release/release.json`); the updater installs it the same way it installs a point release.

- Settings, calendars, private-calendar mappings, app data, PINs, theme, and location are preserved. The browser kiosk stays installed.
- The new payload adds the native kiosk and its paint tables, so the display is recycled onto the native kiosk at the end of the update. A 1.5.x device is updated by its own 1.5.x updater, whose kiosk launcher would otherwise keep running the browser until a reboot; the post-update check hands that launcher over to the 2.0.0 one. Nothing is re-paired and no calendar is re-added.
- Message rotation state, message category preferences, and disabled weather sources are read once from the old browser store, when that store is present, so the message lane does not reset.
- The update transaction is unchanged: verify, stage, validate the payload, replace managed files with a rollback snapshot, restart the service, wait for readiness, then recycle the display. On a native device the display process is re-created by the launcher, so the kiosk comes back on the new release rather than the login screen.
- After an update, Doctor reports which display runtime is running and why.

### Rolling back

- **A failed update rolls back by itself.** If the post-update check does not see a healthy server and a live display, Dash-Go restores every replaced file from the snapshot. The kiosk files that 2.0.0 added did not exist before, so they are removed with it, and the device returns to the 1.5.x web display. The failed snapshot is kept for review; housekeeping prunes it after fourteen days.
- **The display can be returned to the web kiosk without rolling back the release.** Add `kioskRuntime: "web"` to `~/dashboard/config/config.local.js` and reboot, or let three native failures in 24 hours do it; remove `~/dashboard/cache/kiosk-native-fallback` to try the native kiosk again.
- **Dash-Go does not downgrade a healthy device.** The updater never installs an older release over a newer one, and `--repair` restores the version that is installed. Undoing a successful 2.0.0 update is therefore a deliberate reinstall of the older release with a local backup restore, not an updater action.

### Local rescue for a black or frozen screen

Connect a keyboard to the device, press `Ctrl`+`Alt`+`F2`, sign in as the normal Dash-Go Linux user, then run:

```sh
~/install.sh --doctor
```

If Doctor identifies a display-manager, session, service, or kiosk wiring problem, run:

```sh
~/install.sh --repair --system
```

On a Raspberry Pi with a black display after a manual boot-display change, restore the installer-created `config.txt.dash-go.bak` from the SD card or another computer before rebooting. These commands do not remove calendars, settings, or personal dashboard data.

A normal update first checks the selected GitHub Release track. It applies only a strictly newer compatible release; an equal version exits successfully without a download, backup, replacement, service restart, cache refresh, or kiosk recycle, and an older selected release is never allowed to downgrade the device. A normal update that does proceed stages and verifies the downloaded release before replacement, restarts the local service, confirms readiness, and relaunches the tracked Dash-Go kiosk process. An ordinary update should not return the kiosk to the login screen. Use explicit `--repair` when you deliberately need to reconstruct the installed release.

### Managed Debian security maintenance

On supported Debian and compatible 64-bit Raspberry Pi OS layouts, Dash-Go can maintain a small, self-checking security-only posture. Eligibility is based on the enabled APT entries **and** current Debian-signed Release metadata for both the installed base suite and its matching security suite, rather than on a repository hostname. That permits official country mirrors, trusted caching proxies, and properly mirrored local repositories without accepting a `trusted=yes`, insecure, wrong-suite, or unauthenticated source. When eligible, Dash-Go keeps matching Debian backports **opt-in only** at priority 100, installs `unattended-upgrades`, and allows unattended installation only from Debian Security. It does **not** run a general OS upgrade during a normal Dash-Go update.

Automatic reboot, shutdown-time installation, unattended autoremove, automatic backports installation, and automatic Raspberry Pi firmware/kernel upgrades are disabled. APT work runs once daily in the maintenance window, uses low CPU/I/O priority, and bounds the APT cache. Doctor is read-only by default: it explains whether the base, security suite, signature metadata, source safety, or origin policy is blocking eligibility. When a verified base is present but the matching security source is absent, `~/install.sh --repair --system` is the only opt-in path that may add Dash-Go’s canonical security source; it backs up Dash-Go-owned files, refreshes and validates APT metadata, then rolls back its own changes on failure. Dash-Go does not add Debian repositories to 32-bit Raspbian or overwrite a later administrator-owned unattended-origin policy.

## Everyday use

### Calendar and Calendar Manager

Use **Dashboard Control → Calendars → Manage calendars** for every calendar source. It shows whether each calendar is shown or hidden, where it comes from, whether it is view-only or two-way, and whether it needs attention. **Quick Actions → Calendar visibility** remains the fast show/hide shortcut and never changes sync access.

- **Delete local calendar** moves a managed `.ics` file to Calendar Trash, where it can be restored for 30 days.
- **Remove calendar link** archives only Dash-Go’s symlink; the external target is not changed.
- **Stop calendar output** for Chore Wheel, Maintenance, or Routines removes the generated feed while retaining the app’s data and history.
- **Repair calendar index** rebuilds Dash-Go’s calendar registration and cache without deleting calendar files.

### Weather and radar

Triple-tap the current-weather panel to open Weather Radar. Radar works on demand and stays bounded on Pi Zero-class hardware. Use **Dashboard Control → Display** for calendar text, weather detail, and display behavior.

### Household Apps

Apps load only when opened and use the shared Dash-Go overlay, theme, touch controls, and on-screen keyboard.

- **Chalkboard** — quick sketches and written family notes.
- **Weather Radar** — current local radar and recent motion on demand.
- **To Do / Grocery** — local household tasks and shopping items, with optional Microsoft To Do synchronization.
- **Family Message Board** — household notes plus optional private person-to-person inboxes.
- **Chore Wheel** — fair chore assignment with optional limited-horizon calendar output.
- **Maintenance** — recurring home, vehicle, and pet upkeep.
- **Routines** — person-centered recurring checklists with optional calendar output.

## Optional connections

### Private calendars

Choose **Connect a private calendar account** from the installer’s calendar-sync menu for Google, Apple iCloud, Nextcloud, Fastmail, Radicale, or another standard CalDAV service. Dash-Go keeps account credentials outside the served dashboard tree and synchronizes only the remote calendars you deliberately select.

The guided Google route asks for one Google **Desktop app** credential, then uses a temporary SSH bridge for an automatic computer-browser sign-in or a clearly explained kiosk-QR/paste-back phone fallback. The guided iCloud route uses the fixed Apple CalDAV service and asks only for the Apple Account email plus an app-specific password; normal iCloud setup never asks for a server URL or collection identifier. Both providers discover human-readable calendars before asking about colors or optional edits. A new connection becomes active only after its first sync succeeds.

Private-calendar tooling first reuses a healthy Dash-Go-managed `vdirsyncer[google]` **0.20.0** environment. When needed, Dash-Go uses working `pipx`, repairs it only when it is actually unavailable, can create an isolated private virtual environment, and offers an explicitly confirmed user-level pip compatibility fallback only as a last resort. It never runs `sudo pip`, changes the system Python, or upgrades pipx automatically.

Selected signed-in calendars are **view-only** by default. You can deliberately enable **two-way sync** per exact selected calendar. Every selected collection receives its own exact local vdir mapping and Dashboard source, so two calendars with the same display name remain distinct. Use installer option 9 for a calendar link that Dash-Go can only read; use option 10 for personal calendar sync.

For a two-way selected collection, Dash-Go writes a supported event to the local vdir first, refreshes its local dashboard mirror, and queues synchronization only for that collection. Choosing **Add with two-way sync**, or later switching a selected calendar to two-way, also turns on the master **Dashboard calendar edits** guard and refreshes local event actions. A supported one-time event shows **Manage event**; a full-day popup shows **+ Add event**; deletion remains PIN-gated. A recurring event shows **Manage recurring event**, which separates one-occurrence changes from a constrained whole-series edit and retains **Skip this occurrence**. When an occurrence already has a custom override, use **Edit this occurrence** instead of Skip. Dash-Go keeps advanced repeat patterns, attendee/organizer events, and ambiguous existing exception sets provider-managed, with an on-screen explanation rather than an unsafe edit control. In the selected-calendar row, you can later switch between view-only and two-way sync without reconnecting iCloud or another CalDAV provider. A Google secure source can also be safety-locked view-only; add and verify a separate iCal link before stopping that secure source when you want link-only Google access.

In timed event forms, touch-friendly **Start** nudges and **Length** chips adjust the same visible date and time fields used for saving; they preserve event duration or start time as appropriate and are hidden for all-day events.

Calendar Manager uses one continuous Calendar-page scroll surface. It does not create separate scroll panes for selected calendars, global edit settings, or Calendar Trash. Scheduled sync outcomes also appear on the affected row. If an exact pair needs discovery, choose **Repair connection**; it runs one targeted discover and sync without changing account selections. A provider conflict stops safely and becomes **Conflict**. Normal writes and sync for that source pause until it is resolved. With a configured and unlocked Dashboard Control PIN, **Resolve conflict** offers a deliberate pair-wide choice between the remote calendar version and this dashboard's local version. Dash-Go never keeps an automatic conflict winner in normal sync configuration, and it retains a bounded owner-only local snapshot before a remote-winner run.

Private calendars synchronize one at a time every 15 minutes through Dash-Go’s gentle CPU/I/O launcher, so vdirsyncer, mirror merging, and event-cache refreshes yield to the kiosk. Routine sync never discovers newly created remote calendars. Use Discover when you want to review a changed provider collection list.

Website and `webcal`/HTTPS ICS subscriptions remain permanently read-only. Broad legacy discovered mirrors, local unmanaged ICS files, generated Dash-Go feeds, attendee/organizer events, and detached recurring instances are also read-only. Calendar Manager can stop future sync or hide a registered private mirror but never deletes the remote calendar. One-time event deletion requires an enabled Dashboard Control PIN.

### Microsoft To Do

To Do and Grocery remain useful locally without a Microsoft account. Linking Microsoft To Do is opt-in: map each launcher tile deliberately, keep local data local until you choose a migration, and use **Sync now** when an immediate catch-up is useful after a phone change.

### Notifications (Apprise-Go)

Dash-Go can send selected Family Message Board events through Apprise-Go routes configured over SSH. The touchscreen manages only non-secret delivery preferences; provider URLs, destination addresses, and tokens stay out of the dashboard.

## Terminal access

The optional Dashboard Control terminal card is managed from SSH. Check its current state with:

```bash
~/dashboard/bin/dashboard-terminal-access status
```

To enable or disable the card, rerun the installer and choose **Terminal access**. Terminal access is intended for the local administrator; leave it disabled when the touchscreen should not offer a maintenance shell.

## Security and privacy

- The dashboard control server binds to loopback by default. Do not expose it through a reverse proxy or public network binding.
- An optional Control PIN protects sensitive writes and terminal access. Control and personal-inbox PIN failures use a persistent escalating cooldown; browser-facing status does not expose PIN verifier material.
- **Every control open** uses a short server-side session that is refreshed only while Dashboard Control remains open, rather than relying solely on browser close cleanup.
- If the Control PIN is forgotten, a local administrator with SSH can create the one-shot reset flag and restart the service:

  ```bash
  touch ~/.dashboard-control-pin-reset
  sudo systemctl restart dashboard-server
  ```

  The service consumes the flag once, disables only the Dashboard Control PIN, clears its lockout state, and removes the flag. It does not reset personal inbox PINs or other dashboard data.
- Install Dash-Go only from the official [GitHub repository](https://github.com/DashDashGoApp/Dash-Go) and GitHub Releases.
- Do not use an unsafe verification-bypass option for normal installation or updates.
- Weather keys, calendar credentials, Microsoft refresh tokens, private Family Message Board records, and notification-route secrets remain outside served dashboard content.
- Prefer scoped sudo permissions over broad passwordless sudo.
- Review [PRIVACY.md](PRIVACY.md), [INTEGRATIONS.md](INTEGRATIONS.md), and [SECURITY.md](SECURITY.md) before enabling optional outside services.

## Troubleshooting

### The dashboard does not load after an update

```bash
curl -fsS http://127.0.0.1:8090/api/ready
systemctl status dashboard-server --no-pager
journalctl -u dashboard-server -n 80 --no-pager
curl -s http://127.0.0.1:8090/api/status
```

`/api/ready` should report `goServer: true` and the installed version. Also inspect `~/dashboard/cache/update-status.json` and `~/dashboard/logs/update.log`.

### The display does not come back after an update

Allow the local readiness check to finish. When `/api/ready` reports the installed version but the display is stale or blank, first find out which display runtime the launcher chose and why:

```bash
cat ~/dashboard/cache/kiosk-runtime-status.json
tail -n 20 ~/dashboard/logs/kiosk.log
```

On the web display, **Restart Browser** recycles the browser process, and a reboot is the fallback. On the native kiosk, a display process that exits is relaunched by the launcher automatically, so a frozen screen normally recovers within about 25 seconds when the watchdog recycles it; if it does not, reboot. Do not use a broad `pkill -x surf`: it can close an unrelated local Surf session.

### The display is on the web kiosk after 2.0.0

The native kiosk failed three times inside 24 hours for one binary, so the launcher moved the display to the web kiosk and remembered it. The reason is recorded for Doctor and for you:

```bash
cat ~/dashboard/cache/kiosk-runtime-status.json
cat ~/dashboard/cache/kiosk-native-fallback
~/install.sh --doctor
```

`~/install.sh --repair` restores the installed release’s kiosk binary and paint tables. A successful update installs a new binary and retries the native kiosk automatically. To retry the same binary, delete `~/dashboard/cache/kiosk-native-fallback` and reboot; if it is still broken, three more failures return the display to web. The web kiosk is the intended fallback, not a failure state of the device — calendars, apps, settings, and data are the same in both.

### A storage notice persists after a clean reboot

Dash-Go refreshes its small storage canary shortly after startup and during daily low-priority housekeeping. A prior-boot kernel-log-only warning is ignored after a clean reboot; a read-only mount, failed canary, low space, or current-boot I/O/filesystem evidence remains actionable. Inspect the current result with:

```bash
~/dashboard/bin/dashboard-storage-wear.sh
cat ~/dashboard/cache/storage-wear-state.json
```
