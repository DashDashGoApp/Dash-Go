#!/usr/bin/env bash
# Regression contracts for the installer/menu audit. These assert the safety
# and recovery semantics directly, while the complete release builder runs the
# broader installer and package suite.
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL="$ROOT/../installer/install.sh"
[ -f "$INSTALL" ] || { echo "FAIL: installer missing: $INSTALL" >&2; exit 1; }
bash -n "$INSTALL"
need(){ grep -Fq -- "$2" "$1" || { echo "FAIL: missing $3" >&2; exit 1; }; }
absent(){ ! grep -Fq -- "$2" "$1" || { echo "FAIL: forbidden $3" >&2; exit 1; }; }

need "$INSTALL" '1) Keep Demo Mode and continue to the selected installer action (default)' 'safe Demo Mode continuation'
need "$INSTALL" 'Choose [1/2/3/4, Enter=1]' 'safe Demo Mode default'
need "$INSTALL" 'No Demo Mode data was changed.' 'Demo Mode invalid-input protection'
need "$INSTALL" '[ "$MODE" = "$OPT_DEMO" ] || prompt_demo_mode_reset' 'post-selection Demo Mode gate'
need "$INSTALL" 'if [ "$REMOVE_MODE" = "1" ]; then' 'Demo Mode full-removal handoff'
need "$INSTALL" 'run_remove_install' 'Demo Mode full-removal execution'
need "$INSTALL" 'run_interactive_preflight' 'deferred interactive preflight'
need "$INSTALL" 'control_pin_timeout_choice(){' 'timeout choice mapper'
need "$INSTALL" 'Choose [1-7, Enter=${default_choice}]' 'current timeout default'
need "$INSTALL" 'run_customization(){' 'customization function boundary'
need "$INSTALL" 'Settings were not written. Let' 'customization restart message'
need "$INSTALL" 'return 2' 'geocode search-again status'
need "$INSTALL" 'Search again selected.' 'geocode search-again feedback'
need "$INSTALL" 'Skipped $ONAME — no birthday date given.' 'birthday skip feedback'
need "$INSTALL" 'Enable every listed provider, including paid/trial sources? [y/N]' 'paid provider bulk confirmation'
need "$INSTALL" '4) Tomorrow.io' 'sequential weather number 4'
need "$INSTALL" '8) Xweather' 'sequential weather number 8'
need "$INSTALL" '9) OpenWeather' 'sequential weather number 9'
need "$INSTALL" '10) Google Weather' 'sequential weather number 10'
need "$INSTALL" '11) AccuWeather' 'sequential weather number 11'
need "$INSTALL" '4) [ "$sel_tomorrow" = "1" ]' 'weather map follows printed number 4'
need "$INSTALL" '9) [ "$sel_openweather" = "1" ]' 'weather map follows printed number 9'
need "$INSTALL" 'TRIPLE-TAP the moon-phase icon next to the weather' 'correct dashboard Control gesture'
need "$INSTALL" 'Read-only calendar-link setup is unavailable. Run Update the app first, then try again.' 'read-only calendar-link missing-helper guidance'
need "$INSTALL" 'Personal-calendar setup is unavailable. Run Update the app first, then try again.' 'personal-calendar missing-helper guidance'
absent "$INSTALL" 'TRIPLE-TAP the clock' 'incorrect clock gesture'
absent "$INSTALL" 'clock or the moon' 'ambiguous gesture'

if [ "$(id -u)" -ne 0 ]; then
  TMP="$(mktemp -d)"
  trap 'rm -rf "$TMP"' EXIT
  mkdir -p "$TMP/fakebin" "$TMP/home"
  cat > "$TMP/fakebin/curl" <<'CURL'
#!/usr/bin/env bash
touch "${DASHGO_CURL_WATCH:?}"
exit 1
CURL
  chmod +x "$TMP/fakebin/curl"
  # Since 1.5.8 an interactive run makes ONE visible device check before its first question
  # (`run_startup_preflight`, installer "An interactive run gets one visible device check").
  # The pre-1.5.8 leg here asserted the opposite ("q exits without the internet preflight") and
  # had failed for every non-root run since, keeping the release gate red. The contract it now
  # pins: offline, the check runs FIRST, names the failing item, changes nothing, and stops
  # before the menu.
  set +e
  printf 'q\n' | HOME="$TMP/home" DASHGO_CURL_WATCH="$TMP/curl.called" PATH="$TMP/fakebin:$PATH" bash "$INSTALL" >"$TMP/exit.out" 2>&1
  status=$?
  set -e
  [ "$status" -ne 0 ] || { cat "$TMP/exit.out" >&2; echo 'FAIL: an unreachable release host must stop the interactive installer' >&2; exit 1; }
  [ -e "$TMP/curl.called" ] || { cat "$TMP/exit.out" >&2; echo 'FAIL: the startup device check did not probe the release host' >&2; exit 1; }
  grep -Fq 'Checking your device' "$TMP/exit.out" || { cat "$TMP/exit.out" >&2; echo 'FAIL: startup device check heading missing' >&2; exit 1; }
  grep -Fq 'Dash-Go release host is not reachable' "$TMP/exit.out" || { cat "$TMP/exit.out" >&2; echo 'FAIL: the unreachable release host is not named' >&2; exit 1; }
  grep -Fq 'Nothing was changed.' "$TMP/exit.out" || { cat "$TMP/exit.out" >&2; echo 'FAIL: the failed check must say nothing was changed' >&2; exit 1; }
  ! grep -Fq 'Dash-Go (pronounced' "$TMP/exit.out" || { cat "$TMP/exit.out" >&2; echo 'FAIL: the welcome/menu ran despite a failed device check' >&2; exit 1; }
  [ ! -e "$TMP/home/dashboard" ] || { echo 'FAIL: a failed device check created dashboard state' >&2; exit 1; }

  help_out="$(HOME="$TMP/home" bash "$INSTALL" --help)"
  [ "$(printf '%s\n' "$help_out" | grep -c '^Interactive menu:$')" -eq 1 ] || { echo 'FAIL: installer help must have one Interactive menu heading' >&2; exit 1; }
  printf '%s\n' "$help_out" | grep -Fq 'Removal commands:' || { echo 'FAIL: help lacks removal command section' >&2; exit 1; }
  printf '%s\n' "$help_out" | grep -Fq 'Type q, quit, or exit' || { echo 'FAIL: help lacks truthful main-menu exit wording' >&2; exit 1; }
else
  echo 'NOTE: interactive installer probe skipped because installer correctly refuses root execution.'
fi
printf 'PASS: installer audit safety, flow, wording, menu, and weather-picker contracts\n'
