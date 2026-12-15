#!/bin/bash
# Release-blocking integration coverage for the packaged kiosk launcher.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
FIXTURE="$TMP/dashboard"
FAKE_BIN="$TMP/fake-bin"
WEBROOT="$TMP/webroot"
SURF_RECORD="$TMP/surf-launches"
KIOSK_PID=""
SERVER_PID=""

cleanup(){
  if [ -n "$KIOSK_PID" ] && kill -0 "$KIOSK_PID" 2>/dev/null; then
    kill -TERM "$KIOSK_PID" 2>/dev/null || true
    wait "$KIOSK_PID" 2>/dev/null || true
  fi
  if [ -n "$SERVER_PID" ] && kill -0 "$SERVER_PID" 2>/dev/null; then
    kill -TERM "$SERVER_PID" 2>/dev/null || true
    wait "$SERVER_PID" 2>/dev/null || true
  fi
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

for tool in bash curl pgrep python3; do
  command -v "$tool" >/dev/null 2>&1 || {
    echo "FAIL: required test tool is missing: $tool" >&2
    exit 1
  }
done

mkdir -p "$FIXTURE/bin" "$FIXTURE/config" "$FAKE_BIN" "$WEBROOT"
cp "$ROOT/kiosk.sh" "$FIXTURE/kiosk.sh"
cp "$ROOT/bin/dashboard-kiosk-lib.sh" "$FIXTURE/bin/dashboard-kiosk-lib.sh"
cp "$ROOT/bin/dashboard-resilience-lib.sh" "$FIXTURE/bin/dashboard-resilience-lib.sh"
mkdir -p "$FIXTURE/ui"
cp "$ROOT/ui/time-sync.html" "$ROOT/ui/safe-mode.html" "$FIXTURE/ui/"
cp "$ROOT/VERSION" "$FIXTURE/VERSION"
printf 'window.DASHBOARD_CONFIG = { profile: "balanced" };\n' > "$FIXTURE/config/config.local.js"

for helper in gen-calendars.sh update-holidays.sh gen-default-calendars.sh; do
  printf '#!/bin/bash\nexit 0\n' > "$FIXTURE/bin/$helper"
done

cat > "$FAKE_BIN/surf" <<'FAKE_SURF'
#!/bin/bash
printf '%s %s\n' "$$" "$*" >> "$SURF_RECORD"
trap 'exit 0' INT TERM HUP
while :; do sleep 1; done
FAKE_SURF

cat > "$FAKE_BIN/wmctrl" <<'FAKE_WMCTRL'
#!/bin/bash
exit 0
FAKE_WMCTRL

cat > "$FAKE_BIN/xset" <<'FAKE_XSET'
#!/bin/bash
exit 0
FAKE_XSET

cat > "$FAKE_BIN/pkill" <<'FAKE_PKILL'
#!/bin/bash
# Keep the integration test isolated from the validation host's X session.
exit 0
FAKE_PKILL

cat > "$FAKE_BIN/unclutter" <<'FAKE_UNCLUTTER'
#!/bin/bash
case "${1:-}" in --help) echo '--timeout';; esac
exit 0
FAKE_UNCLUTTER

chmod +x "$FIXTURE/kiosk.sh" "$FIXTURE/bin/"*.sh "$FAKE_BIN/"*
printf '<!doctype html><title>Dash-Go launcher smoke</title>\n' > "$WEBROOT/index.html"

PORT="$(python3 - <<'PY_PORT'
import socket
with socket.socket() as sock:
    sock.bind(('127.0.0.1', 0))
    print(sock.getsockname()[1])
PY_PORT
)"
cat > "$TMP/ready-server.py" <<'PY_READY_SERVER'
import json, os
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args): pass
    def do_GET(self):
        if self.path.split('?', 1)[0] == '/api/ready':
            body=json.dumps({'goServer': True, 'version': os.environ['DASH_VERSION']}).encode()
            self.send_response(200); self.send_header('Content-Type','application/json'); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body); return
        body=b'<!doctype html><title>Dash-Go launcher smoke</title>\n'
        self.send_response(200); self.send_header('Content-Type','text/html'); self.send_header('Content-Length',str(len(body))); self.end_headers(); self.wfile.write(body)
ThreadingHTTPServer(('127.0.0.1', int(os.environ['DASH_PORT'])), Handler).serve_forever()
PY_READY_SERVER
DASH_PORT="$PORT" DASH_VERSION="$(cat "$FIXTURE/VERSION")" python3 "$TMP/ready-server.py" > "$TMP/server.log" 2>&1 &
SERVER_PID=$!

i=0
until curl -sf --max-time 1 "http://127.0.0.1:$PORT/api/ready" >/dev/null 2>&1; do
  i=$((i+1))
  [ "$i" -lt 50 ] || { echo 'FAIL: fake local server did not start' >&2; exit 1; }
  sleep 0.1
done

PATH="$FAKE_BIN:$PATH" SURF_RECORD="$SURF_RECORD" DASHBOARD_PORT="$PORT" DASH_KIOSK_SKIP_TIME_GATE=1 \
  "$FIXTURE/kiosk.sh" > "$TMP/kiosk.stdout" 2>&1 &
KIOSK_PID=$!

i=0
while [ ! -s "$SURF_RECORD" ]; do
  if ! kill -0 "$KIOSK_PID" 2>/dev/null; then
    echo 'FAIL: packaged kiosk.sh exited before launching fake Surf' >&2
    cat "$TMP/kiosk.stdout" >&2 || true
    exit 1
  fi
  i=$((i+1))
  [ "$i" -lt 100 ] || {
    echo 'FAIL: packaged kiosk.sh did not launch fake Surf' >&2
    cat "$TMP/kiosk.stdout" >&2 || true
    exit 1
  }
  sleep 0.1
done

lock_pid="$(cat "$FIXTURE/cache/kiosk.lock/pid" 2>/dev/null || true)"
[ "$lock_pid" = "$KIOSK_PID" ] || {
  echo "FAIL: kiosk lock owner is '$lock_pid', expected '$KIOSK_PID'" >&2
  exit 1
}

sleep 1
launches="$(wc -l < "$SURF_RECORD" | tr -d ' ')"
[ "$launches" = 1 ] || {
  echo "FAIL: expected one fake Surf launch, observed $launches" >&2
  exit 1
}
if ! grep -Fq "http://127.0.0.1:$PORT/" "$SURF_RECORD"; then
  echo 'FAIL: kiosk did not launch Surf through explicit IPv4 loopback' >&2
  cat "$SURF_RECORD" >&2 || true
  exit 1
fi
if grep -q 'duplicate launcher will exit' "$TMP/kiosk.stdout"; then
  echo 'FAIL: launcher rejected its own PID as a duplicate' >&2
  exit 1
fi

kill -TERM "$KIOSK_PID"
wait "$KIOSK_PID" 2>/dev/null || true
KIOSK_PID=""
[ ! -d "$FIXTURE/cache/kiosk.lock" ] || {
  echo 'FAIL: kiosk lock remained after launcher shutdown' >&2
  exit 1
}

echo 'PASS: packaged kiosk.sh acquired one lock and launched one fake Surf process'

# The packaged launcher ships `bin/dashgo-kiosk` as a selector that execs the
# per-arch binary, so a live native kiosk is named `dashgo-kiosk-linux-<arch>`
# with comm truncated to "dashgo-kiosk-li". The shared helper (used by Doctor's
# runtime check and the post-update verifier) must find that process; an
# exact-name match would report a running kiosk as absent.
cp /bin/sh "$FIXTURE/bin/dashgo-kiosk-linux-amd64"
chmod +x "$FIXTURE/bin/dashgo-kiosk-linux-amd64"
"$FIXTURE/bin/dashgo-kiosk-linux-amd64" -c 'sleep 60' >/dev/null 2>&1 &
native_pid=$!
sleep 0.5
[ "$(cat "/proc/$native_pid/comm" 2>/dev/null)" = "dashgo-kiosk-li" ] || {
  echo 'FAIL: fixture is not named like the shipped selector' >&2
  kill "$native_pid" 2>/dev/null; exit 1; }
found="$(DASH="$FIXTURE" BIN_DIR="$FIXTURE/bin" CACHE_DIR="$FIXTURE/cache" \
  bash -c '. "$1/bin/dashboard-kiosk-lib.sh"; kiosk_native_pids "" "$1"' _ "$FIXTURE" | tr '\n' ' ')"
kill "$native_pid" 2>/dev/null || true
wait "$native_pid" 2>/dev/null || true
[ "$found" = "$native_pid " ] || {
  echo "FAIL: kiosk_native_pids did not find the selector-launched kiosk (found '$found', want '$native_pid')" >&2
  exit 1; }
if DASH="$FIXTURE" BIN_DIR="$FIXTURE/bin" CACHE_DIR="$FIXTURE/cache" \
  bash -c '. "$1/bin/dashboard-kiosk-lib.sh"; kiosk_native_running "" "$1"' _ "$FIXTURE"; then
  echo 'FAIL: kiosk_native_running reported a kiosk after it exited' >&2
  exit 1
fi
echo 'PASS: kiosk_native_pids/running find a selector-launched native kiosk and clear when it exits'

# ------------------------------------------------- release arch naming (2.0.0)
# A release ships `bin/dashgo-kiosk-linux-<goarch>` (RELEASING.md, "Native kiosk payload"),
# and the installer's manifest check + quarantine accept only that spelling, so the
# launcher must not look for a `uname -m` name. `uname -m` maps as below; the pre-2.0.0
# `dashgo-kiosk-<uname -m>` name stays readable as a fallback only.
REAL_UNAME="$(command -v uname)"
make_uname(){  # machine -> PATH directory whose `uname -m` prints machine
  local machine="$1" dir="$TMP/uname-$1"
  mkdir -p "$dir"
  {
    printf '#!/bin/sh\n'
    printf 'case "${1:-}" in\n  -m) printf "%%s\\n" "%s" ;;\n  *) exec "%s" "$@" ;;\nesac\n' "$machine" "$REAL_UNAME"
  } > "$dir/uname"
  chmod +x "$dir/uname"
  printf '%s\n' "$dir"
}
for pair in x86_64:amd64 amd64:amd64 aarch64:arm64 arm64:arm64 armv7l:armv7 armv8l:armv7 armv6l:armv6 i386:386 i486:386 i586:386 i686:386; do
  machine="${pair%%:*}"; want="${pair#*:}"
  machine_bin="$(make_uname "$machine")"
  got="$(PATH="$machine_bin:$PATH" bash -c '. "$1/bin/dashboard-kiosk-lib.sh"; kiosk_release_arch' _ "$ROOT")"
  [ "$got" = "$want" ] || {
    echo "FAIL: uname -m $machine resolves to kiosk asset arch '$got', want '$want'" >&2; exit 1; }
done

RESOLVE="$TMP/resolve"
mkdir -p "$RESOLVE/bin"
printf '#!/bin/sh\nexit 0\n' > "$RESOLVE/bin/dashgo-kiosk-linux-amd64"
chmod +x "$RESOLVE/bin/dashgo-kiosk-linux-amd64"
resolve_in(){  # PATH dir -> KIOSK_NATIVE_PATH (empty when nothing resolves)
  PATH="$1:$PATH" DASH="$RESOLVE" BIN_DIR="$RESOLVE/bin" CACHE_DIR="$RESOLVE/cache" \
    bash -c '. "$1/bin/dashboard-kiosk-lib.sh"; resolve_kiosk_native_bin && printf "%s" "$KIOSK_NATIVE_PATH"' _ "$ROOT"
}
amd64_bin="$(make_uname x86_64)"
# The release asset alone (no selector): the launcher must find it by its shipped name.
resolved="$(resolve_in "$amd64_bin")"
[ "$resolved" = "$RESOLVE/bin/dashgo-kiosk-linux-amd64" ] || {
  echo "FAIL: the launcher does not resolve the shipped per-arch name (got '$resolved')" >&2; exit 1; }
# A device still on a pre-2.0.0 kit keeps working through the legacy name.
mv "$RESOLVE/bin/dashgo-kiosk-linux-amd64" "$RESOLVE/bin/dashgo-kiosk-x86_64"
resolved="$(resolve_in "$amd64_bin")"
[ "$resolved" = "$RESOLVE/bin/dashgo-kiosk-x86_64" ] || {
  echo "FAIL: the legacy dashgo-kiosk-<uname -m> name is no longer resolved (got '$resolved')" >&2; exit 1; }
# With both present the release name wins: that is the file the manifest authenticated.
cp "$RESOLVE/bin/dashgo-kiosk-x86_64" "$RESOLVE/bin/dashgo-kiosk-linux-amd64"
resolved="$(resolve_in "$amd64_bin")"
[ "$resolved" = "$RESOLVE/bin/dashgo-kiosk-linux-amd64" ] || {
  echo "FAIL: the release arch name must win over the legacy name (got '$resolved')" >&2; exit 1; }
echo 'PASS: launcher and release assets agree on one per-arch kiosk name (legacy name still readable)'

# ------------------------------------------------ Control recycle on the native runtime
# Dashboard Control's "Restart browser" posts /api/browser/restart. On a native device
# `pkill -x surf` matches nothing, so the action has to recycle whatever the display is
# actually running: the Go server reads the presenter from /proc (exe name + `run` argv,
# never the truncated `comm`) and sends SIGTERM (app/cmd/dashboard-control-server/
# browser_restart.go). The launcher must then treat that signal as an ordinary exit —
# relaunching the presenter itself and spending NO strike — or one button press would
# march the display toward the web fallback. Source contract first, live proof second.
SERVER_DIR="$ROOT/cmd/dashboard-control-server"
grep -Fq 'restartDisplay()' "$SERVER_DIR/http_routes_post.go" || {
  echo 'FAIL: /api/browser/restart does not recycle the live display runtime' >&2; exit 1; }
if grep -Fq 'runCmd("pkill", "-x", "surf")' "$SERVER_DIR/http_routes_post.go"; then
  echo 'FAIL: /api/browser/restart still recycles only Surf, which a native device never runs' >&2
  exit 1
fi
grep -Fq 'dashgo-kiosk-linux-' "$SERVER_DIR/browser_restart.go" || {
  echo 'FAIL: the browser recycle does not recognise the shipped per-arch kiosk name' >&2; exit 1; }
grep -Fq 'SIGTERM' "$SERVER_DIR/browser_restart_unix.go" || {
  echo 'FAIL: the browser recycle does not use the launcher-clean SIGTERM' >&2; exit 1; }

NATIVE="$TMP/native"
mkdir -p "$NATIVE/bin" "$NATIVE/config" "$NATIVE/ui" "$NATIVE/kiosk-data/themes" "$NATIVE/kiosk-data/visual"
cp "$ROOT/kiosk.sh" "$NATIVE/kiosk.sh"
cp "$ROOT/bin/dashboard-kiosk-lib.sh" "$ROOT/bin/dashboard-resilience-lib.sh" "$NATIVE/bin/"
cp "$ROOT/ui/time-sync.html" "$ROOT/ui/safe-mode.html" "$NATIVE/ui/"
cp "$ROOT/VERSION" "$NATIVE/VERSION"
printf 'window.DASHBOARD_CONFIG = { profile: "balanced", kioskRuntime: "native" };\n' > "$NATIVE/config/config.local.js"
for helper in gen-calendars.sh update-holidays.sh gen-default-calendars.sh; do
  printf '#!/bin/bash\nexit 0\n' > "$NATIVE/bin/$helper"
done
# The release shape: the selector plus the per-arch binary it execs.
cat > "$NATIVE/bin/dashgo-kiosk" <<'FAKE_SELECTOR'
#!/bin/sh
exec "$(dirname "$0")/dashgo-kiosk-linux-amd64" "$@"
FAKE_SELECTOR
cat > "$NATIVE/bin/dashgo-kiosk-linux-amd64" <<'FAKE_PRESENTER'
#!/bin/bash
trap 'exit 0' TERM INT
while :; do sleep 0.2; done
FAKE_PRESENTER
chmod +x "$NATIVE/bin/"*.sh "$NATIVE/bin/dashgo-kiosk" "$NATIVE/bin/dashgo-kiosk-linux-amd64" "$NATIVE/kiosk.sh"
printf '{}\n' > "$NATIVE/kiosk-data/themes/basic_palette.json"
printf '{}\n' > "$NATIVE/kiosk-data/visual/styles_1920x1080.json"
cat > "$NATIVE/manifest.json" <<'MANIFEST'
{"version":"2.0.0","runtime":"go","kioskRuntime":"native","files":[
 {"path":"bin/dashgo-kiosk","sha256":"00","size":1},
 {"path":"bin/dashgo-kiosk-linux-amd64","sha256":"00","size":1},
 {"path":"kiosk-data/themes/basic_palette.json","sha256":"00","size":1},
 {"path":"kiosk-data/visual/styles_1920x1080.json","sha256":"00","size":1}]}
MANIFEST
status_pid(){ sed -n 's/.*"pid":"\([0-9]*\)".*/\1/p' "$NATIVE/cache/kiosk-runtime-status.json" 2>/dev/null | head -1; }
surf_before="$(wc -l < "$SURF_RECORD" | tr -d ' ')"
# A 600 s watchdog grace keeps the hang watchdog out of a test that never writes the
# 5 s frame beacon, so the only exit this section produces is the recycle it sends.
PATH="$FAKE_BIN:$PATH" DASHBOARD_PORT="$PORT" DASH_KIOSK_SKIP_TIME_GATE=1 \
  DASH_KIOSK_WATCHDOG_GRACE_SECONDS=600 DASH_KIOSK_HANG_SECONDS=600 \
  "$NATIVE/kiosk.sh" > "$TMP/native.stdout" 2>&1 &
NATIVE_LAUNCHER_PID=$!
native_pid=""
i=0
while [ "$i" -lt 150 ]; do
  native_pid="$(status_pid)"
  if [ -n "$native_pid" ] && kill -0 "$native_pid" 2>/dev/null && kill -0 "$NATIVE_LAUNCHER_PID" 2>/dev/null; then break; fi
  native_pid=""; i=$((i+1)); sleep 0.1
done
[ -n "$native_pid" ] || {
  echo 'FAIL: the launcher never started the native kiosk' >&2
  cat "$TMP/native.stdout" >&2 || true; exit 1; }
grep -Fq '"runtime":"native"' "$NATIVE/cache/kiosk-runtime-status.json" || {
  echo 'FAIL: the launcher did not record the native runtime for this device' >&2; exit 1; }
[ "$(wc -l < "$SURF_RECORD" | tr -d ' ')" = "$surf_before" ] || {
  echo 'FAIL: a native device launched Surf' >&2; exit 1; }

kill -TERM "$native_pid" 2>/dev/null || true
replacement=""
i=0
while [ "$i" -lt 200 ]; do
  replacement="$(status_pid)"
  if [ -n "$replacement" ] && [ "$replacement" != "$native_pid" ] && kill -0 "$replacement" 2>/dev/null; then break; fi
  replacement=""; i=$((i+1)); sleep 0.1
done
[ -n "$replacement" ] || {
  echo 'FAIL: the launcher did not relaunch the native kiosk after the recycle' >&2
  tail -20 "$NATIVE/logs/kiosk.log" >&2 2>/dev/null || true
  cat "$TMP/native.stdout" >&2 || true; exit 1; }
[ ! -s "$NATIVE/cache/kiosk-native-failures" ] || {
  echo 'FAIL: a requested restart was recorded as a native kiosk strike' >&2
  cat "$NATIVE/cache/kiosk-native-failures" >&2; exit 1; }
[ ! -e "$NATIVE/cache/kiosk-native-fallback" ] || {
  echo 'FAIL: a requested restart pushed the display toward the web fallback' >&2; exit 1; }
grep -Fq '"runtime":"native"' "$NATIVE/cache/kiosk-runtime-status.json" || {
  echo 'FAIL: the recycle moved the device off the native runtime' >&2; exit 1; }
kill -0 "$NATIVE_LAUNCHER_PID" 2>/dev/null || {
  echo 'FAIL: the recycle killed the kiosk launcher instead of the presenter' >&2; exit 1; }
[ "$(wc -l < "$SURF_RECORD" | tr -d ' ')" = "$surf_before" ] || {
  echo 'FAIL: the recycle fell back to Surf on a native device' >&2; exit 1; }
kill -TERM "$NATIVE_LAUNCHER_PID" 2>/dev/null || true
wait "$NATIVE_LAUNCHER_PID" 2>/dev/null || true
kill -TERM "$replacement" 2>/dev/null || true
echo 'PASS: a Control restart recycles the native kiosk through the launcher with no strike and no Surf fallback'
