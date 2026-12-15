#!/usr/bin/env bash
# Release-blocking coverage for the 2.0.0 dual-runtime kiosk launcher: the
# native dashgo-kiosk binary when it is present (and enabled), the existing
# surf/WebKit path otherwise, exactly one surf fallback when a native start
# fails, and the --scene-name splash/safe-mode argument construction that
# replaces the ui/time-sync.html and ui/safe-mode.html browser pages.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
export HOME="$TMP/home"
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

for tool in bash curl pgrep python3; do
  command -v "$tool" >/dev/null 2>&1 || fail "required test tool is missing: $tool"
done

# new_case NAME — build an isolated dashboard payload (kiosk.sh + libs + the two
# status pages) plus a fake PATH, exactly like kiosk-launcher-smoke.sh.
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
  # The device clock is untrusted in the splash case only; everything else skips
  # the time gate, so keep NTP reporting "no" to stay deterministic.
  printf '#!/bin/bash\necho no\n' > "$FB/timedatectl"
  chmod +x "$FX/kiosk.sh" "$FX/bin/"*.sh "$FB"/*
  SURF_RECORD="$CASE/surf-record"; export SURF_RECORD
  NATIVE_RECORD="$CASE/native-record"; export NATIVE_RECORD
  : > "$SURF_RECORD"; : > "$NATIVE_RECORD"
  KIOSK_OUT="$CASE/kiosk.out"
  KIOSK_LOG="$FX/logs/kiosk.log"
}

# The runtime data a real install ships beside the binary (style tables + theme
# palette); kiosk.sh only counts native as present when both exist.
# A 2.0.0+ fixture must carry the release-manifest declaration the Builder
# writes: without it kiosk.sh fails closed to the web runtime (by design). A
# 1.5.x checkout fixture has no declaration and does not need one.
write_installed_manifest(){
  local major
  major="$(head -1 "$FX/VERSION" 2>/dev/null | cut -d. -f1)"
  case "$major" in ''|*[!0-9]*) return 0 ;; esac
  [ "$major" -ge 2 ] || return 0
  printf '#!/bin/sh\nexit 0\n' > "$FX/bin/dashgo-kiosk-linux-amd64"
  chmod +x "$FX/bin/dashgo-kiosk-linux-amd64"
  printf '{"app":"dash-go","displayName":"Dash-Go","runtime":"go","kioskRuntime":"native","schema":1,"version":"%s","files":[{"path":"VERSION"},{"path":"bin/dashgo-kiosk"},{"path":"bin/dashgo-kiosk-linux-amd64"},{"path":"kiosk-data/themes/basic_palette.json"},{"path":"kiosk-data/visual/styles_1920x1080.json"}]}\n' "$(cat "$FX/VERSION")" > "$FX/manifest.json"
}
fake_native_data(){
  mkdir -p "$FX/kiosk-data/visual" "$FX/kiosk-data/themes"
  printf '{}\n' > "$FX/kiosk-data/visual/styles_1920x1080.json"
  printf '{}\n' > "$FX/kiosk-data/themes/basic_palette.json"
  write_installed_manifest
}

# A healthy native kiosk: records its argv, then blocks like the real presenter.
fake_native_blocking(){
  fake_native_data
  cat > "$FX/bin/dashgo-kiosk" <<'FAKE_NATIVE'
#!/bin/bash
printf '%s\n' "$*" >> "$NATIVE_RECORD"
trap 'exit 0' INT TERM HUP
while :; do sleep 1; done
FAKE_NATIVE
  chmod +x "$FX/bin/dashgo-kiosk"
}

# A native binary that cannot start (missing dep / wrong build): non-zero at once.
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
  env PATH="$FB:$PATH" DASHBOARD_PORT="$PORT" "$@" "$FX/kiosk.sh" > "$KIOSK_OUT" 2>&1 &
  KIOSK_PID=$!
}

wait_for_grep(){  # file pattern label
  local file="$1" pattern="$2" label="$3" i=0
  while ! grep -Fq -- "$pattern" "$file" 2>/dev/null; do
    i=$((i+1))
    [ "$i" -lt 200 ] || {
      printf 'FAIL: %s never appeared (%s)\n' "$label" "$file" >&2
      printf -- '--- kiosk.out ---\n' >&2; cat "$KIOSK_OUT" >&2 || true
      printf -- '--- native ---\n' >&2; cat "$NATIVE_RECORD" >&2 || true
      printf -- '--- surf ---\n' >&2; cat "$SURF_RECORD" >&2 || true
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

# 1. Native binary present, nothing configured -> native (auto default), and the
#    dashboard launch is `run --port N` with no surf process anywhere.
new_case native-auto
fake_native_blocking; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$NATIVE_RECORD" "run --port $PORT" 'native dashboard launch'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=native' 'native runtime announcement'
sleep 1
[ ! -s "$SURF_RECORD" ] || fail 'surf was launched even though the native runtime was selected'
grep -Fq 'dashboard runtime=native source=default' "$KIOSK_LOG" ||
  fail 'kiosk.log did not record runtime=native with its selection source'
grep -Fq 'DASHGO_KIOSK_FONTS' "$KIOSK_OUT" && fail 'unexpected dump of native font env on stdout'
stop_kiosk
printf 'PASS: native runtime selected when the binary is present\n'

# 2. CONFIG key kioskRuntime:"web" disables native even though the binary exists.
new_case config-web
fake_native_blocking; start_server
printf 'window.DASHBOARD_CONFIG = { profile: "balanced", kioskRuntime: "web" };\n' > "$FX/config/config.local.js"
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'web dashboard launch via config key'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web' 'web runtime announcement'
[ ! -s "$NATIVE_RECORD" ] || fail 'native binary ran although kioskRuntime:"web" was configured'
grep -Fq 'dashboard runtime=web source=config' "$KIOSK_LOG" ||
  fail 'kiosk.log did not attribute the web choice to the config key'
stop_kiosk
printf 'PASS: CONFIG kioskRuntime:"web" keeps the surf path\n'

# 3. Environment override beats the config key (here: force web over the default).
new_case env-web
fake_native_blocking; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1 DASH_KIOSK_RUNTIME=web
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'web dashboard launch via env override'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=env' 'env override announcement'
[ ! -s "$NATIVE_RECORD" ] || fail 'native binary ran although DASH_KIOSK_RUNTIME=web was set'
stop_kiosk
printf 'PASS: DASH_KIOSK_RUNTIME=web forces the surf path\n'

# 4. No native binary at all -> web, with no native attempt.
new_case no-binary
start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'web dashboard launch without a native binary'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=default' 'web runtime announcement'
[ ! -s "$NATIVE_RECORD" ] || fail 'native record was written with no binary installed'
stop_kiosk
printf 'PASS: web runtime selected when the native binary is absent\n'

# 4b. Binary present but its runtime data (style tables / theme palette) missing ->
#     web, no native attempt: an install that forgot kiosk-data must not paint an
#     empty black frame (found on the first the dev device dev install, 2026-11-26).
new_case binary-without-data
fake_native_blocking; rm -rf "$FX/kiosk-data"; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'web dashboard launch without native runtime data'
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=default' 'web runtime announcement without data'
[ ! -s "$NATIVE_RECORD" ] || fail 'native binary ran although its runtime data is missing'
stop_kiosk
printf 'PASS: web runtime selected when native runtime data is missing\n'

# 5. Native binary present but cannot start -> R1b's 3-strike rule: three native
#    attempts (one strike each), then exactly one surf launch, logged loudly.
new_case native-fallback
fake_native_broken; start_server
launch_kiosk DASH_KIOSK_SKIP_TIME_GATE=1
wait_for_grep "$KIOSK_OUT" 'dashboard runtime=web source=native-failed' 'fallback announcement'
wait_for_grep "$SURF_RECORD" "http://127.0.0.1:$PORT/" 'surf launch after the native failure'
sleep 2
grep -Fq 'FALLBACK: native kiosk failed to start' "$KIOSK_LOG" ||
  fail 'kiosk.log did not record the native start failure loudly'
native_attempts="$(wc -l < "$NATIVE_RECORD" | tr -d ' ')"
[ "$native_attempts" = 3 ] || fail "expected the 3-strike rule (3 native attempts), saw $native_attempts"
surf_launches="$(wc -l < "$SURF_RECORD" | tr -d ' ')"
[ "$surf_launches" = 1 ] || fail "expected exactly one surf launch, saw $surf_launches"
stop_kiosk
printf 'PASS: three native start failures fall back to exactly one surf launch\n'

# 6. Splash and safe-mode go through --scene-name with the same values the HTML
#    path used: splash at boot with an untrusted clock, then the safe-mode page
#    (reason + remaining cooldown + version + host) while the service is missing.
new_case status-scenes
fake_native_blocking
pick_port   # nothing listens here: the service is missing on purpose
touch -d @1000 "$FX/VERSION"   # untrusted clock: floor epoch stays 0
launch_kiosk DASH_TIME_SYNC_WAIT_SECONDS=2 DASH_SERVER_START_WAIT_SECONDS=2 DASH_SAFE_MODE_COOLDOWN=3
wait_for_grep "$NATIVE_RECORD" '--scene-name splash' 'native boot splash'
wait_for_grep "$NATIVE_RECORD" '--scene-name safe-mode' 'native safe-mode page'
sleep 0.5
grep -Fq -- '--scene-name splash' "$NATIVE_RECORD" ||
  fail 'the boot splash did not use --scene-name splash'
splash_line="$(grep -F -- '--scene-name splash' "$NATIVE_RECORD" | head -1)"
safe_line="$(grep -F -- '--scene-name safe-mode' "$NATIVE_RECORD" | head -1)"
case "$splash_line" in
  *--scene\ *|*file://*) fail "boot splash still used a file/scene argument: $splash_line" ;;
esac
grep -Fq -- '--reason The local dashboard service did not answer' <<<"$safe_line" ||
  fail "safe-mode page lost the existing reason text: $safe_line"
grep -Fq -- "--version $(cat "$FX/VERSION")" <<<"$safe_line" ||
  fail "safe-mode page lost the dashboard version: $safe_line"
grep -Fq -- "--host $(hostname)" <<<"$safe_line" ||
  fail "safe-mode page lost the hostname: $safe_line"
retry_in="$(printf '%s\n' "$safe_line" | sed -nE 's/.*--retry-in ([0-9]+).*/\1/p')"
[ -n "$retry_in" ] || fail "safe-mode page did not pass --retry-in: $safe_line"
[ "$retry_in" -ge 1 ] && [ "$retry_in" -le 3 ] ||
  fail "safe-mode --retry-in '$retry_in' is not the remaining cooldown (1..3s)"
stop_kiosk
printf 'PASS: splash and safe-mode use --scene-name with the existing reason/retry/version/host values\n'

printf 'PASS: kiosk dual-runtime selection, web fallback, and native status pages\n'
