#!/usr/bin/env bash
# Release-blocking coverage for the 2.0.0 R1/R1b failbacks: the native kiosk must
# never leave a dead, frozen or flashing screen.
#
#   * a wrong-architecture or non-executable kiosk binary is rejected BEFORE any
#     fork (no black frame at all) and reported to Doctor/Control;
#   * ONE strike counter for every failure kind — a start failure, a crash and a
#     watchdog hang kill all record `<epoch> <kind> <sha>` in one file, and the
#     window is 24 h: the first two strikes relaunch native, the THIRD falls back
#     to web and is REMEMBERED for that binary (no flap on the next boot);
#   * strikes older than the window do not count, and a new binary retires them;
#   * the HANG watchdog (beacon missing / beacon stale / SIGSTOPped) kills the
#     frozen child and relaunches it; three hangs fall back as well;
#   * the machine-readable status file reports starting/running/presenting and
#     the fallback reason.
#
# Fake binaries in a temp dir, a fake ready server, no root, no network, no X.
# The beacon lives in the case's own XDG_RUNTIME_DIR, never in the host's.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
export HOME="$TMP/userhome"
mkdir -p "$HOME"
PIDS=""
KIOSK_PID=""
PORT=""

cleanup(){
  if [ -n "$KIOSK_PID" ] && kill -0 "$KIOSK_PID" 2>/dev/null; then
    kill -TERM "$KIOSK_PID" 2>/dev/null || true
    wait "$KIOSK_PID" 2>/dev/null || true
  fi
  for pid in $PIDS; do kill -TERM "$pid" 2>/dev/null || true; done
  for pid in $PIDS; do wait "$pid" 2>/dev/null || true; done
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }

for tool in bash curl pgrep python3 sha256sum; do
  command -v "$tool" >/dev/null 2>&1 || fail "required test tool is missing: $tool"
done

new_case(){
  CASE="$TMP/$1"; FX="$CASE/dashboard"; FB="$CASE/fake-bin"
  mkdir -p "$FX/bin" "$FX/config" "$FX/ui" "$FB"
  cp "$ROOT/kiosk.sh" "$FX/kiosk.sh"
  cp "$ROOT/bin/dashboard-kiosk-lib.sh" "$ROOT/bin/dashboard-resilience-lib.sh" "$FX/bin/"
  cp "$ROOT/ui/time-sync.html" "$ROOT/ui/safe-mode.html" "$FX/ui/"
  cp "$ROOT/VERSION" "$FX/VERSION"
  printf 'window.DASHBOARD_CONFIG = { profile: "balanced" };\n' > "$FX/config/config.local.js"
  local helper
  for helper in gen-calendars.sh update-holidays.sh gen-default-calendars.sh; do
    printf '#!/bin/bash\nexit 0\n' > "$FX/bin/$helper"
  done
  cat > "$FB/surf" <<'FAKE_SURF'
#!/bin/bash
printf '%s\n' "$*" >> "$SURF_RECORD"
trap 'exit 0' INT TERM HUP
while :; do sleep 1; done
FAKE_SURF
  printf '#!/bin/bash\nexit 0\n' > "$FB/wmctrl"
  printf '#!/bin/bash\nexit 0\n' > "$FB/xset"
  printf '#!/bin/bash\nexit 0\n' > "$FB/pkill"
  cat > "$FB/unclutter" <<'FAKE_UNCLUTTER'
#!/bin/bash
case "${1:-}" in --help) echo '--timeout';; esac
exit 0
FAKE_UNCLUTTER
  printf '#!/bin/bash\necho no\n' > "$FB/timedatectl"
  chmod +x "$FX/kiosk.sh" "$FX/bin/"*.sh "$FB"/*
  SURF_RECORD="$CASE/surf-record"; export SURF_RECORD
  NATIVE_RECORD="$CASE/native-record"; export NATIVE_RECORD
  NATIVE_PID_FILE="$CASE/native.pid"; export NATIVE_PID_FILE
  NATIVE_ONCE_FLAG="$CASE/native-once"; export NATIVE_ONCE_FLAG
  : > "$SURF_RECORD"; : > "$NATIVE_RECORD"
  KIOSK_OUT="$CASE/kiosk.out"
  KIOSK_LOG="$FX/logs/kiosk.log"
  STATUS="$FX/cache/kiosk-runtime-status.json"
  MARKER="$FX/cache/kiosk-native-fallback"
  FAILURES="$FX/cache/kiosk-native-failures"
  HANGF="$FX/cache/kiosk-native-hang"
  RUNDIR="$CASE/run"; mkdir -p "$RUNDIR"
  ALIVE="$RUNDIR/dashgo-kiosk.alive"
}

# A 2.0.0+ fixture must carry the release-manifest declaration the Builder
# writes: without it kiosk.sh fails closed to the web runtime (by design). A
# 1.5.x checkout fixture has no declaration and does not need one.
write_installed_manifest(){
  local major
  major="$(head -1 "$FX/VERSION" 2>/dev/null | cut -d. -f1)"
  case "$major" in ''|*[!0-9]*) return 0 ;; esac
  [ "$major" -ge 2 ] || return 0
  # The per-arch name a 2.x release ships is a LINK to the case's own bin/dashgo-kiosk, so the
  # launcher resolves (`resolve_kiosk_native_bin` tries the per-arch name first) and runs exactly
  # the fake each case plants afterwards — a foreign ELF, a non-executable file, a crasher. A
  # standalone `exit 0` stub here outranked every fake and hid them all once VERSION became 2.x.
  ln -sfn dashgo-kiosk "$FX/bin/dashgo-kiosk-linux-amd64"
  printf '{"app":"dash-go","displayName":"Dash-Go","runtime":"go","kioskRuntime":"native","schema":1,"version":"%s","files":[{"path":"VERSION"},{"path":"bin/dashgo-kiosk"},{"path":"bin/dashgo-kiosk-linux-amd64"},{"path":"kiosk-data/themes/basic_palette.json"},{"path":"kiosk-data/visual/styles_1920x1080.json"}]}\n' "$(cat "$FX/VERSION")" > "$FX/manifest.json"
}
fake_native_data(){
  mkdir -p "$FX/kiosk-data/visual" "$FX/kiosk-data/themes"
  printf '{}\n' > "$FX/kiosk-data/visual/styles_1920x1080.json"
  printf '{}\n' > "$FX/kiosk-data/themes/basic_palette.json"
  write_installed_manifest
}

# A healthy native kiosk: writes its boot beat (like the real frame loop does)
# then blocks like the real presenter.
fake_native_blocking(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_NATIVE'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
trap 'exit 0' INT TERM HUP
while :; do sleep 1; done
FAKE_NATIVE
  chmod +x "$FX/bin/dashgo-kiosk"
}

fake_native_broken(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_BROKEN'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
echo 'dashgo-kiosk: error while loading shared libraries' >&2
exit 1
FAKE_BROKEN
  chmod +x "$FX/bin/dashgo-kiosk"
}

# Exits well after the (shortened) probe window: a crash, not a start failure.
fake_native_crasher(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_CRASH'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
sleep 2
exit 3
FAKE_CRASH
  chmod +x "$FX/bin/dashgo-kiosk"
}

# R1b: writes its boot beat, then freezes WITHOUT ever touching the 5 s beacon —
# the signature of a deadlocked loop.
fake_native_hangs(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_HANG'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
printf '%s\n' "$$" > "$NATIVE_PID_FILE"
trap '' INT TERM HUP
while :; do sleep 1; done
FAKE_HANG
  chmod +x "$FX/bin/dashgo-kiosk"
}

# R1b: touches the beacon ONCE, then stops beating while the process stays alive
# (a loop that wedged after startup): the beacon goes stale, the pid does not.
fake_native_stale(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_STALE'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
printf '%s 1\n' "$$" > "$DASH_KIOSK_ALIVE_FILE"
trap '' INT TERM HUP
while :; do sleep 1; done
FAKE_STALE
  chmod +x "$FX/bin/dashgo-kiosk"
}

# R1b: the HEALTHY native loop's beacon contract — one touch per second here (5 s in
# production), pid on disk so the case can SIGSTOP it.
fake_native_beating(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_BEAT'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
printf '%s\n' "$$" > "$NATIVE_PID_FILE"
seq=0
trap '' INT TERM HUP
while :; do
  seq=$((seq+1)); printf '%s %s\n' "$$" "$seq" > "$DASH_KIOSK_ALIVE_FILE"
  sleep 1
done
FAKE_BEAT
  chmod +x "$FX/bin/dashgo-kiosk"
}

# R1b: fails the FIRST time only, then blocks like a healthy kiosk (so a case can
# prove that aged-out / foreign strikes did NOT count).
fake_native_fails_once(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_ONCE'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
if [ ! -f "$NATIVE_ONCE_FLAG" ]; then : > "$NATIVE_ONCE_FLAG"; exit 1; fi
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
printf '%s\n' "$$" > "$NATIVE_PID_FILE"
seq=0
trap '' INT TERM HUP
while :; do
  seq=$((seq+1)); printf '%s %s\n' "$$" "$seq" > "$DASH_KIOSK_ALIVE_FILE"
  sleep 1
done
FAKE_ONCE
  chmod +x "$FX/bin/dashgo-kiosk"
}

# R1b: crashes ONCE (after the probe window), then blocks: one crash strike, no cascade.
fake_native_crashes_once(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_CRASH_ONCE'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
if [ ! -f "$NATIVE_ONCE_FLAG" ]; then : > "$NATIVE_ONCE_FLAG"; sleep 2; exit 3; fi
mkdir -p "$HOME/.cache/dashgo"
printf '{"seq":1,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' > "$HOME/.cache/dashgo/kiosk-beat.json"
printf '%s\n' "$$" > "$NATIVE_PID_FILE"
seq=0
trap '' INT TERM HUP
while :; do
  seq=$((seq+1)); printf '%s %s\n' "$$" "$seq" > "$DASH_KIOSK_ALIVE_FILE"
  sleep 1
done
FAKE_CRASH_ONCE
  chmod +x "$FX/bin/dashgo-kiosk"
}

# A real ELF header for a foreign machine (aarch64) on an x86_64 host (and the
# reverse), so the launcher's e_machine check has something real to read.
fake_native_foreign_elf(){
  fake_native_data
  python3 - "$FX/bin/dashgo-kiosk" "$(uname -m)" <<'PY'
import struct, sys
path, host = sys.argv[1], sys.argv[2]
machine = 62 if host in ("aarch64", "arm64") else 183   # the other one
with open(path, "wb") as f:
    f.write(b"\x7fELF" + bytes([2, 1, 1, 0]) + b"\x00" * 8)
    f.write(struct.pack("<H", 2))          # e_type ET_EXEC
    f.write(struct.pack("<H", machine))    # e_machine: deliberately wrong
    f.write(b"\x00" * 32)
PY
  chmod +x "$FX/bin/dashgo-kiosk"
}

pick_port(){
  PORT="$(python3 - <<'PY_PORT'
import socket
with socket.socket() as s:
    s.bind(('127.0.0.1', 0)); print(s.getsockname()[1])
PY_PORT
)"
}

start_server(){
  pick_port
  cat > "$CASE/ready-server.py" <<'PY_SERVER'
import json, os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
class H(BaseHTTPRequestHandler):
    def log_message(self, *a): pass
    def do_GET(self):
        if self.path.split('?', 1)[0] == '/api/ready':
            b = json.dumps({'goServer': True, 'version': os.environ['DASH_VERSION']}).encode()
            self.send_response(200); self.send_header('Content-Length', str(len(b))); self.end_headers()
            self.wfile.write(b); return
        self.send_response(200); self.end_headers()
ThreadingHTTPServer(('127.0.0.1', int(os.environ['DASH_PORT'])), H).serve_forever()
PY_SERVER
  DASH_PORT="$PORT" DASH_VERSION="$(cat "$FX/VERSION")" python3 "$CASE/ready-server.py" > "$CASE/server.log" 2>&1 &
  PIDS="$PIDS $!"
  local i=0
  until curl -sf --max-time 1 "http://127.0.0.1:$PORT/api/ready" >/dev/null 2>&1; do
    i=$((i+1)); [ "$i" -lt 50 ] || fail "fake local server did not start for $CASE"
    sleep 0.1
  done
}

launch_kiosk(){  # "$@" = extra KEY=VALUE environment
  env PATH="$FB:$PATH" DASHBOARD_PORT="$PORT" XDG_RUNTIME_DIR="$RUNDIR" DASH_KIOSK_ALIVE_FILE="$ALIVE" \
    "$@" "$FX/kiosk.sh" >> "$KIOSK_OUT" 2>&1 &
  KIOSK_PID=$!
}

# The strike file the launcher wrote: one `<epoch> <kind> <sha>` line per failure.
strike_count(){ [ -f "$FAILURES" ] && awk 'NF{n++} END{print n+0}' "$FAILURES" || printf '0\n'; }
strikes_of(){ [ -f "$FAILURES" ] && awk -v k="$1" '$2 == k {n++} END{print n+0}' "$FAILURES" || printf '0\n'; }
# Seed a strike directly, with an explicit age (seconds before now) and binary sha.
seed_strike(){  # age kind sha
  mkdir -p "$FX/cache"
  printf '%s %s %s\n' "$(( $(date +%s) - ${1:-0} ))" "${2:-crash}" "${3:-deadbeef}" >> "$FAILURES"
}

wait_for_grep(){  # file pattern label
  local file="$1" pattern="$2" label="$3" i=0
  while ! grep -Fq -- "$pattern" "$file" 2>/dev/null; do
    i=$((i+1))
    [ "$i" -lt 200 ] || {
      printf 'FAIL: %s never appeared (%s)\n' "$label" "$file" >&2
      printf -- '--- kiosk.out ---\n' >&2; cat "$KIOSK_OUT" >&2 || true
      printf -- '--- status ---\n' >&2; cat "$STATUS" >&2 || true
      printf -- '--- native ---\n' >&2; cat "$NATIVE_RECORD" >&2 || true
      exit 1
    }
    sleep 0.1
  done
}

stop_kiosk(){
  [ -n "$KIOSK_PID" ] || return 0
  kill -TERM "$KIOSK_PID" 2>/dev/null || true
  wait "$KIOSK_PID" 2>/dev/null || true
  KIOSK_PID=""
}

status_has(){ grep -Fq -- "$2" "$STATUS" 2>/dev/null || fail "status file lacks '$2' ($1): $(cat "$STATUS" 2>/dev/null || echo missing)"; }

# 1. Wrong architecture: rejected before any fork, web chosen, reason recorded.
new_case arch-mismatch
fake_native_foreign_elf; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after an arch rejection'
sleep 1
[ ! -s "$NATIVE_RECORD" ] || fail 'a wrong-arch kiosk binary was executed'
grep -Fq 'dashboard runtime=web' "$KIOSK_OUT" || fail 'arch rejection did not select web'
status_has arch-mismatch 'arch-mismatch'
status_has arch-mismatch '"runtime":"web"'
[ ! -f "$MARKER" ] || fail 'an arch rejection is not a launch failure; no fallback marker expected'
stop_kiosk
printf 'PASS: a wrong-arch kiosk binary is rejected before any fork\n'

# 2. Present but not executable: same fail-closed path, different reason.
new_case not-executable
fake_native_blocking; chmod -x "$FX/bin/dashgo-kiosk"; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after a non-executable binary'
sleep 1
[ ! -s "$NATIVE_RECORD" ] || fail 'a non-executable kiosk binary was executed'
status_has not-executable 'not-executable'
stop_kiosk
printf 'PASS: a non-executable kiosk binary fails closed to web\n'

# 3. Start failures follow the R1b 3-strike rule: the FIRST two relaunch native, the
#    THIRD writes the sticky marker and hands the session to web. The NEXT launch of the
#    same binary goes straight to web (no native attempt, no black frame).
new_case remembered-fallback
fake_native_broken; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$KIOSK_LOG" 'strike kind=start rc=1 age=' 'first start-failure strike'
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'native relaunched after strike 1'
wait_for_grep "$KIOSK_LOG" 'strike kind=start' 'a strike line was recorded'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=native-failed' 'fallback announcement after 3 strikes'
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after the third strike'
wait_for_grep "$MARKER" 'reason=start-failed' 'remembered fallback marker'
status_has remembered 'strikes=3/3'
[ "$(strike_count)" = 3 ] || fail "expected exactly 3 strike lines, saw $(strike_count): $(cat "$FAILURES" 2>/dev/null)"
[ "$(strikes_of start)" = 3 ] || fail "expected 3 start strikes, saw $(strikes_of start)"
[ "$(wc -l < "$NATIVE_RECORD" | tr -d ' ')" = 3 ] || fail 'expected exactly 3 native attempts before the fallback'
grep -Fq 'FALLBACK: native kiosk failed to start' "$KIOSK_LOG" || fail "the fallback was not logged in the operator words: $(grep -F FALLBACK "$KIOSK_LOG" | tail -3 | tr '\n' '|')"
stop_kiosk
: > "$SURF_RECORD"; : > "$NATIVE_RECORD"; : > "$KIOSK_OUT"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=default-auto-native-disabled' 'sticky web decision'
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch on the sticky web decision'
sleep 1
[ ! -s "$NATIVE_RECORD" ] || fail 'the remembered fallback re-ran the failing binary (flap)'
grep -Fq 'native-disabled:start-failed' "$KIOSK_LOG" || fail 'the sticky decision did not name its reason'
status_has remembered-native-disabled 'native-disabled'
stop_kiosk
printf 'PASS: three native start failures fall back, and the fallback is remembered\n'

# 4. A new binary (the next successful update) re-enables native AND retires the strikes:
#    the same broken code under a new fingerprint starts again at strike 1/3.
new_case new-binary-retries
fake_native_broken; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$MARKER" 'reason=start-failed' 'fallback marker before the update'
[ "$(strike_count)" = 3 ] || fail 'the pre-update run should have three strikes'
stop_kiosk
fake_native_blocking; : > "$NATIVE_RECORD"; : > "$SURF_RECORD"; : > "$KIOSK_OUT"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_WATCHDOG_GRACE_SECONDS=2
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=native' 'native retried after a new binary'
[ -f "$MARKER" ] && fail 'the stale fallback marker survived a new binary'
grep -Fq 'native retry: remembering-fallback cleared' "$KIOSK_LOG" || fail 'the retry was not logged'
sleep 1
[ "$(strike_count)" = 0 ] || fail "a new binary must retire the old strikes: $(cat "$FAILURES" 2>/dev/null)"
stop_kiosk
# ...and a NEW broken binary is judged on its own merits: strike 1 of 3, native again.
fake_native_broken; : > "$NATIVE_RECORD"; : > "$SURF_RECORD"; : > "$KIOSK_OUT"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$KIOSK_LOG" 'strike kind=start rc=1 age=' 'strike on the new binary'
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'strike 1 of 3 on the new binary'
[ ! -f "$MARKER" ] || fail 'a single strike on a new binary must not fall back'
stop_kiosk
printf 'PASS: a new kiosk binary re-enables the native runtime and resets the strikes\n'

# 5. Crash strikes: exits after the probe window count in the same 24 h file, and the
#    third one falls back with the reason and the count in kiosk.log and the status file.
new_case crash-loop
fake_native_crasher; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_NATIVE_MAX_FAILURES=3 DASH_KIOSK_NATIVE_FAILURE_WINDOW=86400
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=native-failed' 'crash-loop fallback'
wait_for_grep "$MARKER" 'reason=crash rc=3' 'crash-loop remembered'
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after the crash-loop'
grep -Fq 'FALLBACK: native kiosk failed to stay up (crash rc=3 strikes=3/3)' "$KIOSK_LOG" ||
  fail 'the crash-loop fallback was not logged as such: '"$(grep -F FALLBACK "$KIOSK_LOG" | tail -2)"
status_has crash-loop '"reason":"crash rc=3 strikes=3/3"'
[ "$(strikes_of crash)" = 3 ] || fail "expected 3 crash strikes, saw $(strikes_of crash)"
attempts="$(wc -l < "$NATIVE_RECORD" | tr -d ' ')"
[ "$attempts" = 3 ] || fail "expected 3 native attempts in the crash-loop, saw $attempts"
stop_kiosk
printf 'PASS: three native crashes fall back to web with a recorded reason\n'

# 5b. Strikes older than the 24 h window do not count. Two 25 h-old strikes plus one real
#     failure is ONE strike, so the kiosk relaunches native instead of falling back.
new_case aged-strikes
fake_native_fails_once; start_server
fake_sha="$(sha256sum "$FX/bin/dashgo-kiosk" | awk '{print $1}')"
seed_strike 90000 start "$fake_sha"
seed_strike 90000 crash "$fake_sha"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_WATCHDOG_GRACE_SECONDS=2
wait_for_grep "$KIOSK_LOG" 'strike kind=start rc=1 age=' 'the fresh strike'
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'aged strikes ignored'
[ ! -f "$MARKER" ] || fail 'aged-out strikes counted toward the fallback'
[ "$(strike_count)" = 1 ] || fail "the pruned file should hold one strike, saw $(strike_count)"
[ ! -s "$SURF_RECORD" ] || fail 'a 1/3 strike must not launch surf'
stop_kiosk
printf 'PASS: strikes older than the 24 h window are ignored\n'

# 5c. A strike for ANOTHER binary never counts toward this one (a new binary clears the file
#     exactly like the marker).
new_case foreign-strikes
fake_native_fails_once; start_server
seed_strike 30 crash 0000000000000000000000000000000000000000000000000000000000000000
seed_strike 30 crash 1111111111111111111111111111111111111111111111111111111111111111
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_WATCHDOG_GRACE_SECONDS=2
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'foreign strikes ignored'
[ ! -f "$MARKER" ] || fail 'strikes for another binary triggered a fallback'
[ "$(strike_count)" = 1 ] || fail "foreign strikes should be pruned, saw $(strike_count)"
stop_kiosk
printf 'PASS: strikes for another binary are pruned\n'

# 5d. One crash strike and one hang strike share the same counter (2/3 -> still native).
new_case mixed-kinds
fake_native_crashes_once; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'the crash strike'
wait_for_grep "$KIOSK_LOG" 'strike kind=crash' 'crash recorded'
stop_kiosk
fake_native_hangs; : > "$NATIVE_RECORD"; : > "$KIOSK_OUT"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=1 DASH_KIOSK_HANG_SECONDS=1 DASH_KIOSK_WATCHDOG_POLL_SECONDS=1
wait_for_grep "$KIOSK_LOG" 'strike kind=hang' 'hang strike in the same file'
wait_for_grep "$KIOSK_LOG" 'strike kind=hang rc=137 age=' 'the watchdog kill is the hang strike'
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 2/3' 'the two kinds share the counter'
[ ! -f "$MARKER" ] || fail 'two strikes must not fall back'
[ "$(strike_count)" = 2 ] || fail "expected 2 strikes (1 crash + 1 hang), saw $(strike_count)"
stop_kiosk
printf 'PASS: crash and hang strikes share one counter\n'

# 5e. The HANG watchdog: a child that never touches its beacon is killed within
#     DASH_KIOSK_HANG_SECONDS + 5 s, logged, and relaunched as a `hang` strike.
new_case hang-no-beacon
fake_native_hangs; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=1 DASH_KIOSK_HANG_SECONDS=2 DASH_KIOSK_WATCHDOG_POLL_SECONDS=1
started="$(date +%s)"
wait_for_grep "$KIOSK_LOG" 'WATCHDOG: native kiosk hung' 'the watchdog decision'
detected=$(( $(date +%s) - started ))
[ "$detected" -le $(( 2 + 5 + 2 )) ] || fail "the watchdog took ${detected}s (> hang window + 5 s + grace)"
grep -Fq 'never wrote its heartbeat' "$KIOSK_LOG" || fail 'the watchdog did not say why'
wait_for_grep "$KIOSK_LOG" 'native kiosk restart: strike 1/3' 'the hung child was relaunched'
[ "$(strikes_of hang)" = 1 ] || fail "expected one hang strike, saw $(strikes_of hang)"
[ ! -f "$MARKER" ] || fail 'one hang must not fall back'
stop_kiosk
printf 'PASS: a native kiosk that never beats is killed and relaunched (%ss)\n' "$detected"

# 5f. A beacon that goes STALE (loop wedged after startup) is the same hang.
new_case hang-stale-beacon
fake_native_stale; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=1 DASH_KIOSK_HANG_SECONDS=2 DASH_KIOSK_WATCHDOG_POLL_SECONDS=1
wait_for_grep "$KIOSK_LOG" 'WATCHDOG: native kiosk hung' 'the stale-beacon decision'
grep -Fq 'beacon age=' "$KIOSK_LOG" || fail 'the watchdog did not report the beacon age'
wait_for_grep "$KIOSK_LOG" 'strike kind=hang' 'stale beacon recorded as a hang'
stop_kiosk
printf 'PASS: a stale beacon is a hang\n'

# 5g. A SIGSTOPped child (frozen but alive, beacon frozen with it) is a hang: the
#     process STATE is checked, not only the beacon.
new_case hang-signal-stopped
fake_native_beating; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=2 DASH_KIOSK_HANG_SECONDS=30 DASH_KIOSK_WATCHDOG_POLL_SECONDS=1
wait_for_grep "$NATIVE_PID_FILE" '' 'the native child pid'
native_pid="$(cat "$NATIVE_PID_FILE")"
kill -STOP "$native_pid"
wait_for_grep "$KIOSK_LOG" 'stopped state=T' 'the SIGSTOP detection'
grep -Fq 'WATCHDOG: native kiosk hung' "$KIOSK_LOG" || fail 'the stopped child was not called hung'
wait_for_grep "$KIOSK_LOG" 'strike kind=hang' 'stopped child recorded as a hang'
kill -CONT "$native_pid" 2>/dev/null || true
stop_kiosk
printf 'PASS: a SIGSTOPped kiosk is detected and killed\n'

# 5h. Three hangs fall back to web, exactly like three crashes.
new_case three-hangs
fake_native_hangs; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=1 DASH_KIOSK_HANG_SECONDS=1 DASH_KIOSK_WATCHDOG_POLL_SECONDS=1
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=native-failed' 'the third hang falls back'
wait_for_grep "$MARKER" 'reason=hang watchdog' 'the hang fallback is remembered'
[ "$(strikes_of hang)" = 3 ] || fail "expected 3 hang strikes, saw $(strikes_of hang)"
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after three hangs'
status_has three-hangs 'hang watchdog'
stop_kiosk
printf 'PASS: three hangs fall back to web\n'

# 6. Healthy native: the status file reaches "presenting" once the boot beat is
#    on disk, and the lane stays native (the watchdog's post-grace status duty).
new_case presenting
fake_native_blocking; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_NATIVE_PROBE_SECONDS=1 DASH_KIOSK_WATCHDOG_GRACE_SECONDS=1
wait_for_grep "$STATUS" '"state":"presenting"' 'native presenting status'
status_has presenting '"runtime":"native"'
grep -Fq 'run --port' "$NATIVE_RECORD" || fail 'the native kiosk was not launched with run --port'
[ ! -s "$SURF_RECORD" ] || fail 'surf was launched although native is presenting'
stop_kiosk
printf 'PASS: a live native kiosk reports presenting\n'

printf 'PASS: kiosk native failbacks (arch, exec, 3-strike start/crash/hang, 24 h window, sticky, retry, watchdog, status)\n'
