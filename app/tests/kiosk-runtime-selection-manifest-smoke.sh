#!/usr/bin/env bash
# Release-blocking coverage for the 2.0.0 release-manifest runtime declaration
# and the launcher's fail-closed rule (owner ruling 2026-11-29):
#
#   * a 2.0.0 manifest that declares "kioskRuntime": "native" selects native;
#   * a 2.0.0 manifest that does NOT declare it selects web — even when a binary
#     and its runtime data are present, and even when native was requested
#     explicitly through DASH_KIOSK_RUNTIME;
#   * a 2.0.0 manifest whose declared per-arch binary is missing selects web;
#   * a 1.5.x install (no declaration, no kiosk payload in a real one) is
#     unaffected: the existing config/auto rules still decide;
#   * kiosk.sh still routes through the one shared decision function.
#
# Pure reading: the shared library is sourced against a temp tree and
# kiosk_runtime_select is called directly. No exec, no X, no server, no root.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LIB="$ROOT/bin/dashboard-kiosk-lib.sh"
KIOSK="$ROOT/kiosk.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }
[ -r "$LIB" ] || fail "kiosk runtime library not found: $LIB"
[ -r "$KIOSK" ] || fail "kiosk launcher not found: $KIOSK"
bash -n "$LIB" "$KIOSK"

# The launcher must keep using the shared decision, and it must log the source
# so an undeclared 2.x device is diagnosable from kiosk.log.
grep -Fq 'kiosk_runtime_select' "$KIOSK" || fail 'kiosk.sh no longer calls the shared runtime selector'
grep -Fq 'source=$KIOSK_RUNTIME_SOURCE' "$KIOSK" || fail 'kiosk.sh does not log the runtime source'

# new_case NAME — a temp dashboard with a manifest, a usable kiosk payload and
# its runtime data. version defaults to 2.0.0.
new_case(){
  CASE="$TMP/$1"; FX="$CASE/dashboard"
  mkdir -p "$FX/bin" "$FX/config" "$FX/cache" "$FX/kiosk-data/themes" "$FX/kiosk-data/visual"
  printf '%s\n' "${2:-2.0.0}" > "$FX/VERSION"
  printf '#!/bin/sh\nexit 0\n' > "$FX/bin/dashgo-kiosk"; chmod +x "$FX/bin/dashgo-kiosk"
  printf '#!/bin/sh\nexit 0\n' > "$FX/bin/dashgo-kiosk-linux-amd64"; chmod +x "$FX/bin/dashgo-kiosk-linux-amd64"
  printf '{}\n' > "$FX/kiosk-data/themes/basic_palette.json"
  printf '{}\n' > "$FX/kiosk-data/visual/styles_1920x1080.json"
  printf 'window.DASHBOARD_CONFIG = { profile: "balanced" };\n' > "$FX/config/config.local.js"
  write_manifest "${3:-native}"
}
# write_manifest [native|absent] — the 2.0.0 manifest shape the Builder writes.
write_manifest(){
  local decl="$1" common='"app":"dash-go","displayName":"Dash-Go","runtime":"go",'
  local files='"files":[{"path":"VERSION","sha256":"00","size":6},{"path":"bin/dashgo-kiosk","sha256":"00","size":1},{"path":"bin/dashgo-kiosk-linux-amd64","sha256":"00","size":1},{"path":"kiosk-data/themes/basic_palette.json","sha256":"00","size":3},{"path":"kiosk-data/visual/styles_1920x1080.json","sha256":"00","size":3}]'
  if [ "$decl" = native ]; then
    printf '{%s"kioskRuntime":"native","schema":1,"version":"%s",%s}\n' "$common" "$(cat "$FX/VERSION")" "$files" > "$FX/manifest.json"
  else
    printf '{%s"schema":1,"version":"%s",%s}\n' "$common" "$(cat "$FX/VERSION")" "$files" > "$FX/manifest.json"
  fi
}
select_runtime(){  # [env assignments...]
  ( DASH="$FX" BIN_DIR="$FX/bin" CACHE_DIR="$FX/cache" HOME="$CASE/home" \
    env "$@" bash -c '. "$1"; kiosk_runtime_select; printf "%s|%s|%s\n" "$KIOSK_RUNTIME" "$KIOSK_RUNTIME_SOURCE" "$KIOSK_RUNTIME_REASON"' _ "$LIB" )
}
expect(){  # label got want_runtime want_source
  local label="$1" got="$2" want_rt="$3" want_src="$4" rt src reason
  rt="${got%%|*}"; src="$(printf '%s' "$got" | cut -d'|' -f2)"; reason="$(printf '%s' "$got" | cut -d'|' -f3)"
  [ "$rt" = "$want_rt" ] || fail "$label: runtime '${rt:-<empty>}', want '$want_rt' (source=$src reason=$reason)"
  case "$src" in "$want_src"*) ;; *) fail "$label: source '$src' does not start with '$want_src'" ;; esac
  printf 'PASS: %s (%s via %s)\n' "$label" "$rt" "$src"
}

# 1. Declared 2.0.0 manifest -> native.
new_case declared
expect '2.0.0 manifest declaring kioskRuntime native selects native' \
  "$(select_runtime)" native default

# 2. Undeclared 2.0.0 manifest -> web, fail closed, with a recorded reason.
new_case undeclared
write_manifest absent
got="$(select_runtime)"
expect '2.0.0 manifest without the declaration fails closed to web' "$got" web default-manifest-undeclared
printf '%s' "$got" | grep -Fq 'manifest-kiosk-runtime-invalid' || fail 'the fail-closed reason is not recorded'
printf 'PASS: the fail-closed decision carries manifest-kiosk-runtime-invalid\n'

# 3. Undeclared 2.0.0 manifest beats an explicit native request.
new_case undeclared-env
write_manifest absent
got="$(select_runtime DASH_KIOSK_RUNTIME=native)"
expect 'an explicit native request cannot override a missing declaration' "$got" web env-manifest-undeclared

# 4. Declared 2.0.0 manifest but the declared per-arch binary is gone -> web.
new_case declared-no-binary
rm -f "$FX/bin/dashgo-kiosk-linux-amd64"
got="$(select_runtime)"
expect 'a declared but missing per-arch kiosk binary fails closed to web' "$got" web default-manifest-undeclared

# 5. A 1.5.x install has no declaration and must be unaffected: the existing
#    auto rule still prefers a usable native binary when one is present.
new_case legacy 1.5.26
expect 'a 1.5.x install (no declaration) keeps the existing auto rule' \
  "$(select_runtime)" native default

# 6. An explicit web selection stays web even on a declared 2.0.0 manifest.
new_case declared-config-web
printf 'window.DASHBOARD_CONFIG = { profile: "balanced", kioskRuntime: "web" };\n' > "$FX/config/config.local.js"
expect 'kioskRuntime:"web" still wins on a declared 2.0.0 manifest' \
  "$(select_runtime)" web config

printf 'PASS: release-manifest native kiosk declaration and fail-closed launcher selection\n'
