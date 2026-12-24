#!/usr/bin/env bash
# Repair keeps the settings it just restored. Runs the installer's own functions in a sandbox: older
# backups may only fill in what is missing or damaged, and a finished repair exits 0.
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL="$ROOT/../installer/install.sh"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/dash-go-repair-prefs.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT
fail(){ printf 'FAIL: %s\n' "$1" >&2; exit 1; }
take(){ awk -v name="$1" 'index($0, name "(){") == 1 { on=1 } on { print } on && /^}/ { exit }' "$INSTALL"; }
for fn in zip_restore_config_fallback repair_restore_missing_from_zip repair_restore_missing_from_tar repair_json_usable run_repair_install; do
  body="$(take "$fn")"; [ -n "$body" ] || fail "installer function $fn was not found"
  eval "$body"
done
installer_json_validate(){ node -e 'JSON.parse(require("fs").readFileSync(process.argv[1],"utf8"))' "$1" >/dev/null 2>&1; }
repair_log(){ :; }

# An older backup, in both archive formats.
mkdir -p "$WORK/old/config" "$WORK/oldtar/dashboard"
printf 'window.DASHBOARD_CONFIG = {\n  theme: "old",\n};\n' > "$WORK/old/config/config.local.js"
printf '{"theme":"old"}\n' > "$WORK/old/config/settings.json"
cp -r "$WORK/old/config" "$WORK/oldtar/dashboard/config"
(cd "$WORK/old" && python3 -m zipfile -c "$WORK/old.zip" config/)
tar -C "$WORK/oldtar" -czf "$WORK/old.tar.gz" .

HOME="$WORK/home"; CAL_DIR="$WORK/calendars"; mkdir -p "$HOME" "$CAL_DIR"
for kind in zip tar; do
  CONFIG_DIR="$WORK/live-$kind"; mkdir -p "$CONFIG_DIR"
  archive="$WORK/old.zip"; [ "$kind" = tar ] && archive="$WORK/old.tar.gz"
  printf 'window.DASHBOARD_CONFIG = {\n  theme: "mine",\n  kioskRuntime: "native",\n};\n' > "$CONFIG_DIR/config.local.js"
  printf '{"theme":"mine"}\n' > "$CONFIG_DIR/settings.json"
  before="$(cat "$CONFIG_DIR"/*)"
  "repair_restore_missing_from_$kind" "$archive"
  [ "$(cat "$CONFIG_DIR"/*)" = "$before" ] || fail "$kind: an older backup replaced current settings"

  rm "$CONFIG_DIR/config.local.js"; printf '{"theme":' > "$CONFIG_DIR/settings.json"
  "repair_restore_missing_from_$kind" "$archive"
  grep -q 'theme: "old"' "$CONFIG_DIR/config.local.js" 2>/dev/null || fail "$kind: a missing config.local.js was not filled in"
  grep -q '"old"' "$CONFIG_DIR/settings.json" || fail "$kind: a damaged settings.json was not replaced"

  : > "$CONFIG_DIR/config.local.js"
  "repair_restore_missing_from_$kind" "$archive"
  grep -q 'theme: "old"' "$CONFIG_DIR/config.local.js" || fail "$kind: an empty config.local.js was not replaced"
done

# A clean repair, with every step it calls succeeding, reports success.
for fn in say ok warn write_repair_status restore_repair_user_data repair_restore_discovered_preferences download_app_files \
  native_kiosk_validate restart_kiosk ensure_go_dashboard_service_unit repair_print_post_doctor_summary sudo pkill; do
  eval "$fn(){ :; }"
done
make_repair_backup(){ printf '%s\n' "$WORK/backup.tar.gz"; }
repair_graphical_kiosk_expected(){ return 1; }
DASH="$WORK/dash"; CACHE_DIR="$DASH/cache"; LOG_DIR="$DASH/logs"; BIN_DIR="$DASH/bin"; export CACHE_DIR LOG_DIR; mkdir -p "$BIN_DIR"
rc=0; (set +e; run_repair_install; exit $?) >/dev/null 2>&1 || rc=$?
[ "$rc" = 0 ] || fail "a successful repair exited $rc"
printf 'PASS: repair keeps current settings, fills in only what is missing or damaged, and exits 0 on success\n'
