#!/usr/bin/env bash
# dashboard-post-update-verify.sh — bounded final update verifier.
# It verifies only the just-updated local runtime while the updater lock is
# intentionally held. The normal health guard is designed to skip under that
# lock and must never be used as this transaction's success criterion.
set -u
HOME="${HOME:-$(getent passwd "$(id -u)" 2>/dev/null | awk -F: '{print $6}' || true)}"
[ -n "$HOME" ] || exit 1
DASH="${DASH:-$HOME/dashboard}"
CACHE_DIR="$DASH/cache"
BIN_DIR="$DASH/bin"
MARKER="$CACHE_DIR/post-update-verify.json"
LOG="$DASH/logs/update.log"
SERVER="$BIN_DIR/dashboard-control-server"
log(){ printf '%s post-update-verify: %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" >> "$LOG" 2>/dev/null || true; }
[ -r "$MARKER" ] || exit 0
[ -x "$SERVER" ] || { log "cannot read update marker: dashboard control server is missing"; exit 1; }
json_get(){ "$SERVER" --json-get "$1" "$2" 2>/dev/null || true; }
record(){ "$SERVER" --update-job --file "$MARKER" "$@" >/dev/null 2>&1 || return 1; }
stage="$(json_get "$MARKER" stage)"
target="$(json_get "$MARKER" target)"
previous="$(json_get "$MARKER" previousVersion)"
[ -n "$target" ] || target="$(cat "$DASH/VERSION" 2>/dev/null || true)"
runtime_ready_for_target(){
  local tmp go version
  tmp="$(mktemp "$CACHE_DIR/.post-update-ready.XXXXXX" 2>/dev/null)" || return 1
  if ! curl -fsS --max-time 3 http://127.0.0.1:8090/api/ready > "$tmp" 2>/dev/null; then rm -f "$tmp"; return 1; fi
  go="$(json_get "$tmp" goServer)"; version="$(json_get "$tmp" version)"
  rm -f "$tmp"
  [ "$go" = "true" ] && [ "$version" = "$target" ]
}
health_api_is_safe(){
  local tmp device
  tmp="$(mktemp "$CACHE_DIR/.post-update-health.XXXXXX" 2>/dev/null)" || return 1
  if ! curl -fsS --max-time 3 http://127.0.0.1:8090/api/health > "$tmp" 2>/dev/null; then rm -f "$tmp"; return 1; fi
  device="$(json_get "$tmp" device)"
  rm -f "$tmp"
  [ "$device" != "failing" ]
}
service_is_active(){
  command -v systemctl >/dev/null 2>&1 || return 1
  systemctl is-active --quiet dashboard-server.service 2>/dev/null
}
kiosk_pause_released(){ [ ! -e "$CACHE_DIR/kiosk-paused" ]; }
browser_observed(){ pgrep -u "$(id -u)" -x surf >/dev/null 2>&1; }

# --- release manifest declaration (2.0.0+) -----------------------------------
# A 2.0.0+ manifest keeps "runtime": "go" for the Go server — the field every
# 1.5.x installer/updater already reads — and adds "kioskRuntime": "native" to
# declare that this payload's display runtime is the native kiosk. The update is
# not verified as a native-kiosk release unless the installed manifest states
# that and the kiosk files it names are on disk. 1.5.x manifests have no
# declaration and are unaffected. Kept independent of the payload libraries: the
# verifier must decide even when the updated tree is only partly readable.
manifest_kiosk_runtime_problem(){  # manifest root [version]
  local manifest="${1:-}" root="${2:-}" version="${3:-}" raw major declared f saw_binary=0 saw_styles=0
  [ -n "$manifest" ] && [ -n "$root" ] || { printf '%s\n' 'the release manifest or install root is missing'; return 0; }
  [ -n "$version" ] || version="$(head -1 "$root/VERSION" 2>/dev/null | tr -d ' \r')"
  major="${version%%.*}"
  case "$major" in ''|*[!0-9]*) return 0 ;; esac
  [ "$major" -ge 2 ] || return 0
  raw="$(tr -d ' \t\n\r' < "$manifest" 2>/dev/null)" || { printf '%s\n' 'the release manifest is unreadable'; return 0; }
  [ -n "$raw" ] || { printf '%s\n' 'the release manifest is empty'; return 0; }
  printf '%s' "$raw" | grep -Fq '"runtime":"go"' ||
    { printf '%s\n' 'the release manifest no longer declares the Go server runtime ("runtime": "go")'; return 0; }
  declared="$(printf '%s' "$raw" | sed -nE 's/.*"kioskRuntime":"([^"]*)".*/\1/p' | head -1)"
  [ "$declared" = native ] ||
    { printf '%s\n' 'the release manifest does not declare the native kiosk runtime ("kioskRuntime": "native")'; return 0; }
  printf '%s' "$raw" | grep -Fq '"path":"bin/dashgo-kiosk"' ||
    { printf '%s\n' 'the release manifest does not name bin/dashgo-kiosk'; return 0; }
  printf '%s' "$raw" | grep -Eq '"path":"bin/dashgo-kiosk-linux-[a-z0-9]+"' ||
    { printf '%s\n' 'the release manifest does not name a per-architecture native kiosk binary'; return 0; }
  printf '%s' "$raw" | grep -Fq '"path":"kiosk-data/themes/basic_palette.json"' ||
    { printf '%s\n' 'the release manifest does not name the native kiosk theme palette'; return 0; }
  printf '%s' "$raw" | grep -Eq '"path":"kiosk-data/visual/styles_[0-9]+x[0-9]+\.json"' ||
    { printf '%s\n' 'the release manifest does not name a native kiosk style table'; return 0; }
  [ -e "$root/bin/dashgo-kiosk" ] ||
    { printf '%s\n' 'the installed bin/dashgo-kiosk selector is missing'; return 0; }
  for f in "$root"/bin/dashgo-kiosk-linux-*; do
    [ -e "$f" ] && { saw_binary=1; break; }
  done
  [ "$saw_binary" = 1 ] || { printf '%s\n' 'the installed per-architecture native kiosk binary is missing'; return 0; }
  [ -f "$root/kiosk-data/themes/basic_palette.json" ] ||
    { printf '%s\n' 'the installed native kiosk theme palette is missing'; return 0; }
  for f in "$root"/kiosk-data/visual/styles_*x*.json; do
    [ -e "$f" ] && { saw_styles=1; break; }
  done
  [ "$saw_styles" = 1 ] || { printf '%s\n' 'the installed native kiosk style table is missing'; return 0; }
}

# --- display verification (2.0.0 dual runtime) --------------------------------
# 1.5.x verified a surf relaunch. 2.0.0 runs dashgo-kiosk by default, so the same
# transaction has to prove the NATIVE display is alive and presenting — and it has
# to accept a working web fallback instead of rolling back a display that works.
KIOSK_STATUS="$CACHE_DIR/kiosk-runtime-status.json"
KIOSK_LOG_FILE="$DASH/logs/kiosk.log"
SESSION_LOG="$DASH/logs/openbox-session.log"
# The native kiosk's own liveness record: written at boot by the frame loop's
# lifecycle seam (kiosk-beat.json in the rotator state dir).
KIOSK_BEAT="${XDG_CACHE_HOME:-$HOME/.cache}/dashgo/kiosk-beat.json"

kiosk_runtime(){
  local r=""
  [ -r "$KIOSK_STATUS" ] && r="$(json_get "$KIOSK_STATUS" runtime)"
  if [ -z "$r" ] && [ -r "$KIOSK_LOG_FILE" ]; then
    r="$(grep -F 'dashboard runtime=' "$KIOSK_LOG_FILE" 2>/dev/null | tail -n 1 | sed -n 's/.*runtime=\([a-z]*\).*/\1/p')"
  fi
  printf '%s\n' "${r:-unknown}"
}
kiosk_runtime_reason(){ [ -r "$KIOSK_STATUS" ] && json_get "$KIOSK_STATUS" reason; }
# A release ships `bin/dashgo-kiosk` as a selector that execs the per-arch
# binary, so `comm` is "dashgo-kiosk-li" (15 characters) and an exact-name match
# never sees a release-built kiosk. Match the executable instead, and only for
# THIS install's bin/ directory (a second checkout on the same machine is not
# this device's display). The kernel appends " (deleted)" once an update has
# replaced the file under a live child.
native_observed(){
  local uid dir pid exe base state
  uid="$(id -u 2>/dev/null || echo '')"
  case "$uid" in ''|*[!0-9]*) return 1 ;; esac
  for dir in /proc/[0-9]*; do
    pid="${dir#/proc/}"
    [ "$(stat -c %u "$dir" 2>/dev/null || echo x)" = "$uid" ] || continue
    state="$(awk '{ sub(/^.*\) /, ""); print $1 }' "$dir/stat" 2>/dev/null || true)"
    case "$state" in ''|Z) continue ;; esac
    exe="$(readlink "$dir/exe" 2>/dev/null || true)"
    case "$exe" in
      "$BIN_DIR"/*) ;;
      *) continue ;;
    esac
    base="${exe##*/}"; base="${base% (deleted)}"
    case "$base" in dashgo-kiosk|dashgo-kiosk-linux-*) return 0 ;; esac
  done
  return 1
}
native_beat_age(){
  local mtime
  [ -f "$KIOSK_BEAT" ] || return 1
  mtime="$(stat -c %Y "$KIOSK_BEAT" 2>/dev/null || echo 0)"
  [ "$mtime" -gt 0 ] || return 1
  printf '%s\n' "$(( $(date +%s) - mtime ))"
}
native_beat_fresh(){
  local age
  age="$(native_beat_age 2>/dev/null || true)"
  [ -n "$age" ] && [ "$age" -ge 0 ] && [ "$age" -le "${1:-900}" ]
}
# `SCENE source=…` is printed once per native run (xhost.rs). A run whose live
# style table could not be loaded prints `source=empty frame` — the black-screen
# signature. Absent means the line was not captured (never fatal on its own).
native_scene_state(){
  local line
  [ -r "$SESSION_LOG" ] || { printf 'absent\n'; return 0; }
  line="$(grep -F 'SCENE source=' "$SESSION_LOG" 2>/dev/null | tail -n 1)"
  [ -n "$line" ] || { printf 'absent\n'; return 0; }
  case "$line" in
    *"empty frame"*) printf 'empty\n' ;;
    *) printf 'live\n' ;;
  esac
}
# verified | black | missing
kiosk_display_state(){
  local rt
  rt="$(kiosk_runtime)"
  case "$rt" in
    native)
      if native_observed; then
        if [ "$(native_scene_state)" = empty ]; then printf 'black\n'; else printf 'verified\n'; fi
      else
        printf 'missing\n'
      fi
      ;;
    *)
      if browser_observed || native_observed; then printf 'verified\n'; else printf 'missing\n'; fi
      ;;
  esac
}

# --- 1.5.x -> 2.x launcher hand-off ----------------------------------------------
# The update that takes a 1.5.x device to 2.x is run by the device's RESIDENT
# 1.5.x installer, and the running 1.5.x kiosk.sh loop survives the payload swap:
# the installer replaces kiosk.sh by rename, bash keeps the old script open on fd
# 255 (it then reads "<path> (deleted)"), and that old loop relaunches surf
# forever. Recycling the display process never reaches the 2.x launcher, so the
# native kiosk would only appear after a reboot. Ending the OLD LOOP does:
# dashboard-lite-session.sh starts kiosk.sh again from disk five seconds later
# (1.5.26's session loop documents exactly this updater case). Only a loop owned
# by that session is ended — a launcher with no restart loop is left alone and
# the device switches at its next reboot.
DASH_REAL="$(cd "$DASH" 2>/dev/null && pwd -P || printf '%s' "$DASH")"
stale_launcher_pids(){
  local uid dir pid script ppid pcmd
  uid="$(id -u 2>/dev/null || echo '')"
  case "$uid" in ''|*[!0-9]*) return 0 ;; esac
  for dir in /proc/[0-9]*; do
    pid="${dir#/proc/}"
    [ "$(stat -c %u "$dir" 2>/dev/null || echo x)" = "$uid" ] || continue
    script="$(readlink "$dir/fd/255" 2>/dev/null || true)"
    case "$script" in
      "$DASH/kiosk.sh (deleted)"|"$DASH_REAL/kiosk.sh (deleted)") ;;
      *) continue ;;
    esac
    ppid="$(awk '{ sub(/^.*\) /, ""); print $2 }' "$dir/stat" 2>/dev/null || true)"
    case "$ppid" in ''|*[!0-9]*) continue ;; esac
    pcmd="$(tr '\0' ' ' < "/proc/$ppid/cmdline" 2>/dev/null || true)"
    case "$pcmd" in *dashboard-lite-session.sh*) printf '%s\n' "$pid" ;; esac
  done
}
# Ends every stale session-owned launcher once; returns 0 when it ended one.
recycle_stale_launcher(){
  local pids pid
  pids="$(stale_launcher_pids | tr '\n' ' ')"
  [ -n "${pids// /}" ] || return 1
  for pid in $pids; do kill -TERM "$pid" 2>/dev/null || true; done
  log "ended the pre-update kiosk launcher (pid ${pids% }) so the session starts the updated kiosk.sh"
  return 0
}

verify_seconds="${DASH_POST_UPDATE_VERIFY_SECONDS:-75}"
case "$verify_seconds" in
  ''|*[!0-9]*) verify_seconds=75 ;;
esac
[ "$verify_seconds" -ge 15 ] 2>/dev/null || verify_seconds=15
[ "$verify_seconds" -le 300 ] 2>/dev/null || verify_seconds=300
deadline=$(( $(date +%s) + verify_seconds ))
good=0
browser_seen=0
display_state=""
launcher_recycled=0
# A 2.x release that does not prove its display runtime never passes this check,
# so the update rolls back instead of leaving an undeclared display behind.
manifest_problem="$(manifest_kiosk_runtime_problem "$DASH/manifest.json" "$DASH" "$target" 2>/dev/null || true)"
[ -z "$manifest_problem" ] || log "release manifest does not prove the native kiosk runtime: $manifest_problem"
while [ "$(date +%s)" -lt "$deadline" ]; do
  if runtime_ready_for_target && health_api_is_safe && service_is_active && kiosk_pause_released && [ -z "$manifest_problem" ]; then
    # A display drawn by the PRE-update launcher is not the updated release's display.
    if [ "$launcher_recycled" = 0 ] && recycle_stale_launcher; then
      launcher_recycled=1
      sleep 3
      continue
    fi
    display_state="$(kiosk_display_state)"
    if [ "$display_state" = verified ]; then
      good=1
      browser_observed && browser_seen=1
      break
    fi
  fi
  sleep 3
done
if [ "$good" = 1 ]; then
  runtime="$(kiosk_runtime)"
  fallback_reason="$(kiosk_runtime_reason)"
  detail="The updated local server passed bounded readiness, service, API, and kiosk-pause checks."
  [ "$launcher_recycled" = 1 ] && detail="$detail The pre-update kiosk launcher was handed over to the updated one."
  if [ "$runtime" = native ]; then
    detail="$detail The native dashgo-kiosk display is running"
    if native_beat_fresh "$(( verify_seconds + 120 ))"; then
      detail="$detail and wrote a current liveness beat."
    else
      detail="$detail (no current liveness beat yet; it beats at boot and every 10 minutes)."
    fi
  elif [ "$browser_seen" = 1 ]; then
    detail="$detail Dash-Go Surf was observed after the kiosk transition."
  else
    detail="$detail The kiosk display was not observed yet; its existing loop will continue normal bounded retry."
  fi
  # A native kiosk that failed over to the web runtime is a WORKING display: say
  # so plainly and keep the update, instead of rolling back a device that paints.
  case "$fallback_reason" in
    *native-failed*|*crash-loop*|*arch-mismatch*|*exec-error*|*start-failed*|*not-executable*)
      detail="$detail The native kiosk could not start ($fallback_reason); the web runtime is carrying the display until the next update replaces the binary." ;;
  esac
  record --state success --label "Post-update runtime check passed" --detail "$detail" --health-checked true --rolled-back false --rollback-attempted false --rollback-succeeded false --code 0 || true
  [ -n "$stage" ] && rm -rf "$stage" 2>/dev/null || true
  log "runtime verified for ${target:-update}; retained rollback snapshot removed; runtime=$runtime display=$display_state browser_seen=$browser_seen"
  exit 0
fi
log "runtime verification failed for ${target:-update} (runtime=$(kiosk_runtime) display=${display_state:-not-ready}); attempting one local rollback to ${previous:-previous release}"
[ -z "$manifest_problem" ] || log "rollback cause: $manifest_problem"
record --state rollback-requested --label "Runtime verification failed" --detail "The updated release did not pass its bounded local runtime check (runtime=$(kiosk_runtime), display=${display_state:-not-ready}); attempting one local rollback." --health-checked true --rolled-back false --rollback-attempted true --rollback-succeeded false --code 1 || true
if [ -n "$stage" ] && [ -x "$HOME/install.sh" ]; then
  log "running local rollback stage=$stage"
  if DASH_UPDATE_ROLLBACK_ATTEMPTED=1 "$HOME/install.sh" --rollback-update "$stage" >>"$LOG" 2>&1; then
    record --state rolledback --label "Rolled back" --detail "The updated release failed bounded runtime verification and the prior release was restored and verified." --health-checked true --rolled-back true --rollback-attempted true --rollback-succeeded true --code 1 || true
    log "rollback verified for ${previous:-previous release}"
    exit 1
  fi
fi
record --state failed --label "Rollback failed" --detail "The updated release failed bounded runtime verification and the prior release could not be restored automatically. Review update.log." --health-checked true --rolled-back false --rollback-attempted true --rollback-succeeded false --code 1 || true
log "rollback failed or was unavailable"
exit 1
