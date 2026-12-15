#!/bin/bash
# Dash-Go kiosk launcher helpers. Sourced by kiosk.sh after it initializes the
# dashboard paths and process-state globals. Keep reusable launch/process work
# here so the executable kiosk entrypoint remains small and auditable.

kiosk_log(){
  # A caller that only wants a decision (Doctor, the cron writer) may source this file
  # without a log path: never append to "/kiosk.log".
  [ -n "${LOG_DIR:-}" ] && [ -n "${KIOSK_LOG:-}" ] || return 0
  mkdir -p "$LOG_DIR" 2>/dev/null || true
  printf '%s %s\n' "$(date '+%Y-%m-%d %H:%M:%S')" "$*" >> "$KIOSK_LOG" 2>/dev/null || true
}

cleanup_kiosk_lock(){
  if [ -d "$KIOSK_LOCK_DIR" ] && [ "$(cat "$KIOSK_LOCK_PID" 2>/dev/null || true)" = "$$" ]; then
    rm -rf "$KIOSK_LOCK_DIR" 2>/dev/null || true
  fi
}

kill_tree(){
  local pid="${1:-}" sig="${2:-TERM}" child
  [ -n "$pid" ] || return 0
  kill -0 "$pid" 2>/dev/null || return 0
  for child in $(pgrep -P "$pid" 2>/dev/null || true); do
    kill_tree "$child" "$sig"
  done
  kill "-$sig" "$pid" 2>/dev/null || true
}

wait_for_exit(){
  local pid="${1:-}" tries="${2:-5}" i
  [ -n "$pid" ] || return 0
  for i in $(seq 1 "$tries" 2>/dev/null || echo 1 2 3 4 5); do
    kill -0 "$pid" 2>/dev/null || return 0
    sleep 1
  done
  kill -0 "$pid" 2>/dev/null || return 0
  return 1
}

browser_snapshot(){
  kiosk_log "browser snapshot: $(free -m 2>/dev/null | awk '/^Mem:/{printf "mem=%s/%sMB avail=%sMB",$3,$2,$7}') $(zramctl --noheadings --output DATA,TOTAL --bytes 2>/dev/null | awk '{d+=$1;t+=$2} END{if(t>0)printf "zram=%.1f/%.1fMB",d/1024/1024,t/1024/1024}')"
  ps -eo pid,ppid,comm,rss,vsz,args --sort=-rss 2>/dev/null | grep -E 'surf|WebKit|dashboard|Xorg|openbox' | head -12 | while IFS= read -r line; do
    kiosk_log "browser process: $line"
  done
}

cleanup_stale_webkit(){
  # WebKitGTK on low-memory Pi/WebKit builds can occasionally leave a web or
  # network process around after surf exits.  Keep this user-scoped and only
  # run it between surf launches so normal active browsing is not affected.
  local uid stale="" pid
  uid="$(id -u 2>/dev/null || echo '')"
  [ -n "$uid" ] || return 0
  for pid in $(pgrep -u "$uid" -f '/WebKit(Web|Network)Process' 2>/dev/null || true); do
    [ -n "$pid" ] || continue
    stale="$stale $pid"
  done
  [ -n "$stale" ] || return 0
  kiosk_log "cleaning stale WebKit child processes:$stale"
  kill $stale >/dev/null 2>&1 || true
  sleep 1
  for pid in $stale; do
    kill -0 "$pid" 2>/dev/null && kill -KILL "$pid" >/dev/null 2>&1 || true
  done
}

stop_kiosk_now(){
  KIOSK_STOPPING=1
  trap - INT TERM HUP

  if [ -n "${LITE_DEFERRED_PID:-}" ] && kill -0 "$LITE_DEFERRED_PID" 2>/dev/null; then
    kill_tree "$LITE_DEFERRED_PID" TERM
  fi

  if [ -n "${FULLSCREEN_PID:-}" ] && kill -0 "$FULLSCREEN_PID" 2>/dev/null; then
    kill_tree "$FULLSCREEN_PID" TERM
    wait "$FULLSCREEN_PID" 2>/dev/null || true
    FULLSCREEN_PID=""
  fi

  if [ -n "${SURF_PID:-}" ] && kill -0 "$SURF_PID" 2>/dev/null; then
    kiosk_log "stopping surf pid=$SURF_PID"
    kill_tree "$SURF_PID" TERM
    wait_for_exit "$SURF_PID" 5 || kill_tree "$SURF_PID" KILL
  fi

  # Safety sweep for helpers started by this launcher. xbindkeys may orphan
  # itself under pid 1, so match the dashboard-specific config path too.
  pkill -f "xbindkeys.*dashboard-xbindkeys.conf" >/dev/null 2>&1 || true
  pkill -x unclutter >/dev/null 2>&1 || true
  for child in $(pgrep -P "$$" 2>/dev/null || true); do
    kill_tree "$child" TERM
  done

  cleanup_kiosk_lock
  exit 0
}

acquire_kiosk_lock(){
  mkdir -p "$CACHE_DIR" 2>/dev/null || true
  local oldpid oldcmd tries=0
  while ! mkdir "$KIOSK_LOCK_DIR" 2>/dev/null; do
    oldpid="$(cat "$KIOSK_LOCK_PID" 2>/dev/null || true)"
    if [ -n "$oldpid" ] && kill -0 "$oldpid" 2>/dev/null; then
      oldcmd="$(tr '\0' ' ' < "/proc/$oldpid/cmdline" 2>/dev/null || true)"
      case "$oldcmd" in
        *"$DASH/kiosk.sh"*|*"kiosk.sh"*)
          echo "Dash-Go kiosk already running as pid $oldpid; this duplicate launcher will exit."
          exit 0
          ;;
      esac
    fi
    rm -rf "$KIOSK_LOCK_DIR" 2>/dev/null || true
    tries=$((tries+1))
    [ "$tries" -gt 3 ] && { echo "Could not acquire kiosk lock; exiting duplicate launcher."; exit 0; }
    sleep 1
  done
  printf '%s\n' "$$" > "$KIOSK_LOCK_PID"
}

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
    sleep 35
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

# ---------------------------------------------------------------- runtime selection
# ONE decision, shared by the launcher, Doctor's scheduler check and the cron writer (R1b).
# Everything below is pure reading: the markers are pruned by kiosk.sh's
# `select_kiosk_runtime`, so a read-only caller can never change a device's runtime.
: "${DASH:=$HOME/dashboard}"
: "${BIN_DIR:=$DASH/bin}"
: "${CACHE_DIR:=$DASH/cache}"
: "${KIOSK_NATIVE_BIN:=${DASH_KIOSK_BIN:-$BIN_DIR/dashgo-kiosk}}"
: "${KIOSK_NATIVE_DATA:=${DASHGO_KIOSK_DATA:-$DASH/kiosk-data}}"
: "${KIOSK_NATIVE_FALLBACK_FILE:=$CACHE_DIR/kiosk-native-fallback}"
: "${KIOSK_NATIVE_FAILURES:=${CACHE_DIR}/kiosk-native-failures}"
: "${KIOSK_NATIVE_MAX_FAILURES:=${DASH_KIOSK_NATIVE_MAX_FAILURES:-3}}"
# One strike window for every failure kind (start, crash, hang): 24 h (R1b owner ruling).
: "${KIOSK_NATIVE_FAILURE_WINDOW:=${DASH_KIOSK_NATIVE_FAILURE_WINDOW:-86400}}"
KIOSK_NATIVE_PATH=""
KIOSK_NATIVE_REJECT=""
KIOSK_RUNTIME=""
KIOSK_RUNTIME_SOURCE=""
KIOSK_RUNTIME_REASON=""

# `kioskRuntime` in config/config.local.js (the file the local runtime knobs live in).
dashboard_config_runtime(){
  local cfg="${DASH:-$HOME/dashboard}/config/config.local.js" r=""
  if [ -r "$cfg" ]; then
    r="$(sed -nE 's/.*kioskRuntime[[:space:]]*:[[:space:]]*"([^"]+)".*/\1/p' "$cfg" | head -1 | tr '[:upper:]' '[:lower:]')"
  fi
  printf '%s\n' "$r"
}
kiosk_host_arch(){
  case "$(uname -m 2>/dev/null || echo unknown)" in
    x86_64|amd64) printf 'x86_64\n' ;;
    i?86) printf 'i686\n' ;;
    aarch64|arm64) printf 'aarch64\n' ;;
    armv7l|armv8l) printf 'armv7\n' ;;
    armv6l) printf 'armv6\n' ;;
    *) printf 'unknown\n' ;;
  esac
}
# The RELEASE asset name for this CPU: `bin/dashgo-kiosk-linux-amd64|386|arm64|armv7|armv6`
# (RELEASING.md, "Native kiosk payload"). `uname -m` never names an asset directly, and
# the installer's manifest/quarantine rules accept only this spelling, so the launcher
# has to ask for the same one. The pre-2.0.0 development kits shipped
# `dashgo-kiosk-<uname -m>`; that name stays a fallback in the resolver below.
kiosk_release_arch(){
  case "$(uname -m 2>/dev/null || echo unknown)" in
    x86_64|amd64) printf 'amd64\n' ;;
    i?86) printf '386\n' ;;
    aarch64|arm64) printf 'arm64\n' ;;
    armv6l) printf 'armv6\n' ;;
    armv7l|armv8l) printf 'armv7\n' ;;
    *) printf 'unknown\n' ;;
  esac
}
# The ELF e_machine this host executes (empty when the arch is not mapped).
kiosk_expected_elf_machine(){
  case "$(kiosk_host_arch)" in
    x86_64) printf '62\n' ;;
    i686) printf '3\n' ;;
    aarch64) printf '183\n' ;;
    armv7|armv6) printf '40\n' ;;
  esac
}
# Empty for a non-ELF file (a selector script is legitimate, exactly like
# bin/dashboard-control-server), else the ELF machine number.
kiosk_elf_machine(){
  local magic
  magic="$(head -c 4 "$1" 2>/dev/null | od -An -tx1 2>/dev/null | tr -d ' \n')"
  case "$magic" in 7f454c46) ;; *) return 0 ;; esac
  od -An -tu1 -j18 -N2 "$1" 2>/dev/null | awk 'NF{print $1 + 256*$2; exit}'
}
kiosk_native_arch_ok(){
  local want have
  have="$(kiosk_elf_machine "$1")"
  [ -n "$have" ] || return 0
  want="$(kiosk_expected_elf_machine)"
  [ -n "$want" ] && [ "$have" = "$want" ]
}
# Resolve the native binary: the configured path, then the per-arch name a release asset
# ships (`dashgo-kiosk-linux-<goarch>`, the one the manifest and the installer's
# quarantine use), then the pre-2.0.0 kit name (`dashgo-kiosk-<uname -m>`) so a device
# left on a development build still runs, then the plain name. A wrong-arch or
# non-executable file is rejected HERE, before
# any fork, so it can never paint a black frame (and needs no strikes: it can never run).
resolve_kiosk_native_bin(){
  local cand
  KIOSK_NATIVE_PATH=""; KIOSK_NATIVE_REJECT=""
  for cand in "$KIOSK_NATIVE_BIN" \
              "$BIN_DIR/dashgo-kiosk-linux-$(kiosk_release_arch)" \
              "$BIN_DIR/dashgo-kiosk-$(kiosk_host_arch)" \
              "$BIN_DIR/dashgo-kiosk"; do
    [ -n "$cand" ] || continue
    [ -e "$cand" ] || continue
    if [ ! -x "$cand" ]; then KIOSK_NATIVE_REJECT="not-executable"; continue; fi
    if ! kiosk_native_arch_ok "$cand"; then KIOSK_NATIVE_REJECT="arch-mismatch"; continue; fi
    KIOSK_NATIVE_PATH="$cand"
    return 0
  done
  return 1
}
kiosk_native_data_present(){
  local s
  for s in "$KIOSK_NATIVE_DATA"/visual/styles_*x*.json; do
    [ -r "$s" ] && [ -r "$KIOSK_NATIVE_DATA/themes/basic_palette.json" ] && return 0
  done
  return 1
}
kiosk_native_present(){ [ -n "$KIOSK_NATIVE_PATH" ] && kiosk_native_data_present; }
# The identity of the binary a remembered fallback (or a strike) belongs to. A new binary
# (any update) changes this value, which is what re-enables native.
kiosk_native_fingerprint(){
  local f="$KIOSK_NATIVE_PATH"
  [ -n "$f" ] && [ -f "$f" ] || return 1
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$f" 2>/dev/null | awk '{print $1; exit}'
    return 0
  fi
  printf '%s-%s\n' "$(stat -c %s "$f" 2>/dev/null || echo 0)" "$(stat -c %Y "$f" 2>/dev/null || echo 0)"
}
kiosk_fallback_reason(){ sed -n 's/^reason=//p' "$KIOSK_NATIVE_FALLBACK_FILE" 2>/dev/null | head -1; }
# ------------------------------------------------------------------ process identity
# A 2.0.0 release ships `bin/dashgo-kiosk` as a SHELL SELECTOR that execs the
# per-architecture binary (`dashgo-kiosk-linux-<arch>`), exactly like
# `bin/dashboard-control-server`. After that exec the kernel reports the NEW
# name, and `comm` is cut at 15 characters ("dashgo-kiosk-li"), so a
# `pgrep -x dashgo-kiosk` / `comm == dashgo-kiosk` test can never match a
# release-built kiosk. Everything that looks for the running kiosk must match
# the executable name instead, and must still match after an update replaced
# the binary (the kernel then appends " (deleted)" to /proc/<pid>/exe).
kiosk_native_exe_is_kiosk(){  # /proc/<pid>/exe target or a bare name
  local base="${1##*/}"
  base="${base% (deleted)}"
  case "$base" in
    dashgo-kiosk|dashgo-kiosk-linux-*) return 0 ;;
  esac
  return 1
}
# pids of a live (non-zombie) native kiosk for one user; read-only /proc scan.
# ROOT (optional) restricts the match to executables inside that tree, so a
# second checkout on the same machine is never mistaken for this device's kiosk.
kiosk_native_pids(){  # [user] [root]
  local want uid root="${2:-}" dir pid exe state
  want="${1:-$(id -un 2>/dev/null || true)}"
  [ -n "$want" ] || want="$(id -u 2>/dev/null || echo '')"
  uid="$(id -u "$want" 2>/dev/null || true)"
  case "$uid" in ''|*[!0-9]*) return 0 ;; esac
  for dir in /proc/[0-9]*; do
    pid="${dir#/proc/}"
    [ "$(stat -c %u "$dir" 2>/dev/null || echo x)" = "$uid" ] || continue
    state="$(kiosk_proc_state "$pid")"
    case "$state" in ''|Z) continue ;; esac
    exe="$(readlink "$dir/exe" 2>/dev/null || true)"
    [ -n "$exe" ] || continue
    kiosk_native_exe_is_kiosk "$exe" || continue
    if [ -n "$root" ]; then
      case "$exe" in "$root"/*) ;; *) continue ;; esac
    fi
    printf '%s\n' "$pid"
  done
}
kiosk_native_running(){  # [user] [root]
  [ -n "$(kiosk_native_pids "${1:-}" "${2:-}" | head -1)" ]
}
kiosk_native_fallback_active(){
  local want got
  [ -f "$KIOSK_NATIVE_FALLBACK_FILE" ] || return 1
  want="$(sed -n 's/^binary=//p' "$KIOSK_NATIVE_FALLBACK_FILE" 2>/dev/null | head -1)"
  got="$(kiosk_native_fingerprint 2>/dev/null || true)"
  [ -n "$want" ] && [ -n "$got" ] && [ "$want" = "$got" ]
}
# ------------------------------------------------- release manifest declaration
# Dash-Go 2.0.0+ manifests keep `"runtime": "go"` for the Go server — the field
# every 1.5.x installer/updater already reads — and add the explicit
# `"kioskRuntime": "native"` declaration plus the kiosk files it names. A 2.x
# install whose manifest does not state that (or whose kiosk payload is not on
# disk) fails closed: the launcher stays on the web runtime instead of exec'ing
# a binary the release itself did not declare.
# Kept independent of the installer's copy: this file ships in the payload and
# must decide with nothing but the installed tree.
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
# The runtime this device WOULD run right now: sets KIOSK_RUNTIME (`native`|`web`),
# KIOSK_RUNTIME_SOURCE and KIOSK_RUNTIME_REASON. Precedence, highest first:
#   DASH_KIOSK_RUNTIME=native|web   (environment)
#   kioskRuntime: "native"|"web"    (config/config.local.js)
#   auto                            native when the binary AND its runtime data are usable
# A remembered fallback for the SAME binary keeps web even when native is requested.
kiosk_runtime_select(){
  local want="${DASH_KIOSK_RUNTIME:-}" source=env reason="" problem=""
  if [ -z "$want" ]; then want="$(dashboard_config_runtime)"; source=config; fi
  if [ -z "$want" ]; then want=auto; source=default; fi
  want="$(printf '%s' "$want" | tr '[:upper:]' '[:lower:]')"
  resolve_kiosk_native_bin || true
  # 2.0.0+: the release manifest must declare the native kiosk runtime before
  # this device execs it. A 2.x install whose manifest is missing the
  # declaration (or whose declared kiosk payload is gone) fails closed to the
  # web runtime even when native was explicitly requested. 1.5.x installs have
  # no declaration and are unaffected.
  problem="$(manifest_kiosk_runtime_problem "${DASH:-$HOME/dashboard}/manifest.json" "${DASH:-$HOME/dashboard}" 2>/dev/null || true)"
  if [ -n "$problem" ]; then
    KIOSK_RUNTIME=web
    KIOSK_RUNTIME_SOURCE="$source-manifest-undeclared"
    KIOSK_RUNTIME_REASON="manifest-kiosk-runtime-invalid"
    return 0
  fi
  case "$want" in
    native)
      if kiosk_native_present; then
        if kiosk_native_fallback_active; then
          KIOSK_RUNTIME=web; source="$source-native-disabled"
          reason="native-disabled:$(kiosk_fallback_reason)"
        else
          KIOSK_RUNTIME=native; reason=""
        fi
      else
        KIOSK_RUNTIME=web; source="$source-native-unavailable"
        reason="${KIOSK_NATIVE_REJECT:-missing-data}"
      fi ;;
    web|surf|off|no|false|0|disabled) KIOSK_RUNTIME=web ;;
    auto)
      if kiosk_native_present && ! kiosk_native_fallback_active; then
        KIOSK_RUNTIME=native; source="$source-auto"
      else
        KIOSK_RUNTIME=web
        if kiosk_native_present; then source="$source-auto-native-disabled"; reason="native-disabled:$(kiosk_fallback_reason)"
        elif [ -n "$KIOSK_NATIVE_REJECT" ]; then source="$source-auto-native-unavailable"; reason="$KIOSK_NATIVE_REJECT"
        else source="$source-auto"; fi
      fi ;;
    *) KIOSK_RUNTIME=web; source="$source-unknown" ;;
  esac
  KIOSK_RUNTIME_SOURCE="$source"
  KIOSK_RUNTIME_REASON="$reason"
}
# The same decision for a caller that only needs the word (Doctor, the cron writer):
# prints `native` or `web` and has no side effects.
kiosk_runtime_effective(){
  ( kiosk_runtime_select; printf '%s\n' "$KIOSK_RUNTIME" )
}

# ---------------------------------------------------------------- hang watchdog (R1b)
# The beacon the native loop touches every 5 s (src/kiosk/alive.rs) — same path, same env.
kiosk_native_alive_file(){
  if [ -n "${DASH_KIOSK_ALIVE_FILE:-}" ]; then printf '%s\n' "$DASH_KIOSK_ALIVE_FILE"; return 0; fi
  if [ -n "${XDG_RUNTIME_DIR:-}" ] && [ -d "${XDG_RUNTIME_DIR:-/nonexistent}" ]; then
    printf '%s/dashgo-kiosk.alive\n' "$XDG_RUNTIME_DIR"; return 0
  fi
  printf '/dev/shm/dashgo-kiosk-%s.alive\n' "$(id -u 2>/dev/null || echo 0)"
}
# The one-letter process state from /proc/<pid>/stat (`T`/`t` = stopped: SIGSTOP or a
# debugger — the kiosk is not painting). Empty when the process is gone.
kiosk_proc_state(){
  [ -r "/proc/$1/stat" ] || return 0
  awk '{ sub(/^.*\) /, ""); print $1 }' "/proc/$1/stat" 2>/dev/null
}
# FX26: one log line per thread of a child about to be killed as hung — state, wait channel and
# utime+stime — so a hang strike says whether the kiosk was spinning (R, CPU climbing) or blocked
# (S/D in a named kernel wait). Two samples 1 s apart separate the two. Read-only /proc reads.
kiosk_hang_snapshot(){  # pid
  local pid="$1" pass t
  for pass in 1 2; do
    for t in /proc/"$pid"/task/*; do
      [ -r "$t/stat" ] || continue
      kiosk_log "WATCHDOG snapshot#$pass tid=${t##*/} $(awk '{ c=$2; sub(/^.*\) /, ""); print "comm=" c, "state=" $1, "cpu=" ($12+$13) }' "$t/stat" 2>/dev/null) wchan=$(cat "$t/wchan" 2>/dev/null || echo ?)"
    done
    [ "$pass" = 1 ] && sleep 1
  done
}
# Beacon age in seconds; a MISSING file is an error (1), not "0 seconds old".
kiosk_alive_age(){
  local m
  [ -f "$1" ] || return 1
  m="$(stat -c %Y "$1" 2>/dev/null || echo 0)"
  [ "$m" -gt 0 ] || return 1
  printf '%s\n' "$(( $(date +%s) - m ))"
}
# One native child's hang watchdog — the R1b replacement for R1's one-shot probe.
# After a grace window: report the state once (presenting), then every 5 s check the beacon.
# Stale (> DASH_KIOSK_HANG_SECONDS) or stopped => log `WATCHDOG: native kiosk hung`,
# leave the pid in $KIOSK_HANG_FLAG for the launcher's strike logic, and SIGKILL the child
# so its `wait` returns. Exits by itself when the child does.
kiosk_native_hang_watch(){  # pid
  local pid="${1:-}" file grace limit poll state age missing=0
  [ -n "$pid" ] || return 0
  file="$(kiosk_native_alive_file)"
  grace="${DASH_KIOSK_WATCHDOG_GRACE_SECONDS:-20}"
  limit="${DASH_KIOSK_HANG_SECONDS:-20}"
  # 5 s: five checks per stale window, ~nothing to run (one stat, one /proc read).
  poll="${DASH_KIOSK_WATCHDOG_POLL_SECONDS:-5}"
  sleep "$grace"
  kill -0 "$pid" 2>/dev/null || return 0
  # R1's status duty, kept: a child that is alive after the grace with a fresh D10 beat is
  # presenting. The beat is a freshness record, never a vote on the runtime.
  if kiosk_native_beat_fresh 180; then kiosk_status presenting "" "$pid"
  else kiosk_status running "no-beat-yet" "$pid"; fi
  while kill -0 "$pid" 2>/dev/null; do
    state="$(kiosk_proc_state "$pid")"
    if age="$(kiosk_alive_age "$file" 2>/dev/null)"; then
      missing=0
      if [ "$age" -gt "$limit" ]; then
        kiosk_log "WATCHDOG: native kiosk hung (pid=$pid beacon age=${age}s > ${limit}s); killing it"
        kiosk_hang_snapshot "$pid"
        printf '%s\n' "$pid" > "${KIOSK_HANG_FLAG:-${CACHE_DIR}/kiosk-native-hang}" 2>/dev/null || true
        kill -9 "$pid" 2>/dev/null || true
        return 0
      fi
    else
      # No beacon yet: one more beat's patience, then it never got going.
      missing=$((missing+1))
      if [ "$missing" -ge 2 ]; then
        kiosk_log "WATCHDOG: native kiosk hung (pid=$pid never wrote its heartbeat after ${grace}s grace); killing it"
        printf '%s\n' "$pid" > "${KIOSK_HANG_FLAG:-${CACHE_DIR}/kiosk-native-hang}" 2>/dev/null || true
        kill -9 "$pid" 2>/dev/null || true
        return 0
      fi
    fi
    case "$state" in
      T|t)
        kiosk_log "WATCHDOG: native kiosk hung (pid=$pid stopped state=$state); killing it"
        printf '%s\n' "$pid" > "${KIOSK_HANG_FLAG:-${CACHE_DIR}/kiosk-native-hang}" 2>/dev/null || true
        kill -9 "$pid" 2>/dev/null || true
        return 0 ;;
    esac
    sleep "$poll"
  done
}
