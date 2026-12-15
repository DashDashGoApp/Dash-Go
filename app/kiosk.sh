#!/bin/bash
# Dash-Go kiosk launcher for LXDE/Openbox on X11.
# Launched either by the dashboard-openbox LightDM session or, on legacy/full
# desktop sessions, by one selected autostart entry. A lock below prevents
# accidental duplicate browser chains if an old autostart entry survives.

export DISPLAY=:0
export XAUTHORITY="$HOME/.Xauthority"

# Resolve the dashboard folder from this script's own location, so the same
# file works for ANY username (a hardcoded /home/<user> path silently broke
# the boot-time holiday refresh + manifest regen on machines with a
# different user — the installer downloads this file verbatim).
DASH="$(cd "$(dirname "$0")" && pwd)"
BIN_DIR="$DASH/bin"
CACHE_DIR="$DASH/cache"
LOG_DIR="$DASH/logs"
KIOSK_LOG="$LOG_DIR/kiosk.log"
PAUSE_FILE="$CACHE_DIR/kiosk-paused"
# This sentinel deliberately lives outside the application tree.  An explicit
# uninstall must stop the kiosk/session instead of letting the normal recovery
# loop relaunch Surf while $DASH is being removed.
DASH_STATE_DIR="${XDG_STATE_HOME:-$HOME/.local/state}/dash-go"
DASH_REMOVE_SENTINEL="$DASH_STATE_DIR/remove-requested"
removal_requested(){ [ -f "$DASH_REMOVE_SENTINEL" ]; }

KIOSK_LOCK_DIR="$CACHE_DIR/kiosk.lock"
KIOSK_LOCK_PID="$KIOSK_LOCK_DIR/pid"
KIOSK_STOPPING=0
SURF_PID=""
FULLSCREEN_PID=""
LITE_DEFERRED_PID=""
# Dual runtime (2.0.0): `native` is the dashgo-kiosk binary, `web` is surf/WebKit.
# Resolved once by select_kiosk_runtime; KIOSK_NATIVE_FALLBACK records that the
# native launch already failed and the web path is now the permanent choice.
KIOSK_NATIVE_BIN="${DASH_KIOSK_BIN:-$BIN_DIR/dashgo-kiosk}"
# The native renderer's runtime data: the captured paint-style tables
# (visual/styles_<W>x<H>.json) and the theme slot maps (themes/, sibling of visual/).
# Without them the kiosk can only paint an empty frame, so native is not "present".
KIOSK_NATIVE_DATA="${DASHGO_KIOSK_DATA:-$DASH/kiosk-data}"
KIOSK_RUNTIME=""
KIOSK_RUNTIME_SOURCE=""
KIOSK_NATIVE_FALLBACK=0
# Failback state (2.0.0 R1). A native launch that cannot start, crash-loops, or
# ships for the wrong architecture is remembered for that exact binary so the
# next launch goes straight to web (no black flash, no flap) and every decision
# is mirrored into a machine-readable status file Doctor/Control/the updater can
# read instead of parsing logs.
KIOSK_STATUS_FILE="$CACHE_DIR/kiosk-runtime-status.json"
KIOSK_NATIVE_FALLBACK_FILE="$CACHE_DIR/kiosk-native-fallback"
KIOSK_NATIVE_FAILURES="$CACHE_DIR/kiosk-native-failures"
KIOSK_NATIVE_MAX_FAILURES="${DASH_KIOSK_NATIVE_MAX_FAILURES:-3}"
# R1b: ONE strike counter for every native failure kind (start failure, crash, watchdog
# hang kill), and one 24 h window — a device that fails three times in a day is a device
# whose binary does not work on it; a device that fails once and then runs for a day is not.
KIOSK_NATIVE_FAILURE_WINDOW="${DASH_KIOSK_NATIVE_FAILURE_WINDOW:-86400}"
# The watchdog's note to this loop: the pid it killed for being hung (so the exit is
# counted as a `hang` strike and not as a second, bogus `crash`).
KIOSK_HANG_FLAG="$CACHE_DIR/kiosk-native-hang"
KIOSK_NATIVE_PATH=""
KIOSK_NATIVE_REJECT=""
KIOSK_STATUS_REASON=""
KIOSK_WATCHDOG_PID=""


# The helper library is intentionally sourced after globals are initialized.
# It owns reusable process, lock, profile, and deferred-work functions only.
# shellcheck source=bin/dashboard-kiosk-lib.sh
. "$BIN_DIR/dashboard-kiosk-lib.sh"
# shellcheck source=bin/dashboard-resilience-lib.sh
[ -r "$BIN_DIR/dashboard-resilience-lib.sh" ] && . "$BIN_DIR/dashboard-resilience-lib.sh"
trap cleanup_kiosk_lock EXIT
trap stop_kiosk_now INT TERM HUP
if removal_requested; then
  kiosk_log "uninstall requested before kiosk launch; exiting without starting Surf"
  exit 0
fi
acquire_kiosk_lock
kiosk_log "kiosk session started pid=$$ display=${DISPLAY:-:0}"
# Record the WebKitGTK release the session actually runs: 2.52.x and 2.54.x
# repaint differently, and the log line is the cheapest way to tell which
# engine produced a later performance complaint on this device.
kiosk_log "engine webkitgtk=$(dpkg-query -W -f='${Version}' libwebkit2gtk-4.1-0 2>/dev/null || echo unknown)"

# 0. Dashboard runtime selection (2.0.0 dual runtime).
# The DECISION lives in bin/dashboard-kiosk-lib.sh (`kiosk_runtime_select`): Doctor's
# scheduler check and the cron writer call the very same function, so no two tools can
# disagree about whether this device runs the native kiosk or Surf.
# Rule, highest precedence first:
#   DASH_KIOSK_RUNTIME=native|web   (environment, always wins)
#   kioskRuntime: "native"|"web"    (config/config.local.js, the same file the
#                                    local runtime/theme knobs live in)
#   auto (default)                  native when the kiosk binary AND its runtime
#                                   data are usable, otherwise web
# An explicit `native` with no usable binary logs the downgrade instead of
# leaving a black screen. `web`/`surf`/`off`/`0`/`false` all mean the web path.
# A remembered failure for the SAME binary (cache/kiosk-native-fallback) keeps
# the web path even when native is requested: a device that already proved the
# binary cannot paint must not flash a black frame on every boot. The way back
# is a new binary (the next successful update), removing the marker, or an
# explicit DASH_KIOSK_RUNTIME=native.
# R1b: a failure is now a STRIKE (see `kiosk_note_native_failure`); three of them inside
# one 24 h window — for the same binary — write that marker. They are not cleared on a
# session boundary any more: they age out, or a new binary retires them.
kiosk_record_native_fallback(){  # reason
  local tmp="$KIOSK_NATIVE_FALLBACK_FILE.tmp.$$"
  mkdir -p "$CACHE_DIR" 2>/dev/null || return 1
  printf 'reason=%s\nbinary=%s\nat=%s\n' \
    "$(printf '%s' "${1:-unknown}" | tr -d '"\\' | tr '\n' ' ')" \
    "$(kiosk_native_fingerprint 2>/dev/null || echo unknown)" \
    "$(date -Is 2>/dev/null || date '+%Y-%m-%dT%H:%M:%S%z')" > "$tmp" 2>/dev/null &&
    mv -f "$tmp" "$KIOSK_NATIVE_FALLBACK_FILE" 2>/dev/null || rm -f "$tmp" 2>/dev/null
  return 0
}
kiosk_clear_native_fallback(){
  [ -f "$KIOSK_NATIVE_FALLBACK_FILE" ] || return 0
  rm -f "$KIOSK_NATIVE_FALLBACK_FILE" 2>/dev/null || true
  kiosk_log "native retry: remembering-fallback cleared (binary changed or removed)"
}
# R1b: the STRIKE FILE. One line per native failure — `<epoch> <kind> <binary-sha256>` — with
# kind ∈ {start, crash, hang}. A strike counts only when it is inside the window AND belongs to
# the binary currently installed: a new binary (an update) retires the whole history, and time
# retires a strike by itself, so nothing has to clear the file at a session boundary.
kiosk_prune_native_failures(){  # drop aged/foreign lines (call before counting)
  local now cutoff sha tmp
  [ -f "$KIOSK_NATIVE_FAILURES" ] || return 0
  now="$(date +%s)"; cutoff=$(( now - KIOSK_NATIVE_FAILURE_WINDOW ))
  sha="$(kiosk_native_fingerprint 2>/dev/null || true)"
  [ -n "$sha" ] || { rm -f "$KIOSK_NATIVE_FAILURES" 2>/dev/null || true; return 0; }
  tmp="$KIOSK_NATIVE_FAILURES.tmp.$$"
  awk -v c="$cutoff" -v s="$sha" '$1 ~ /^[0-9]+$/ && $1 >= c && $3 == s' "$KIOSK_NATIVE_FAILURES" > "$tmp" 2>/dev/null &&
    mv -f "$tmp" "$KIOSK_NATIVE_FAILURES" 2>/dev/null || rm -f "$tmp" 2>/dev/null
}
kiosk_native_failure_count(){  # in-window strikes for the CURRENT binary
  local now cutoff sha
  [ -f "$KIOSK_NATIVE_FAILURES" ] || { printf '0\n'; return 0; }
  now="$(date +%s)"; cutoff=$(( now - KIOSK_NATIVE_FAILURE_WINDOW ))
  sha="$(kiosk_native_fingerprint 2>/dev/null || true)"
  [ -n "$sha" ] || { printf '0\n'; return 0; }
  awk -v c="$cutoff" -v s="$sha" '$1 ~ /^[0-9]+$/ && $1 >= c && $3 == s {n++} END{print n+0}' \
    "$KIOSK_NATIVE_FAILURES" 2>/dev/null || printf '0\n'
}
kiosk_note_native_failure(){  # kind -> echoes the in-window strike count INCLUDING this one
  local kind="${1:-crash}" now cutoff sha tmp
  now="$(date +%s)"; cutoff=$(( now - KIOSK_NATIVE_FAILURE_WINDOW ))
  sha="$(kiosk_native_fingerprint 2>/dev/null || echo unknown)"
  mkdir -p "$CACHE_DIR" 2>/dev/null || { printf '0\n'; return 0; }
  tmp="$KIOSK_NATIVE_FAILURES.tmp.$$"
  { [ -f "$KIOSK_NATIVE_FAILURES" ] &&
      awk -v c="$cutoff" -v s="$sha" '$1 ~ /^[0-9]+$/ && $1 >= c && $3 == s' "$KIOSK_NATIVE_FAILURES"
    printf '%s %s %s\n' "$now" "$kind" "$sha"; } > "$tmp" 2>/dev/null &&
    mv -f "$tmp" "$KIOSK_NATIVE_FAILURES" 2>/dev/null || rm -f "$tmp" 2>/dev/null
  kiosk_native_failure_count
}
# Kept for the update path (a deliberate reset, not a routine one).
kiosk_clear_native_failures(){ rm -f "$KIOSK_NATIVE_FAILURES" 2>/dev/null || true; }
# The native kiosk's own liveness record: written at boot and at most every
# 10 min by the frame loop (kiosk-beat.json in the rotator state dir).
kiosk_native_beat_age(){
  local f="${XDG_CACHE_HOME:-$HOME/.cache}/dashgo/kiosk-beat.json" mtime
  [ -f "$f" ] || return 1
  mtime="$(stat -c %Y "$f" 2>/dev/null || echo 0)"
  [ "$mtime" -gt 0 ] || return 1
  printf '%s\n' "$(( $(date +%s) - mtime ))"
}
kiosk_native_beat_fresh(){  # [max_age_seconds]
  local age
  age="$(kiosk_native_beat_age 2>/dev/null || true)"
  [ -n "$age" ] || return 1
  [ "$age" -ge 0 ] && [ "$age" -le "${1:-120}" ]
}
# One machine-readable line per state change; Doctor, Dashboard Control and the
# post-update verifier read this instead of parsing logs.
kiosk_status(){  # state reason [pid]
  local state="$1" reason tmp="$KIOSK_STATUS_FILE.tmp.$$"
  reason="$(printf '%s' "${2:-}" | tr -d '"\\' | tr '\n\r' '  ')"
  mkdir -p "$CACHE_DIR" 2>/dev/null || return 0
  printf '{"runtime":"%s","source":"%s","state":"%s","reason":"%s","pid":"%s","attempts":%s,"binary":"%s","version":"%s","updated":"%s"}\n' \
    "${KIOSK_RUNTIME:-unknown}" "${KIOSK_RUNTIME_SOURCE:-unknown}" "$state" "$reason" "${3:-}" \
    "$(kiosk_native_failure_count)" "${KIOSK_NATIVE_PATH:-}" \
    "$(head -1 "$DASH/VERSION" 2>/dev/null | tr -d '[:space:]')" \
    "$(date -Is 2>/dev/null || date '+%Y-%m-%dT%H:%M:%S%z')" > "$tmp" 2>/dev/null &&
    mv -f "$tmp" "$KIOSK_STATUS_FILE" 2>/dev/null || rm -f "$tmp" 2>/dev/null
  return 0
}
select_kiosk_runtime(){
  local reason=""
  resolve_kiosk_native_bin || true
  # A remembered failure is about one binary. Once the binary changes (an
  # update installed a new one, or it was removed) the memory is stale.
  if [ -f "$KIOSK_NATIVE_FALLBACK_FILE" ] && ! kiosk_native_fallback_active; then
    kiosk_clear_native_fallback
  fi
  # R1b: strikes age out (24 h) or belong to a binary that is no longer installed, so the
  # file is pruned here instead of being cleared at every session — the whole point of the
  # counter is that it survives a reboot (a 3-strike fallback that forgets at boot is a
  # 100 %-black-screen loop on a device whose binary cannot run).
  kiosk_prune_native_failures
  kiosk_runtime_select
  reason="$KIOSK_RUNTIME_REASON"
  KIOSK_STATUS_REASON="$reason"
  # The native renderer loads faces from $DASH/ui/fonts; state it explicitly so a
  # non-standard checkout (or the launcher smoke fixtures) cannot fall back to
  # $HOME/dashboard/ui/fonts and paint blank glyphs.
  if [ "$KIOSK_RUNTIME" = native ]; then
    export DASHGO_KIOSK_FONTS="${DASHGO_KIOSK_FONTS:-$DASH/ui/fonts}"
    export DASHGO_KIOSK_FIXTURES="${DASHGO_KIOSK_FIXTURES:-$KIOSK_NATIVE_DATA/visual}"
  fi
  if [ "$KIOSK_RUNTIME" = web ] && kiosk_native_present; then
    kiosk_log "dashboard runtime=web source=$KIOSK_RUNTIME_SOURCE (native binary present but not selected${reason:+: $reason})"
  fi
  # Exactly one line per launch names the chosen runtime; the release logs grep it.
  kiosk_log "dashboard runtime=$KIOSK_RUNTIME source=$KIOSK_RUNTIME_SOURCE binary=$KIOSK_NATIVE_PATH${reason:+ reason=$reason}"
  printf 'dashboard runtime=%s source=%s\n' "$KIOSK_RUNTIME" "$KIOSK_RUNTIME_SOURCE"
  kiosk_status starting "$reason"
}
select_kiosk_runtime

# Runtime tier helper. There is no performance-profile setting any more: the
# tier is DERIVED from the board (the same rule and DASHGO_DEVICE_MODEL seam as
# the Go server), so only Pi Zero-class hardware keeps the low-memory runtime.
# Keep this self-contained so kiosk.sh can make launch-smoothing decisions even
# before the control server/installer is run.
dashboard_profile(){
  local model
  model="${DASHGO_DEVICE_MODEL-$(tr -d '\000' </proc/device-tree/model 2>/dev/null || true)}"
  case "$model" in *"Zero"*) printf '%s\n' lite;; *) printf '%s\n' balanced;; esac
}
is_lite_profile(){
  case "$(dashboard_profile)" in lite) return 0;; *) return 1;; esac
}
run_lite_deferred(){
  # Stagger helper work after surf has painted. On Pi Zero 2 W, running cache
  # rebuilds while WebKit is allocating its first page can create a sharp RAM/
  # CPU dip. These background jobs are best-effort; normal cron refreshes still
  # handle them if boot-time smoothing skips or delays one.
  (
    sleep 15
    # Refresh current-boot storage evidence early enough to clear a stale warning
    # after a clean restart, but low-priority and after the first paint window.
    [ -x "$BIN_DIR/dashboard-storage-wear.sh" ] && "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/dashboard-storage-wear.sh" >/dev/null 2>&1 || true
    sleep 20
    [ -x "$BIN_DIR/dashboard-control-server" ] && "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/dashboard-control-server" --gen-events-cache >/dev/null 2>&1 || true
    sleep 25
    [ -x "$BIN_DIR/gen-default-calendars.sh" ] && "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/gen-default-calendars.sh" >/dev/null 2>&1 || true
    sleep 20
    if [ -x "$BIN_DIR/update-holidays.sh" ]; then
      "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/update-holidays.sh" >>"$LOG_DIR/holiday-update.log" 2>&1 || true
    fi
  ) &
  LITE_DEFERRED_PID=$!
}

if is_lite_profile; then
  # Pi Zero 2 W: keep the kiosk on the software compositor. Forced GPU
  # compositing can allocate GPU-backed layers for each canvas and push the
  # small VideoCore CMA split over the WebKit/Suf crash threshold.
  export NO_AT_BRIDGE=1
  export GTK_MODULES=
  export GIO_USE_VFS=local
  export GIO_USE_VOLUME_MONITOR=unix
  export MALLOC_ARENA_MAX=2
  export MALLOC_TRIM_THRESHOLD_=131072
  export G_SLICE=always-malloc
  export WEBKIT_DISABLE_COMPOSITING_MODE=1
  unset WEBKIT_FORCE_COMPOSITING_MODE
else
  # Every other board retains the existing GPU compositing experiment.
  export WEBKIT_FORCE_COMPOSITING_MODE=1
  export WEBKIT_DISABLE_COMPOSITING_MODE=0
fi

# Disable WebKit's bwrap sandbox. Recent Debian/RPi OS restrict unprivileged
# user namespaces (enforced by AppArmor), which the WebKit sandbox needs --
# the denial makes surf crash on launch. We load only our own trusted local
# dashboard, so the sandbox provides no real benefit here. Disabling it
# sidesteps the AppArmor/userns denial entirely.
unset WEBKIT_FORCE_SANDBOX
export WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1

# The production dashboard uses 8090. A test-only override lets the launcher
# integration smoke test use an isolated fake local server without colliding
# with a running dashboard on the validation host.
PORT="${DASHBOARD_PORT:-8090}"
dashboard_version(){
  local dash_version
  dash_version="$(cat "$DASH/VERSION" 2>/dev/null | head -1)"
  printf '%s\n' "${dash_version:-current}"
}
dashboard_url(){
  local dash_version
  dash_version="$(dashboard_version)"
  # The local Go service intentionally binds IPv4 loopback. Do not use the
  # resolver-dependent localhost alias here: an ::1 preference can turn a
  # healthy 127.0.0.1-only service into a white Surf connection-refused page.
  printf 'http://127.0.0.1:%s/?v=%s&launch=%s' "$PORT" "$dash_version" "$(date +%s)"
}
dashboard_ready_url(){
  printf 'http://127.0.0.1:%s/api/ready' "$PORT"
}
dashboard_server_ready(){
  local expected response
  expected="$(dashboard_version)"
  response="$(curl -fsS --max-time 2 "$(dashboard_ready_url)" 2>/dev/null || true)"
  [ -n "$response" ] || return 1
  printf '%s' "$response" | grep -q '"goServer"[[:space:]]*:[[:space:]]*true' || return 1
  # Versions are constrained release identifiers. A fixed-string check avoids
  # accepting an old runtime that happens to answer during a payload swap.
  printf '%s' "$response" | grep -Eq "\"version\"[[:space:]]*:[[:space:]]*\"$expected\""
}
# Surf prefixes its X11 title with a status string (for example
# "@cgDISM:- | "), and the dashboard was renamed from Dash-Go to
# Dash-Go. Prefer the actual Surf PID so a title rename cannot break fullscreen
# again; retain both names only as a startup fallback if the window manager
# reports a different client PID while the window is mapping.
find_surf_window_id(){
  local surf_pid="${1:-}" id
  command -v wmctrl >/dev/null 2>&1 || return 1
  if [ -n "$surf_pid" ]; then
    id="$(wmctrl -lp 2>/dev/null | awk -v pid="$surf_pid" '$3 == pid {print $1; exit}')"
    if [ -n "$id" ]; then
      printf '%s\n' "$id"
      return 0
    fi
  fi
  wmctrl -l 2>/dev/null | grep -Ei 'Dash-Go' | awk '{print $1; exit}'
}

wait_if_paused(){
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ -f "$PAUSE_FILE" ]; do
    removal_requested && return 1
    sleep 5
  done
  [ "$KIOSK_STOPPING" -eq 0 ] && ! removal_requested
}

sleep_unless_stopping(){
  local seconds="${1:-1}" i
  for i in $(seq 1 "$seconds" 2>/dev/null || echo 1); do
    [ "$KIOSK_STOPPING" -eq 0 ] || return 1
    sleep 1
  done
  [ "$KIOSK_STOPPING" -eq 0 ]
}

# 1. A Pi without an RTC may boot with a wildly wrong clock. Show a static
# local splash for a bounded time rather than rendering a confidently wrong
# calendar and poisoning date-sensitive caches. A permanently offline device
# always falls through and marks the uncertainty for Doctor/the dashboard.
show_static_splash(){
  local page="$1" seconds="$2" pid="" elapsed=0
  command -v surf >/dev/null 2>&1 || { sleep "$seconds"; return 0; }
  surf "file://$page" >/dev/null 2>&1 & pid=$!
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ "$elapsed" -lt "$seconds" ]; do
    sleep 2; elapsed=$((elapsed+2))
    dash_clock_verified && break
  done
  [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
  [ -n "$pid" ] && wait "$pid" 2>/dev/null || true
}
wait_for_initial_clock(){
  [ "${DASH_KIOSK_SKIP_TIME_GATE:-0}" = 1 ] && return 0
  dash_clock_verified && { dash_record_clock_confirmed kiosk >/dev/null 2>&1 || true; dash_clear_clock_unverified; return 0; }
  local deadline=$(( $(date +%s) + ${DASH_TIME_SYNC_WAIT_SECONDS:-75} ))
  local splash_started=0 splash_pid=""
  if [ "$KIOSK_RUNTIME" = native ]; then
    # Same page, same lifetime as the surf splash below; the binary blocks until killed.
    # Use the resolved path: it is the one the arch/exec pre-flight accepted.
    "${KIOSK_NATIVE_PATH:-$KIOSK_NATIVE_BIN}" --scene-name splash >/dev/null 2>&1 & splash_pid=$!; splash_started=1
    kiosk_log "splash: native --scene-name splash pid=$splash_pid"
  elif command -v surf >/dev/null 2>&1; then
    surf "file://$DASH/ui/time-sync.html" >/dev/null 2>&1 & splash_pid=$!; splash_started=1
    kiosk_log "splash: surf file=$DASH/ui/time-sync.html pid=$splash_pid"
  fi
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ "$(date +%s)" -lt "$deadline" ]; do
    dash_clock_verified && { dash_record_clock_confirmed kiosk >/dev/null 2>&1 || true; dash_clear_clock_unverified; break; }
    sleep 2
  done
  if ! dash_clock_verified; then dash_mark_clock_unverified; else dash_record_clock_confirmed kiosk >/dev/null 2>&1 || true; dash_clear_clock_unverified; fi
  [ "$splash_started" -eq 1 ] && kill "$splash_pid" 2>/dev/null || true
  [ "$splash_started" -eq 1 ] && wait "$splash_pid" 2>/dev/null || true
}
wait_for_local_server(){
  local deadline=$(( $(date +%s) + ${DASH_SERVER_START_WAIT_SECONDS:-75} ))
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ "$(date +%s)" -lt "$deadline" ]; do
    removal_requested && return 2
    dashboard_server_ready && return 0
    sleep 2
  done
  return 1
}
run_safe_mode_cycle(){
  local reason="$1" page retry now pid="" remaining=0
  dash_enter_safe_mode "$reason"
  page="$(dash_safe_mode_page_path)"
  retry="$(dash_safe_mode_retry_after)"; now="$(date +%s)"
  kiosk_log "safe-mode entered reason=$reason retry_after=$retry"
  # The HTML page gets reason/host substituted into it by dash_enter_safe_mode and
  # holds the countdown out-of-page; the native page takes the same values as flags.
  [ "$retry" -gt "$now" ] 2>/dev/null && remaining=$(( retry - now ))
  if [ "$KIOSK_RUNTIME" = native ]; then
    "${KIOSK_NATIVE_PATH:-$KIOSK_NATIVE_BIN}" --scene-name safe-mode \
      --reason "$reason" --retry-in "$remaining" \
      --version "$(dashboard_version)" \
      --host "$(hostname 2>/dev/null || printf dash-go)" >/dev/null 2>&1 & pid=$!
    kiosk_log "safe-mode: native --scene-name safe-mode retry_in=${remaining}s pid=$pid"
  elif command -v surf >/dev/null 2>&1; then
    surf "file://$page" >/dev/null 2>&1 & pid=$!
    kiosk_log "safe-mode: surf file=$page pid=$pid"
  fi
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ "$(date +%s)" -lt "$retry" ]; do sleep 2; done
  [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
  [ -n "$pid" ] && wait "$pid" 2>/dev/null || true
  dash_clear_safe_mode
  kiosk_log "safe-mode cooldown complete; attempting one clean normal start"
}

removal_requested && exit 0
wait_for_initial_clock
while ! wait_for_local_server; do
  [ "$KIOSK_STOPPING" -eq 0 ] || exit 0
  removal_requested && { kiosk_log "uninstall requested while waiting for server; exiting"; exit 0; }
  run_safe_mode_cycle "The local dashboard service did not answer after a bounded startup wait"
done

# 1b/1c. Lightweight boot-time calendar prep.
# On low-memory boards, defer heavier helper work until WebKit has completed
# its initial page allocation/paint. This reduces the launch-time RAM cliff on
# Pi Zero 2 W class devices. Every other board keeps the traditional eager refresh.
"$BIN_DIR/gen-calendars.sh" >/dev/null 2>&1 || true
if is_lite_profile; then
  run_lite_deferred
else
  # The boot-aware Go reader suppresses stale kernel-log evidence immediately;
  # this tiny low-priority run overwrites it with current-boot evidence shortly
  # after the server is ready on larger profiles too.
  ( [ -x "$BIN_DIR/dashboard-storage-wear.sh" ] && "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/dashboard-storage-wear.sh" >/dev/null 2>&1 ) &
  [ -x "$BIN_DIR/update-holidays.sh" ] && "$BIN_DIR/update-holidays.sh" >>"$LOG_DIR/holiday-update.log" 2>&1 &
  [ -x "$BIN_DIR/gen-default-calendars.sh" ] && "$BIN_DIR/gen-default-calendars.sh" >/dev/null 2>&1 &
  [ -x "$BIN_DIR/dashboard-control-server" ] && "$BIN_DIR/dashboard-lowprio.sh" "$BIN_DIR/dashboard-control-server" --gen-events-cache >/dev/null 2>&1 &
fi

# 2. Keep the display awake and prevent locker/screensaver fallback.
# The session guard also suppresses user-level locker autostarts; keep the
# direct xset calls as a no-dependency fallback.
if [ -x "$BIN_DIR/dashboard-session-guard.sh" ]; then
  "$BIN_DIR/dashboard-session-guard.sh" apply >/dev/null 2>&1 || true
fi
xset s off
xset s noblank
xset -dpms

# 2b. Hide the mouse cursor after inactivity, re-hiding after each touch.
# REQUIRES unclutter-xfixes (NOT classic unclutter, which gets stuck visible
# after a touch on touchscreens):  sudo apt install unclutter-xfixes
# Key flags for touch:
#   --timeout 60   : hide after 60s idle
#   --jitter 10    : ignore pointer moves under 10px, so the phantom/residual
#                    motion a touch driver emits after you lift your finger
#                    doesn't keep resetting the idle timer (this is the fix
#                    for "cursor never re-hides after a touch")
#   --fork         : run in background cleanly
pkill -x unclutter 2>/dev/null
if command -v unclutter >/dev/null; then
  if unclutter --help 2>&1 | grep -q -- '--timeout'; then
    unclutter --timeout 60 --jitter 10 --fork           # xfixes variant (wanted)
  else
    # Classic unclutter fallback -- known to stay visible after touch; if you
    # see that, install unclutter-xfixes and remove classic unclutter.
    unclutter -idle 60 -root &
  fi
fi

# 2c. Optional global terminal shortcut for VNC, remote console, or a
# locally attached keyboard. The wrapper handles PIN prompting when launched
# outside an already-unlocked Dashboard Control session. Browser-side JS also
# catches Ctrl+Alt+T as a fallback while surf has focus.
start_terminal_shortcut(){
  [ -x "$BIN_DIR/dashboard-terminal.sh" ] || return 0
  command -v xbindkeys >/dev/null 2>&1 || return 0
  mkdir -p "$CACHE_DIR"
  local conf="$CACHE_DIR/dashboard-xbindkeys.conf"
  cat > "$conf" <<EOF
"$BIN_DIR/dashboard-terminal.sh"
  control+alt + t
EOF
  pkill -f "xbindkeys.*dashboard-xbindkeys.conf" 2>/dev/null || true
  xbindkeys -f "$conf" >/dev/null 2>&1 &
}
start_terminal_shortcut

# Force the surf window fullscreen, retrying until it actually sticks.
# At boot the window can map before Openbox is ready to honor the hint, so a
# single attempt is unreliable -- we re-issue it until wmctrl reports the
# window spanning (near-)full screen width.
fullscreen_surf() {
  local surf_pid="${1:-${SURF_PID:-}}" id geom w tries=0
  command -v wmctrl >/dev/null 2>&1 || { kiosk_log "fullscreen helper unavailable: wmctrl is not installed"; return 1; }
  while [ "$KIOSK_STOPPING" -eq 0 ] && [ $tries -lt 60 ]; do
    id="$(find_surf_window_id "$surf_pid" 2>/dev/null || true)"
    if [ -n "$id" ]; then
      wmctrl -i -r "$id" -b add,fullscreen >/dev/null 2>&1 || true
      sleep 0.7
      geom="$(wmctrl -lG 2>/dev/null | awk -v win="$id" '$1 == win {print; exit}')"
      w="$(printf '%s\n' "$geom" | awk '{print $5}')"
      if [ -n "$w" ] && [ "$w" -ge 1024 ]; then
        kiosk_log "fullscreen applied window=$id surf_pid=${surf_pid:-unknown} width=$w"
        return 0
      fi
    fi
    tries=$((tries+1))
    sleep 0.5
  done
  kiosk_log "fullscreen helper could not find/apply Surf window for pid=${surf_pid:-unknown}"
  return 1
}

# 3. Launch surf, keep asking Openbox to fullscreen it in the background,
# and immediately wait on the browser PID. Older builds ran fullscreen_surf
# in front of wait; if surf exited during the retry window, relaunch could be
# delayed long enough to look broken on a kiosk. The browser loop should be
# boring: surf exits, helper stops, log the reason, relaunch a few seconds later.
# TERM/INT/HUP means the kiosk/session is shutting down; do not treat that as
# a browser crash or relaunch surf while LightDM/Xorg are stopping.
while [ "$KIOSK_STOPPING" -eq 0 ]; do
  removal_requested && { kiosk_log "uninstall requested; leaving kiosk without launching Surf"; break; }
  wait_if_paused || break
  removal_requested && { kiosk_log "uninstall requested after pause; leaving kiosk"; break; }
  if dash_safe_mode_active; then
    run_safe_mode_cycle "A previous Dash-Go recovery attempt is cooling down"
    continue
  fi
  # Every browser launch—not just initial boot—must wait for the local Go
  # runtime to answer with this payload's version. This closes the update race
  # where Surf could reach a just-restarted port before the service was ready
  # and remain parked on a connection-refused error page.
  if ! wait_for_local_server; then
    removal_requested && break
    run_safe_mode_cycle "The local dashboard service did not answer before Surf relaunch"
    continue
  fi
  if ! dash_note_kiosk_launch; then
    run_safe_mode_cycle "The dashboard browser restarted repeatedly in a short window"
    continue
  fi
  URL="$(dashboard_url)"
  LAUNCH_STARTED="$(date +%s)"
  if [ "$KIOSK_RUNTIME" = native ]; then
    kiosk_log "launching native kiosk bin=$KIOSK_NATIVE_PATH port=$PORT url=$URL"
    kiosk_status starting ""
    # A beacon left by a PREVIOUS run must not be read as this child's heartbeat.
    rm -f "$(kiosk_native_alive_file)" "$KIOSK_HANG_FLAG" 2>/dev/null || true
    "$KIOSK_NATIVE_PATH" run --port "$PORT" &
    SURF_PID=$!
    # The native presenter maps its own fullscreen window (x11::present at the
    # root size), so the wmctrl fullscreen helper is only needed by surf.
    kiosk_log "native kiosk launched pid=$SURF_PID"
    kiosk_status running "" "$SURF_PID"
    # R1b: the hang WATCHDOG replaces R1's one-shot probe. The child's frame loop touches
    # $XDG_RUNTIME_DIR/dashgo-kiosk.alive every 5 s (src/kiosk/alive.rs); after a 20 s grace
    # the watchdog polls the beacon every 5 s and reports the state once (presenting), then
    # SIGKILLs a child whose beacon is stale (> DASH_KIOSK_HANG_SECONDS) or that is stopped
    # (state T) — and leaves its pid in $KIOSK_HANG_FLAG so the exit is counted as a `hang`
    # strike below. It changes nothing else: the strike logic owns the decision.
    kiosk_native_hang_watch "$SURF_PID" >/dev/null 2>&1 &
    KIOSK_WATCHDOG_PID=$!
  else
    kiosk_log "launching surf url=$URL"
    surf "$URL" &
    SURF_PID=$!
    kiosk_log "surf launched pid=$SURF_PID"
    kiosk_status web "$KIOSK_STATUS_REASON" "$SURF_PID"
    (
      fullscreen_surf "$SURF_PID" || true
    ) &
    FULLSCREEN_PID=$!
    kiosk_log "fullscreen helper started pid=$FULLSCREEN_PID surf_pid=$SURF_PID"
  fi
  wait "$SURF_PID"
  SURF_RC=$?
  kiosk_log "kiosk process exited runtime=$KIOSK_RUNTIME pid=$SURF_PID rc=$SURF_RC"
  LAUNCH_AGE=$(( $(date +%s) - ${LAUNCH_STARTED:-0} ))

  # R1b: ONE strike counter, three failure kinds, one 24 h window.
  #   start — died inside the probe window (missing lib, exec format error, X11 mismatch);
  #   crash — exited non-0/143 after it;
  #   hang  — the watchdog above killed a frozen child (it left $KIOSK_HANG_FLAG).
  # Every one of them records `<epoch> <kind> <sha>` and the child is relaunched; the THIRD
  # strike in the window (DASH_KIOSK_NATIVE_MAX_FAILURES) writes the sticky marker and hands
  # the session to web for good. Fewer than three, and the ordinary relaunch below runs with
  # the existing restart backoff / safe-mode logic untouched.
  NATIVE_FAILED=0
  NATIVE_FAIL_KIND=""
  NATIVE_FAIL_REASON=""
  NATIVE_FAIL_PHRASE="failed to start"
  if [ "$KIOSK_RUNTIME" = native ] && [ "$KIOSK_NATIVE_FALLBACK" -eq 0 ] &&
     [ "$SURF_RC" -ne 0 ] && [ "$SURF_RC" -ne 143 ]; then
    NATIVE_FAIL_KIND=crash
    NATIVE_FAIL_REASON="crash rc=$SURF_RC"
    NATIVE_FAIL_PHRASE="failed to stay up"
    if [ -f "$KIOSK_HANG_FLAG" ] && [ "$(cat "$KIOSK_HANG_FLAG" 2>/dev/null || true)" = "$SURF_PID" ]; then
      NATIVE_FAIL_KIND=hang
      NATIVE_FAIL_REASON="hang watchdog rc=$SURF_RC"
      NATIVE_FAIL_PHRASE="was hung (watchdog)"
    elif [ "$LAUNCH_AGE" -lt "${DASH_KIOSK_NATIVE_PROBE_SECONDS:-15}" ]; then
      NATIVE_FAIL_KIND=start
      NATIVE_FAIL_PHRASE="failed to start"
      case "$SURF_RC" in
        126|127) NATIVE_FAIL_REASON="exec-error rc=$SURF_RC"; NATIVE_FAIL_PHRASE="failed to exec" ;;
        *) NATIVE_FAIL_REASON="start-failed rc=$SURF_RC" ;;
      esac
    fi
    rm -f "$KIOSK_HANG_FLAG" 2>/dev/null || true
    strikes="$(kiosk_note_native_failure "$NATIVE_FAIL_KIND")"
    kiosk_log "native kiosk strike kind=$NATIVE_FAIL_KIND rc=$SURF_RC age=${LAUNCH_AGE}s strikes=${strikes}/${KIOSK_NATIVE_MAX_FAILURES} window=${KIOSK_NATIVE_FAILURE_WINDOW}s"
    if [ "$strikes" -ge "$KIOSK_NATIVE_MAX_FAILURES" ] 2>/dev/null; then
      NATIVE_FAILED=1
      NATIVE_FAIL_REASON="$NATIVE_FAIL_REASON strikes=$strikes/$KIOSK_NATIVE_MAX_FAILURES"
    else
      kiosk_log "native kiosk restart: strike ${strikes}/${KIOSK_NATIVE_MAX_FAILURES} not yet a fallback; relaunching native"
      kiosk_status running "native-retry strikes=$strikes" ""
      # ONE meter wins. `dash_note_kiosk_launch`'s own burst (5 launches / 120 s) exists for the
      # web path, where there is no other counter; on native it would pre-empt the strike rule
      # with a safe-mode page on any device whose MAX_FAILURES is raised. Clearing it here keeps
      # the two from fighting: the strikes still hand the display to web at 3.
      if declare -F dash_clear_kiosk_restart_state >/dev/null 2>&1; then dash_clear_kiosk_restart_state; fi
    fi
  fi
  if [ "$NATIVE_FAILED" = 1 ]; then
    KIOSK_NATIVE_FALLBACK=1
    if command -v surf >/dev/null 2>&1; then
      KIOSK_RUNTIME=web
      KIOSK_RUNTIME_SOURCE="$KIOSK_RUNTIME_SOURCE-native-failed"
      KIOSK_STATUS_REASON="$NATIVE_FAIL_REASON"
      kiosk_record_native_fallback "$NATIVE_FAIL_REASON"
      kiosk_log "FALLBACK: native kiosk $NATIVE_FAIL_PHRASE ($NATIVE_FAIL_REASON) after ${LAUNCH_AGE}s; switching dashboard runtime to web (surf)"
      printf 'dashboard runtime=web source=native-failed rc=%s\n' "$SURF_RC"
      kiosk_status fallback "$NATIVE_FAIL_REASON" ""
      [ -n "${KIOSK_WATCHDOG_PID:-}" ] && kill "$KIOSK_WATCHDOG_PID" 2>/dev/null || true
      KIOSK_WATCHDOG_PID=""
    else
      kiosk_log "FALLBACK IMPOSSIBLE: native kiosk $NATIVE_FAIL_PHRASE ($NATIVE_FAIL_REASON) after ${LAUNCH_AGE}s and surf is not installed; staying on native"
      kiosk_status failed "$NATIVE_FAIL_REASON" ""
    fi
    SURF_PID=""
    cleanup_stale_webkit
    [ "$KIOSK_STOPPING" -eq 0 ] || break
    sleep_unless_stopping 1 || break
    continue
  fi
  case "$SURF_RC" in
    0|143) : ;;
    *) kiosk_log "kiosk exit looked unexpected runtime=$KIOSK_RUNTIME rc=$SURF_RC"; browser_snapshot ;;
  esac
  if [ -n "${KIOSK_WATCHDOG_PID:-}" ] && kill -0 "$KIOSK_WATCHDOG_PID" 2>/dev/null; then
    kill "$KIOSK_WATCHDOG_PID" 2>/dev/null || true
    wait "$KIOSK_WATCHDOG_PID" 2>/dev/null || true
  fi
  KIOSK_WATCHDOG_PID=""

  # A browser that stayed up for the whole restart window proves the loop was
  # not a crash storm; clear stale launch history to avoid false safe-mode.
  if [ "$LAUNCH_AGE" -ge "${DASH_KIOSK_RESTART_WINDOW:-120}" ] 2>/dev/null; then dash_clear_kiosk_restart_state; fi
  SURF_PID=""
  cleanup_stale_webkit
  if [ -n "${FULLSCREEN_PID:-}" ] && kill -0 "$FULLSCREEN_PID" 2>/dev/null; then
    kill_tree "$FULLSCREEN_PID" TERM
    wait "$FULLSCREEN_PID" 2>/dev/null || true
  fi
  FULLSCREEN_PID=""
  [ "$KIOSK_STOPPING" -eq 0 ] || break
  removal_requested && { kiosk_log "uninstall requested after Surf exit; not relaunching"; break; }
  kiosk_log "surf relaunching in 3s"
  sleep_unless_stopping 3 || break
  # Surf exits are recovered here. Normal updates recycle Surf only, keeping
  # this launcher and the surrounding LightDM/Openbox session alive.
done

cleanup_kiosk_lock
exit 0
