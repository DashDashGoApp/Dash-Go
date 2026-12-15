#!/usr/bin/env bash
# 2.0.0 native kiosk: Doctor must describe the Rust kiosk (dashgo-kiosk) truthfully.
# The native runtime has no Surf/WebKit process at all, so a healthy native device
# must never be judged against the browser — and a broken native precondition (no
# program, wrong architecture, no paint data, strikes, a stale beacon, no fallback
# browser) must be named with a plain-English fix. Read-only: the only mutation this
# smoke performs is inside its own fixture.
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TMP="$(mktemp -d)"
FIXTURE="$TMP/dashboard"
FAKE_BIN="$TMP/fake-bin"
HOME_FIXTURE="$TMP/home"
RUNDIR="$TMP/run"
OUTPUT="$TMP/doctor.out"
LAUNCHER_PID=""

cleanup(){
  # Only the process tree this smoke started is terminated.
  [ -n "$LAUNCHER_PID" ] && kill "$LAUNCHER_PID" 2>/dev/null || true
  [ -n "$LAUNCHER_PID" ] && wait "$LAUNCHER_PID" 2>/dev/null || true
  rm -rf "$TMP"
}
trap cleanup EXIT INT TERM

fail(){ echo "FAIL: $*" >&2; exit 1; }

mkdir -p "$FIXTURE/bin" "$FIXTURE/ui/js" "$FIXTURE/ui/fonts" "$FIXTURE/config" \
  "$FIXTURE/cache" "$FIXTURE/logs" "$FIXTURE/calendars" \
  "$FIXTURE/kiosk-data/visual" "$FIXTURE/kiosk-data/themes" \
  "$FAKE_BIN" "$HOME_FIXTURE" "$RUNDIR"

printf '2.0.0\n' > "$FIXTURE/VERSION"
printf '<!doctype html><title>doctor native fixture</title>\n' > "$FIXTURE/index.html"
printf 'body{}\n' > "$FIXTURE/ui/dashboard.css"
printf 'body{}\n' > "$FIXTURE/ui/control-layout.css"
printf 'window.fixture=true;\n' > "$FIXTURE/ui/js/app.bundle.js"
printf 'window.controlFixture=true;\n' > "$FIXTURE/ui/js/app.control.bundle.js"
printf 'window.DASHBOARD_LOCAL={kioskRuntime:"native",profile:"balanced",lat:41.0,lon:-87.0};\n' > "$FIXTURE/config/config.local.js"
for face in LibreFranklin-400.ttf LibreFranklin-600.ttf LibreFranklin-700.ttf LibreFranklin-800.ttf DMMono-500.ttf; do
  printf 'font\n' > "$FIXTURE/ui/fonts/$face"
done
printf '{}\n' > "$FIXTURE/kiosk-data/visual/styles_1920x1080.json"
printf '{}\n' > "$FIXTURE/kiosk-data/themes/basic_palette.json"
printf '[]\n' > "$FIXTURE/calendars/calendars.json"
printf '{"version":2,"generatedAt":1,"windowStart":1,"windowEnd":2,"events":[],"issues":[]}\n' > "$FIXTURE/cache/events.cache.json"

for name in dashboard-lite-session.sh dashboard-session-guard.sh dashboard-lowprio.sh \
  dashboard-housekeeping.sh update-holidays.sh update-iss-passes.sh gen-default-calendars.sh; do
  printf '#!/usr/bin/env bash\n' > "$FIXTURE/bin/$name"
done
cp "$ROOT/bin/dashboard-kiosk-lib.sh" "$FIXTURE/bin/dashboard-kiosk-lib.sh"
cp "$ROOT/bin/dashboard-common.sh" "$FIXTURE/bin/dashboard-common.sh"
cp "$ROOT/bin/dashboard-security-maintenance.sh" "$FIXTURE/bin/dashboard-security-maintenance.sh"
cp "$ROOT/bin/dashboard-doctor-plan.sh" "$FIXTURE/bin/dashboard-doctor-plan.sh"
cp "$ROOT/bin/dashboard-health-guard.sh" "$FIXTURE/bin/dashboard-health-guard.sh"
cp "$ROOT/bin/doctor.sh" "$FIXTURE/bin/doctor.sh"
chmod +x "$FIXTURE/bin/"*.sh

# The 2.0.0 launcher, only as a capability marker: this smoke never runs it. The
# native program is a selector script (non-ELF is legitimate, exactly like
# bin/dashboard-control-server), so the arch check has nothing to reject here.
cat > "$FIXTURE/kiosk.sh" <<'FAKE_LAUNCHER'
#!/bin/bash
kiosk_native_hang_watch(){ :; }
FAKE_LAUNCHER
chmod +x "$FIXTURE/kiosk.sh"
printf '#!/bin/sh\nsleep 900\n' > "$FIXTURE/bin/dashgo-kiosk"
printf '#!/bin/sh\nsleep 900\n' > "$FIXTURE/bin/dashgo-kiosk-linux-amd64"
chmod +x "$FIXTURE/bin/dashgo-kiosk" "$FIXTURE/bin/dashgo-kiosk-linux-amd64"

cat > "$FIXTURE/bin/dashboard-control-server" <<'FAKE_SERVER'
#!/usr/bin/env bash
set -eu
case "${1:-}" in
  --json-validate) exit 0 ;;
  --json-get) [ "${3:-}" = version ] && printf '%s\n' '2.0.0'; exit 0 ;;
  --verify-generated-assets)
    if [ "${2:-}" = --write ]; then touch "$DASH/cache/generated-ok"; exit 0; fi
    [ -f "$DASH/cache/generated-ok" ] || touch "$DASH/cache/generated-ok"
    ;;
  --doctor-config) printf '%s\n' 'LOCATION_OK:41.000000,-87.000000:Fixture' ;;
  --doctor-data)
    # DOCTOR_FX_NO_FONT_REPORT lets a case prove the native font check speaks when the
    # Go data report has nothing to say about ui/fonts.
    [ -n "${DOCTOR_FX_NO_FONT_REPORT:-}" ] || printf '%s\n' 'DASHBOARD_FONTS_OK'
    printf '%s\n' 'CALENDAR_MANIFEST_OK:0 entries' 'EVENT_CACHE_OK' 'WEATHER_CACHE_ABSENT' 'MESSAGE_CACHE_ABSENT'
    ;;
  --gen-calendars) printf '[]\n' > "$DASH/calendars/calendars.json" ;;
  *) exit 0 ;;
esac
FAKE_SERVER
chmod +x "$FIXTURE/bin/dashboard-control-server"

# The release manifest a 2.x install ships: the Go server, the native kiosk, and the
# kiosk files it names. Digest-valid so the packaged-integrity check stays green.
manifest_files(){
  local path size digest sep=""
  printf '{"version":"2.0.0","runtime":"go","kioskRuntime":"native","files":['
  for path in bin/dashgo-kiosk bin/dashgo-kiosk-linux-amd64 kiosk-data/themes/basic_palette.json kiosk-data/visual/styles_1920x1080.json; do
    [ -f "$FIXTURE/$path" ] || continue
    size="$(stat -c %s "$FIXTURE/$path")"
    digest="$(sha256sum "$FIXTURE/$path" | awk '{print $1}')"
    printf '%s{"path":"%s","sha256":"%s","size":%s}' "$sep" "$path" "$digest" "$size"
    sep=","
  done
  printf ']}\n'
}
manifest_files > "$FIXTURE/manifest.json"

cat > "$FAKE_BIN/crontab" <<'FAKE_CRON'
#!/usr/bin/env bash
set -eu
case "${1:-}" in
  -l) [ -f "$DASH/cache/test-crontab" ] && cat "$DASH/cache/test-crontab" || exit 1 ;;
  *) cp "$1" "$DASH/cache/test-crontab" ;;
esac
FAKE_CRON
# Deterministic display queries; real pgrep is never consulted, so the host's own
# desktop session cannot leak into the fixture's verdict.
cat > "$FAKE_BIN/pgrep" <<'FAKE_PGREP'
#!/usr/bin/env bash
case " $* " in
  *' -x openbox '*) exit 0 ;;
  *' -afu '*) printf '%s %s/kiosk.sh\n' "${DOCTOR_FX_LAUNCHER:?}" "${DASH:?}"; exit 0 ;;
  *' -u '*' -x surf '*) [ -n "${DOCTOR_FX_SURF_PID:-}" ] && { printf '%s\n' "$DOCTOR_FX_SURF_PID"; exit 0; }; exit 1 ;;
esac
exit 1
FAKE_PGREP
chmod +x "$FAKE_BIN/crontab" "$FAKE_BIN/pgrep"
for tool in openbox xset curl wmctrl; do
  printf '#!/usr/bin/env bash\nexit 0\n' > "$FAKE_BIN/$tool"
  chmod +x "$FAKE_BIN/$tool"
done

cat > "$FIXTURE/cache/test-crontab" <<EOF_CRON
*/10 * * * * $FIXTURE/bin/dashboard-lowprio.sh $FIXTURE/bin/dashboard-control-server --gen-events-cache >/dev/null 2>&1
EOF_CRON

# One launcher tree: a kiosk.sh-named parent with the native presenter and the hang
# watchdog beside it, exactly the shape kiosk.sh creates for the Rust kiosk.
cp /bin/bash "$TMP/kiosk.sh"
bash -c '
  "$2" -c "sleep 900 & wait" &
  "$1" run --port 8090 &
  wait
' "$FIXTURE/kiosk.sh" "$FIXTURE/bin/dashgo-kiosk" "$TMP/kiosk.sh" >/dev/null 2>&1 &
LAUNCHER_PID=$!
for _ in $(seq 1 40); do
  ps -o pid= --ppid "$LAUNCHER_PID" 2>/dev/null | grep -q . && break
  sleep 0.05
done

# The launcher records the pid it started; a record whose pid is gone is history, so
# the healthy cases must name a process that is really alive.
write_native_status(){  # pid [state]
  printf '{"runtime":"native","source":"config","state":"%s","reason":"","pid":"%s","attempts":0,"binary":"%s","version":"2.0.0","updated":"%s"}\n' \
    "${2:-presenting}" "$1" "$FIXTURE/bin/dashgo-kiosk" "$(date -Is)" > "$FIXTURE/cache/kiosk-runtime-status.json"
}
write_native_status "$LAUNCHER_PID"

run_doctor(){
  # The beacon is written by the kiosk's frame loop every 5 s; the fixture touches it
  # so a healthy case is judged healthy, and staleness is set explicitly by its case.
  printf '1 1\n' > "$RUNDIR/dashgo-kiosk.alive"
  PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
    DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
    DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
    XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" \
    bash "$ROOT/bin/doctor.sh" --full --no-prompt 2>&1
}

expect(){ grep -Fq "$1" "$OUTPUT" || { echo "FAIL: expected: $1" >&2; sed -n '/== Native kiosk/,$p' "$OUTPUT" >&2; exit 1; }; }
reject(){ if grep -Fq "$1" "$OUTPUT"; then echo "FAIL: unexpected: $1" >&2; grep -Fn "$1" "$OUTPUT" >&2; exit 1; fi; }
expect_native(){ grep -Fq "$1" <<< "$(sed -n '/^== Native kiosk$/,/^== /p' "$OUTPUT")" || { echo "FAIL: native section lacks: $1" >&2; sed -n '/^== Native kiosk$/,/^== /p' "$OUTPUT" >&2; exit 1; }; }
reject_native(){ if sed -n '/^== Native kiosk$/,/^== /p' "$OUTPUT" | grep -Fq "$1"; then echo "FAIL: native section must not say: $1" >&2; sed -n '/^== Native kiosk$/,/^== /p' "$OUTPUT" >&2; exit 1; fi; }
no_failures(){ if grep -q '^FAIL ' "$OUTPUT"; then echo 'FAIL: the case produced hard failures it must not' >&2; grep -n '^FAIL ' "$OUTPUT" >&2; exit 1; fi; }

# ---------------------------------------------------------------- healthy native
run_doctor > "$OUTPUT" || true
no_failures
expect_native 'OK  the launcher runs the native kiosk (dashgo-kiosk)'
expect_native 'OK  native kiosk program is installed: bin/dashgo-kiosk'
expect_native 'OK  native kiosk theme and paint-style data are installed'
expect_native "OK  launcher reports the native kiosk presenting (pid $LAUNCHER_PID)"
expect_native 'OK  the native kiosk has no recent failures'
expect_native 'OK  the native kiosk hang watchdog is running'
expect_native 'native kiosk frame beacon is'
expect 'OK  the native kiosk (dashgo-kiosk) is running'
expect 'OK  required graphical kiosk commands are available (native runtime needs no browser)'
# The whole point: no Surf on this device, and none is required.
reject 'graphical kiosk dependencies are missing'
reject 'Surf is absent'
reject 'Surf is not running'
reject 'no kiosk display process'

# ------------------------------------------------------------ program defects
# A release ships `bin/dashgo-kiosk` (selector) AND `bin/dashgo-kiosk-linux-<goarch>`.
# Losing only the selector still leaves a runnable program: the per-arch binary is the
# file the manifest authenticated and the installer quarantines. Losing both is the
# defect.
mv "$FIXTURE/bin/dashgo-kiosk" "$TMP/dashgo-kiosk.bak"
run_doctor > "$OUTPUT" || true
expect 'OK  native kiosk program is installed: bin/dashgo-kiosk-linux-amd64'
reject 'the native kiosk program is missing'
mv "$FIXTURE/bin/dashgo-kiosk-linux-amd64" "$TMP/dashgo-kiosk-amd64.bak"
run_doctor > "$OUTPUT" || true
expect 'FAIL the native kiosk program is missing from this installation — Fix: run ~/install.sh --repair'
mv "$TMP/dashgo-kiosk-amd64.bak" "$FIXTURE/bin/dashgo-kiosk-linux-amd64"
mv "$TMP/dashgo-kiosk.bak" "$FIXTURE/bin/dashgo-kiosk"
manifest_files > "$FIXTURE/manifest.json"

# An ELF built for another CPU must be named as such before anything forks it. The
# shipped per-arch asset is set aside for these two cases so the plain name is the
# program the resolver would exec (the defect belongs to whichever file it picks).
elf_machine_wrong(){
  case "$(uname -m)" in aarch64|arm64) printf 62 ;; *) printf 183 ;; esac
}
mv "$FIXTURE/bin/dashgo-kiosk-linux-amd64" "$TMP/dashgo-kiosk-amd64.stub"
python3 - "$FIXTURE/bin/dashgo-kiosk" "$(elf_machine_wrong)" <<'PYELF'
import sys
data = bytearray(64)
data[0:4] = b"\x7fELF"
data[4] = 2          # 64-bit
data[5] = 1          # little endian
data[18] = int(sys.argv[2]) & 0xFF
open(sys.argv[1], "wb").write(bytes(data))
PYELF
chmod +x "$FIXTURE/bin/dashgo-kiosk"
run_doctor > "$OUTPUT" || true
expect 'FAIL the native kiosk program is built for'
expect "$(uname -m | sed 's/arm64/aarch64/')"
reject 'the native kiosk program is missing'
printf '#!/bin/sh\nsleep 900\n' > "$FIXTURE/bin/dashgo-kiosk"
chmod +x "$FIXTURE/bin/dashgo-kiosk"
manifest_files > "$FIXTURE/manifest.json"

chmod -x "$FIXTURE/bin/dashgo-kiosk"
run_doctor > "$OUTPUT" || true
expect 'FAIL the native kiosk program is not executable'
expect 'Restore kiosk program permissions'
chmod +x "$FIXTURE/bin/dashgo-kiosk"
mv "$TMP/dashgo-kiosk-amd64.stub" "$FIXTURE/bin/dashgo-kiosk-linux-amd64"

# ------------------------------------------------------------- strike history
STRIKE_SHA="$(sha256sum "$FIXTURE/bin/dashgo-kiosk" | awk '{print $1}')"
NOW="$(date +%s)"
printf '%s crash %s\n%s start %s\n' "$((NOW-100))" "$STRIKE_SHA" "$((NOW-50))" "$STRIKE_SHA" > "$FIXTURE/cache/kiosk-native-failures"
run_doctor > "$OUTPUT" || true
expect 'WARN the native kiosk has failed 2 of 3 times in the last 24 hours'
# A strike that belongs to a binary this device no longer has is history, not a finding.
printf '%s crash %s\n' "$((NOW-100))" "0000000000000000000000000000000000000000000000000000000000000000" > "$FIXTURE/cache/kiosk-native-failures"
run_doctor > "$OUTPUT" || true
expect_native 'OK  the native kiosk has no recent failures'
# And a strike outside the 24 h window has aged out.
printf '%s crash %s\n' "$((NOW-90000))" "$STRIKE_SHA" > "$FIXTURE/cache/kiosk-native-failures"
run_doctor > "$OUTPUT" || true
expect_native 'OK  the native kiosk has no recent failures'
rm -f "$FIXTURE/cache/kiosk-native-failures"

# ------------------------------------------------------------- native fallback
printf '%s crash %s\n%s crash %s\n%s hang %s\n' "$((NOW-300))" "$STRIKE_SHA" "$((NOW-200))" "$STRIKE_SHA" "$((NOW-100))" "$STRIKE_SHA" \
  > "$FIXTURE/cache/kiosk-native-failures"
printf 'reason=crash rc=1 strikes=3/3\nbinary=%s\nat=2026-12-01T00:00:00-06:00\n' "$STRIKE_SHA" > "$FIXTURE/cache/kiosk-native-fallback"
printf '{"runtime":"web","source":"config-native-failed","state":"fallback","reason":"crash rc=1 strikes=3/3","pid":"","attempts":3,"binary":"%s","version":"2.0.0","updated":"%s"}\n' \
  "$FIXTURE/bin/dashgo-kiosk" "$(date -Is)" > "$FIXTURE/cache/kiosk-runtime-status.json"
# The way back exists: Surf is installed and is the running display.
printf '#!/usr/bin/env bash\nexit 0\n' > "$FAKE_BIN/surf"
chmod +x "$FAKE_BIN/surf"
printf '1 1\n' > "$RUNDIR/dashgo-kiosk.alive"
PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
  DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
  DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
  XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" DOCTOR_FX_SURF_PID="$LAUNCHER_PID" \
  bash "$ROOT/bin/doctor.sh" --full --no-prompt > "$OUTPUT" 2>&1 || true
expect 'WARN the display fell back to the web kiosk after native kiosk failures (crash rc=1 strikes=3/3)'
expect 'OK  the web kiosk (Surf) is running the display'
reject 'is running without its hang watchdog'
grep -q "kiosk-native-fallback' to retry the native kiosk" "$OUTPUT" || fail 'the fallback warning must say how to retry the native kiosk'
# One root cause, not two: the recorded state is the same event as the marker.
[ "$(grep -Fc "the launcher reports the display as 'fallback'" "$OUTPUT")" = 0 ] || fail 'the fallback was reported twice'

# Native disabled and no browser installed: that is a screen with no kiosk at all.
rm -f "$FAKE_BIN/surf"
run_doctor > "$OUTPUT" || true
expect 'FAIL the native kiosk is disabled and Surf is not installed, so no kiosk can start'
expect 'sudo apt-get install -y surf'

# ------------------------------------------------------------- watchdog/beacon
rm -f "$FIXTURE/cache/kiosk-native-fallback" "$FIXTURE/cache/kiosk-native-failures"
write_native_status "$LAUNCHER_PID"
# A beacon older than the watchdog's stale limit means the frame loop stopped beating.
PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
  DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
  DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
  XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" \
  bash "$ROOT/bin/doctor.sh" --full --no-prompt > "$OUTPUT" 2>&1 || true
# 5 minutes: the display is frozen, and the age is reported rather than guessed.
touch -d '-5 minutes' "$RUNDIR/dashgo-kiosk.alive"
PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
  DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
  DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
  XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" \
  bash "$ROOT/bin/doctor.sh" --full --no-prompt > "$OUTPUT" 2>&1 || true
expect 'WARN the native kiosk frame beacon is 3'
# An unreadable timestamp (epoch 0) must still be reported as a frozen display.
touch -d '@0' "$RUNDIR/dashgo-kiosk.alive"
PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
  DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
  DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
  XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" \
  bash "$ROOT/bin/doctor.sh" --full --no-prompt > "$OUTPUT" 2>&1 || true
expect 'WARN the native kiosk frame beacon cannot be read'

# ------------------------------------------------------- launcher status record
rm -f "$FIXTURE/cache/kiosk-runtime-status.json"
run_doctor > "$OUTPUT" || true
expect 'WARN the kiosk launcher has not recorded which display runtime it started'
# A recorded pid that no longer exists is history, never a healthy "presenting".
write_native_status 999999
run_doctor > "$OUTPUT" || true
reject 'launcher reports the native kiosk presenting'
write_native_status "$LAUNCHER_PID"

# ------------------------------------------------------------------- paint data
mv "$FIXTURE/kiosk-data/themes/basic_palette.json" "$TMP/palette.bak"
run_doctor > "$OUTPUT" || true
expect 'FAIL the native kiosk style and theme data are missing (kiosk-data)'
mv "$TMP/palette.bak" "$FIXTURE/kiosk-data/themes/basic_palette.json"
manifest_files > "$FIXTURE/manifest.json"

# ----------------------------------------------------------------------- fonts
# The Go data report normally covers ui/fonts. When it says nothing, the native
# section must still notice that the renderer has no faces to draw with.
mv "$FIXTURE/ui/fonts/DMMono-500.ttf" "$TMP/mono.ttf"
PATH="$FAKE_BIN:$PATH" HOME="$HOME_FIXTURE" DASH="$FIXTURE" DOCTOR_SKIP_SYSTEM=1 DOCTOR_PROFILE=balanced \
  DOCTOR_XSESSION_FILE="$TMP/no-xsession" DOCTOR_AUTOLOGIN_FILE="$TMP/no-autologin" \
  DASH_LIGHTDM_ROOT="$TMP/no-lightdm" DASH_LIGHTDM_VENDOR_DIR="$TMP/no-lightdm-vendor" \
  XDG_RUNTIME_DIR="$RUNDIR" DOCTOR_FX_LAUNCHER="$LAUNCHER_PID" DOCTOR_FX_NO_FONT_REPORT=1 \
  bash "$ROOT/bin/doctor.sh" --full --no-prompt > "$OUTPUT" 2>&1 || true
expect 'WARN the native kiosk fonts are missing from ui/fonts'
mv "$TMP/mono.ttf" "$FIXTURE/ui/fonts/DMMono-500.ttf"

# ------------------------------------------------------- native failure in log
cat > "$FIXTURE/logs/kiosk.log" <<EOF_LOG
2026-12-01 02:30:22 kiosk session started pid=1 display=:0
2026-12-01 02:30:23 dashboard runtime=native source=config binary=$FIXTURE/bin/dashgo-kiosk
2026-12-01 02:30:25 launching native kiosk bin=$FIXTURE/bin/dashgo-kiosk port=8090 url=http://127.0.0.1:8090/
2026-12-01 02:30:41 native kiosk strike kind=crash rc=1 age=16s strikes=1/3 window=86400s
EOF_LOG
run_doctor > "$OUTPUT" || true
expect 'current kiosk session recorded 1 native kiosk failure(s)'
reject 'launcher failures:.*surf'

echo 'PASS: Doctor treats the native kiosk as a first-class runtime (healthy, missing/wrong-arch/non-executable program, strikes, fallback with and without Surf, stale beacon, missing status record, missing paint data, missing fonts, native strikes in the current log) and never requires Surf on a native device'