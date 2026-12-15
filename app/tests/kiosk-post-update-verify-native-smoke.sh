#!/usr/bin/env bash
# Release-blocking coverage for the bounded post-update verifier with the 2.0.0
# native kiosk (R1):
#
#   * a live, presenting dashgo-kiosk passes and the rollback snapshot is dropped;
#   * a native display that is absent (process gone) fails the check and asks for
#     the retained rollback snapshot;
#   * a native kiosk that is running but painting an EMPTY frame (`SCENE source=
#     empty frame`, the black-screen signature) also fails;
#   * a native failure that fell back to the web runtime PASSES, and the recorded
#     detail says why — a working display is never rolled back.
#
# fakes only: a temp $DASH, a fake control-server CLI, fake curl/systemctl/pgrep,
# no root, no network, no X, no real service.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
PIDS=""
cleanup(){
  for pid in $PIDS; do kill -TERM "$pid" 2>/dev/null || true; done
  for pid in $PIDS; do wait "$pid" 2>/dev/null || true; done
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }
for tool in bash python3 grep; do command -v "$tool" >/dev/null 2>&1 || fail "missing $tool"; done

# The 2.0.0 release manifest the staged Builder writes: `runtime` stays "go" for
# the Go server and `kioskRuntime` declares the native display runtime, naming
# the selector, the per-architecture binary and the runtime tables. The post-
# update verifier refuses to pass a 2.x update whose manifest does not prove
# that (fail closed), so every passing case needs this fixture.
native_manifest(){
  mkdir -p "$FX/bin" "$FX/kiosk-data/themes" "$FX/kiosk-data/visual"
  printf '#!/bin/sh\nexec "$(dirname "$0")/dashgo-kiosk-linux-amd64" "$@"\n' > "$FX/bin/dashgo-kiosk"
  chmod +x "$FX/bin/dashgo-kiosk"
  printf 'not-a-real-elf\n' > "$FX/bin/dashgo-kiosk-linux-amd64"
  printf '{}\n' > "$FX/kiosk-data/themes/basic_palette.json"
  printf '{}\n' > "$FX/kiosk-data/visual/styles_1920x1080.json"
  cat > "$FX/manifest.json" <<'JSON'
{"app":"dash-go","displayName":"Dash-Go","runtime":"go","kioskRuntime":"native","schema":1,"version":"2.0.0","files":[
{"path":"VERSION","sha256":"00","size":6},
{"path":"bin/dashgo-kiosk","sha256":"00","size":1},
{"path":"bin/dashgo-kiosk-linux-amd64","sha256":"00","size":1},
{"path":"kiosk-data/themes/basic_palette.json","sha256":"00","size":3},
{"path":"kiosk-data/visual/styles_1920x1080.json","sha256":"00","size":3}
]}
JSON
}

# new_case NAME — a dashboard tree plus a fake PATH.
new_case(){
  CASE="$TMP/$1"; FX="$CASE/userhome/dashboard"; FB="$CASE/fake-bin"
  mkdir -p "$FX/bin" "$FX/cache" "$FX/logs" "$FB" "$CASE/userhome"
  printf '2.0.0\n' > "$FX/VERSION"
  native_manifest
  cp "$ROOT/bin/dashboard-post-update-verify.sh" "$FX/bin/"
  chmod +x "$FX/bin/dashboard-post-update-verify.sh"
  cat > "$FX/bin/dashboard-control-server" <<'FAKE_CLI'
#!/bin/bash
# --json-get FILE FIELD | --update-job --file FILE [args...]
if [ "${1:-}" = "--json-get" ]; then
  python3 - "$2" "$3" <<'PY'
import json, sys
try:
    v = json.load(open(sys.argv[1], encoding='utf-8'))
except Exception:
    raise SystemExit(1)
cur = v
for part in sys.argv[2].split('.'):
    if not isinstance(cur, dict) or part not in cur:
        raise SystemExit(1)
    cur = cur[part]
print(cur if not isinstance(cur, bool) else ('true' if cur else 'false'))
PY
  exit $?
fi
if [ "${1:-}" = "--update-job" ]; then
  shift
  file=""; state=""; detail=""
  while [ $# -gt 0 ]; do
    case "$1" in
      --file) file="$2"; shift 2 ;;
      --state) state="$2"; shift 2 ;;
      --detail) detail="$2"; shift 2 ;;
      *) shift ;;
    esac
  done
  printf 'state=%s\ndetail=%s\n' "$state" "$detail" >> "$RECORD"
  exit 0
fi
exit 0
FAKE_CLI
  chmod +x "$FX/bin/dashboard-control-server"
  # curl: the ready/health endpoints, on whatever port the script asks for.
  cat > "$FB/curl" <<'FAKE_CURL'
#!/bin/bash
url=""
for a in "$@"; do case "$a" in http*) url="$a" ;; esac; done
case "$url" in
  */api/ready) printf '{"goServer":true,"version":"%s"}\n' "$(cat "$DASH_VERSION_FILE")" ;;
  */api/health) printf '{"device":"ok"}\n' ;;
  *) exit 7 ;;
esac
FAKE_CURL
  printf '#!/bin/bash\nexit 0\n' > "$FB/systemctl"
  # pgrep honors PGREP_HITS, a space-separated list of process names to "find".
  cat > "$FB/pgrep" <<'FAKE_PGREP'
#!/bin/bash
want=""
for a in "$@"; do case "$a" in -x) want=next;; *) [ "$want" = next ] && { want="$a"; } ;; esac; done
case " ${PGREP_HITS:-} " in *" $want "*) exit 0;; esac
exit 1
FAKE_PGREP
  chmod +x "$FB"/*
  RECORD="$CASE/recorded"; : > "$RECORD"; export RECORD
  DASH_VERSION_FILE="$FX/VERSION"; export DASH_VERSION_FILE
  # The verifier reads the marker to decide whether to run at all.
  printf '{"stage":"%s","target":"2.0.0","previousVersion":"1.5.26"}\n' "$CASE/stage" > "$FX/cache/post-update-verify.json"
  printf '#!/bin/bash\nexit 0\n' > "$CASE/userhome/install.sh"; chmod +x "$CASE/userhome/install.sh"
  mkdir -p "$CASE/state"
}

run_verifier(){  # env vars as KEY=VALUE
  # Record the verifier's verdict instead of letting `set -e` abort the smoke:
  # a non-zero verdict is a case result here, not a harness failure.
  local rc=0
  env HOME="$CASE/userhome" PATH="$FB:$PATH" DASH_POST_UPDATE_VERIFY_SECONDS=15 "$@" \
    "$FX/bin/dashboard-post-update-verify.sh" || rc=$?
  printf '%s' "$rc" > "$CASE/rc"
}
rc_of(){ cat "$CASE/rc"; }

# A fresh liveness beat, exactly like the frame loop writes at boot.
fresh_beat(){
  mkdir -p "$CASE/userhome/.cache/dashgo"
  printf '{"seq":3,"bootEpoch":0,"ts":"2026-01-01T00:00:00Z","version":"0.0.0"}\n' \
    > "$CASE/userhome/.cache/dashgo/kiosk-beat.json"
}
native_status(){  # state reason source
  printf '{"runtime":"native","source":"%s","state":"%s","reason":"%s","pid":"4242","attempts":0,"binary":"","version":"2.0.0","updated":"x"}\n' \
    "${3:-default}" "${1:-running}" "${2:-}"
}
web_status(){  # reason
  printf '{"runtime":"web","source":"default-auto-native-disabled","state":"web","reason":"%s","pid":"4343","attempts":1,"binary":"","version":"2.0.0","updated":"x"}\n' \
    "${1:-}"
}
scene_line(){ printf 'SCENE source=%s\n' "$1" >> "$FX/logs/openbox-session.log"; }
# A live native kiosk for this fixture install: the verifier looks at real
# /proc (executable under $FX/bin), so every "native is alive" case runs one.
NATIVE_PID=""
start_native(){
  cp /bin/sh "$FX/bin/dashgo-kiosk-linux-amd64"
  chmod +x "$FX/bin/dashgo-kiosk-linux-amd64"
  "$FX/bin/dashgo-kiosk-linux-amd64" -c 'sleep 90' >/dev/null 2>&1 &
  NATIVE_PID=$!
  sleep 0.3
}
stop_native(){
  [ -n "$NATIVE_PID" ] || return 0
  kill -TERM "$NATIVE_PID" 2>/dev/null || true
  wait "$NATIVE_PID" 2>/dev/null || true
  NATIVE_PID=""
}

# 1. Native, alive, presenting, fresh beat, live scene -> pass, snapshot dropped.
new_case native-ok
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
fresh_beat; scene_line "live 1920x1080"
mkdir -p "$CASE/stage"
start_native
run_verifier
stop_native
[ "$(rc_of)" = 0 ] || fail "healthy native display did not pass: $(cat "$RECORD")"
grep -Fq 'state=success' "$RECORD" || fail 'success was not recorded'
grep -Fq 'native dashgo-kiosk display is running' "$RECORD" || fail 'the detail does not name the native display'
grep -Fq 'current liveness beat' "$RECORD" || fail 'the detail does not mention the beat'
[ ! -d "$CASE/stage" ] || fail 'the retained rollback snapshot was not removed after success'
printf 'PASS: a live native kiosk passes the post-update check\n'

# 2. Native selected, but no dashgo-kiosk process -> fail and ask for rollback.
#    Even a web stand-in (surf) must not satisfy a native selection.
new_case native-missing
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
scene_line "live 1920x1080"
run_verifier PGREP_HITS=surf || true
[ "$(rc_of)" != 0 ] || fail 'a missing native display passed'
grep -Fq 'state=rollback-requested' "$RECORD" || fail 'rollback was not requested'
grep -Fq 'runtime=native' "$FX/logs/update.log" || fail 'the failure log does not name the runtime'
grep -Fq 'display=missing' "$FX/logs/update.log" || fail 'the failure log does not name the display state'
printf 'PASS: a missing native display triggers the rollback path\n'

# 3. Native alive but painting an empty frame -> black, so fail.
new_case native-black
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
fresh_beat; scene_line "empty frame"
start_native
run_verifier || true
stop_native
[ "$(rc_of)" != 0 ] || fail 'a black (empty-frame) native run passed'
grep -Fq 'display=black' "$FX/logs/update.log" || fail 'the failure log does not record the black frame'
printf 'PASS: a native kiosk painting an empty frame fails the check\n'

# 4. Native failed over to web: a working display, recorded with its reason.
new_case web-fallback
web_status "native-disabled:start-failed rc=1" > "$FX/cache/kiosk-runtime-status.json"
run_verifier PGREP_HITS=surf
[ "$(rc_of)" = 0 ] || fail "a working web fallback did not pass: $(cat "$RECORD")"
grep -Fq 'state=success' "$RECORD" || fail 'the fallback success was not recorded'
grep -Fq 'the web runtime is carrying the display' "$RECORD" || fail 'the detail does not record the fallback reason'
grep -Fq 'start-failed' "$RECORD" || fail 'the detail lost the native failure reason'
printf 'PASS: a working web fallback passes and records why\n'

# 5. A 2.x update whose manifest does NOT declare the native kiosk runtime must
#    fail closed, even when a native display happens to be running: the release
#    cannot prove the display runtime it installed.
new_case manifest-undeclared
python3 - "$FX/manifest.json" <<'PY_STRIP'
import json, sys
path = sys.argv[1]
data = json.load(open(path, encoding='utf-8'))
data.pop('kioskRuntime', None)
json.dump(data, open(path, 'w', encoding='utf-8'))
PY_STRIP
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
fresh_beat; scene_line "live 1920x1080"
start_native
run_verifier || true
stop_native
[ "$(rc_of)" != 0 ] || fail 'an update without a native kiosk declaration passed'
grep -Fq 'state=rollback-requested' "$RECORD" || fail 'rollback was not requested for an undeclared runtime'
grep -Fq 'does not declare the native kiosk runtime' "$FX/logs/update.log" || fail 'the failure log does not name the missing declaration'
printf 'PASS: a 2.x manifest without the native kiosk declaration rolls back\n'

# 6. A manifest that declares the kiosk but whose named binary is missing must
#    also fail closed: the declaration alone is not proof.
new_case manifest-missing-binary
rm -f "$FX/bin/dashgo-kiosk" "$FX/bin/dashgo-kiosk-linux-amd64"
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
fresh_beat; scene_line "live 1920x1080"
start_native
rm -f "$FX/bin/dashgo-kiosk"
run_verifier || true
stop_native
[ "$(rc_of)" != 0 ] || fail 'an update with a declared but missing kiosk binary passed'
grep -Fq 'selector is missing' "$FX/logs/update.log" || fail 'the failure log does not name the missing selector'
grep -Fq 'state=rollback-requested' "$RECORD" || fail 'rollback was not requested for a missing kiosk binary'
printf 'PASS: a declared but missing kiosk binary rolls back\n'

# 7. The shipped shape: `bin/dashgo-kiosk` is a SELECTOR that execs the per-arch
#    binary, so the live process is named `dashgo-kiosk-linux-<arch>` and its
#    `comm` is "dashgo-kiosk-li" (15 characters). A real process proves the
#    verifier identifies it by executable, not by an exact process name — the
#    regression that made every native-to-native update look like a dead display
#    and roll a working device back. No fake pgrep here: real /proc, real process.
new_case native-selector
native_status running "" > "$FX/cache/kiosk-runtime-status.json"
fresh_beat; scene_line "live 1920x1080"
cp /bin/sh "$FX/bin/dashgo-kiosk-linux-amd64" || fail 'cannot build the selector fixture'
chmod +x "$FX/bin/dashgo-kiosk-linux-amd64"
"$FX/bin/dashgo-kiosk-linux-amd64" -c 'sleep 120' >/dev/null 2>&1 &
selector_pid=$!
sleep 0.5
[ "$(cat "/proc/$selector_pid/comm" 2>/dev/null)" = "dashgo-kiosk-li" ] ||
  fail 'fixture process is not named like the shipped selector (comm truncation changed?)'
rm -f "$FB/pgrep"          # this case must not be able to fake process discovery
run_verifier
[ "$(rc_of)" = 0 ] || fail "a live selector-launched native kiosk was not seen: $(cat "$RECORD")"
grep -Fq 'state=success' "$RECORD" || fail 'the selector case did not record success'
grep -Fq 'native dashgo-kiosk display is running' "$RECORD" || fail 'the selector case detail lost the native display'
kill -TERM "$selector_pid" 2>/dev/null || true
wait "$selector_pid" 2>/dev/null || true
printf 'PASS: a selector-launched native kiosk (comm truncated) is observed\n'

# 8. The 1.5.x -> 2.x hop: the update was run by the RESIDENT 1.5.x installer, so
#    the 1.5.x kiosk.sh loop is still running from the replaced (deleted) script
#    and keeps a surf display up. The verifier must end that old loop — the
#    session restarts kiosk.sh from disk — and verify the UPDATED launcher's
#    native display, instead of passing on the pre-update surf.
new_case stale-launcher
fresh_beat; scene_line "live 1920x1080"
cp /bin/sh "$FX/bin/dashgo-kiosk-linux-amd64"; chmod +x "$FX/bin/dashgo-kiosk-linux-amd64"
mkdir -p "$CASE/sess"
cat > "$FX/kiosk.sh" <<'OLD_LAUNCHER'
#!/bin/bash
# 1.5.26-style launcher: no runtime status file, surf only.
trap 'exit 0' TERM
while :; do sleep 0.2; done
OLD_LAUNCHER
chmod +x "$FX/kiosk.sh"
# The 1.5.26 session loop: restart kiosk.sh from disk after it exits (bounded here).
cat > "$CASE/sess/dashboard-lite-session.sh" <<'SESSION'
#!/bin/bash
for _round in 1 2; do
  "$1/kiosk.sh" &
  wait $!
  sleep 0.5
done
SESSION
bash "$CASE/sess/dashboard-lite-session.sh" "$FX" >/dev/null 2>&1 &
SESSION_PID=$!; PIDS="$PIDS $SESSION_PID"
sleep 0.5
old_launcher="$(pgrep -P "$SESSION_PID" -f kiosk.sh 2>/dev/null | head -1 || true)"
[ -n "$old_launcher" ] || old_launcher="$(ps -o pid= --ppid "$SESSION_PID" | head -1 | tr -d ' ')"
[ -n "$old_launcher" ] || fail 'stale-launcher fixture: the old kiosk.sh did not start'
# The update replaces kiosk.sh by RENAME (atomic_replace_file), leaving the old loop on a deleted inode.
cat > "$FX/.kiosk.sh.new" <<NEW_LAUNCHER
#!/bin/bash
# 2.x-style launcher: records its runtime and starts the native child.
printf '{"runtime":"native","source":"default","state":"running","reason":"","pid":"\$\$","attempts":0,"binary":"","version":"2.0.0","updated":"x"}\n' > "$FX/cache/kiosk-runtime-status.json"
: > "$CASE/new-launcher-ran"
"$FX/bin/dashgo-kiosk-linux-amd64" -c 'sleep 30' &
trap 'kill \$! 2>/dev/null; exit 0' TERM
wait
NEW_LAUNCHER
chmod +x "$FX/.kiosk.sh.new"; mv -f "$FX/.kiosk.sh.new" "$FX/kiosk.sh"
case "$(readlink "/proc/$old_launcher/fd/255" 2>/dev/null)" in
  *"kiosk.sh (deleted)") ;;
  *) fail "stale-launcher fixture: the old loop does not read a deleted script ($(readlink "/proc/$old_launcher/fd/255" 2>/dev/null))" ;;
esac
run_verifier PGREP_HITS=surf DASH_POST_UPDATE_VERIFY_SECONDS=20
[ "$(rc_of)" = 0 ] || fail "the stale-launcher hand-off did not pass: $(cat "$RECORD")"
[ -e "$CASE/new-launcher-ran" ] || fail 'the updated kiosk.sh never ran: the verifier passed on the pre-update launcher'
! kill -0 "$old_launcher" 2>/dev/null || fail 'the pre-update kiosk.sh loop is still running'
grep -Fq 'handed over to the updated one' "$RECORD" || fail 'the detail does not record the launcher hand-off'
grep -Fq 'native dashgo-kiosk display is running' "$RECORD" || fail 'the hand-off did not verify the native display'
grep -Fq 'ended the pre-update kiosk launcher' "$FX/logs/update.log" || fail 'the hand-off is not logged'
kill -TERM "$SESSION_PID" 2>/dev/null || true
pkill -TERM -f "$FX/kiosk.sh" 2>/dev/null || true
pkill -TERM -f "$FX/bin/dashgo-kiosk-linux-amd64" 2>/dev/null || true
printf 'PASS: a 1.5.x launcher left running by the old updater is handed over to the 2.x launcher\n'

# 9. A stale launcher WITHOUT the session restart loop is never ended: nothing
#    would start the updated one, so the device keeps its display until reboot.
new_case stale-launcher-unowned
cat > "$FX/kiosk.sh" <<'OLD_LAUNCHER'
#!/bin/bash
trap 'exit 0' TERM
while :; do sleep 0.2; done
OLD_LAUNCHER
chmod +x "$FX/kiosk.sh"
"$FX/kiosk.sh" >/dev/null 2>&1 &
lone=$!; PIDS="$PIDS $lone"
sleep 0.5
cp "$FX/kiosk.sh" "$FX/.kiosk.sh.new"; mv -f "$FX/.kiosk.sh.new" "$FX/kiosk.sh"
run_verifier PGREP_HITS=surf
[ "$(rc_of)" = 0 ] || fail "an unowned stale launcher made the check fail: $(cat "$RECORD")"
kill -0 "$lone" 2>/dev/null || fail 'a launcher with no session restart loop was ended'
! grep -Fq 'handed over' "$RECORD" || fail 'an unowned launcher was reported as handed over'
kill -TERM "$lone" 2>/dev/null || true
printf 'PASS: a stale launcher with no session restart loop is left alone\n'

printf 'PASS: post-update verifier understands the native kiosk\n'
