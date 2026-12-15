#!/usr/bin/env bash
# Release-blocking Rust-source contract smoke for the native kiosk's T6 chunks
# (Dash-Go 2.0.0, audit §6 row C2). The frozen `source-feature-contract-smoke.mjs`
# only reads `app/ui`, so kiosk claims are asserted here against `app/kiosk/src`.
#
#   positives: the T6 symbols exist in the files that own them (hooks, display
#              sleep, list-SSE, beat, importer discard list).
#   negatives: the kiosk does NO TLS, NO DNS/resolver and NO non-loopback dial;
#              it never writes under `ui/` / `~/dashboard/ui` and has no
#              localStorage client at all (audit: "What the native kiosk must
#              NOT do", plan D27).
#
# bash + coreutils + grep (ripgrep is used when present). No cargo, no network.
# `KIOSK_SRC=<dir>` points the smoke at another source tree; the mutation proof
# in the T6-C2 notes uses it.
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
SRC="${KIOSK_SRC:-$ROOT/kiosk/src}"

fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }

[ -d "$SRC" ] || fail "missing Rust kiosk source dir ${SRC} (expected app/kiosk/src)"

HAVE_RG=0
if command -v rg >/dev/null 2>&1; then
  HAVE_RG=1
fi

# Lines outside `tests/` and `tools/`, as `path:line:content`. A tool error
# (exit > 1) is a hard failure, never an empty result.
search(){ # <extended-regex>
  local out rc=0
  if [ "$HAVE_RG" = 1 ]; then
    out="$(rg -n --no-heading --color=never --glob '!tests/**' --glob '!tools/**' -e "$1" "$SRC")" || rc=$?
  else
    out="$(grep -RnE --exclude-dir=tests --exclude-dir=tools -- "$1" "$SRC")" || rc=$?
  fi
  [ "$rc" -le 1 ] || fail "search failed for pattern '$1' (exit $rc)"
  printf '%s' "$out"
}

# One source file must contain an exact string.
need(){ # <file> <fixed-string> <label>
  local file="$1" needle="$2" label="$3"
  [ -f "$file" ] || fail "$label: expected file ${file} is missing"
  if [ "$HAVE_RG" = 1 ]; then
    rg -qF -- "$needle" "$file" || fail "$label: ${needle} not found in ${file}"
  else
    grep -qF -- "$needle" "$file" || fail "$label: ${needle} not found in ${file}"
  fi
}

HOOKS="$SRC/kiosk/hooks.rs"
DSLEEP="$SRC/kiosk/displaysleep.rs"
LSYNC="$SRC/kiosk/listsync.rs"
IMPORT="$SRC/kiosk/import.rs"
HTTP="$SRC/data/http.rs"

printf '%s\n' "== T6 positive contract against $SRC =="

# Named lifecycle events (plan:163). The web 1.5.26 bundle dispatched these strings;
# the native hook registry must keep the same names in its log/`as_str` surface.
need "$HOOKS" '"SUSPEND"' 'hook lifecycle event SUSPEND'
need "$HOOKS" '"RESUME"' 'hook lifecycle event RESUME'
need "$HOOKS" '"SHUTDOWN_EARLY"' 'hook lifecycle event SHUTDOWN_EARLY'

# Display-sleep v2 state machine symbols (settings-display-sleep.js:1-140) and
# their pinned storage key names.
need "$DSLEEP" 'pub const REQUEST_SERIAL: &str = "DISPLAY_SLEEP_REQUEST_SERIAL";' \
  'display-sleep REQUEST_SERIAL storage key'
need "$DSLEEP" 'pub const WAKE_OVERRIDE: &str = "DISPLAY_SLEEP_WAKE_OVERRIDE";' \
  'display-sleep WAKE_OVERRIDE storage key'
need "$DSLEEP" 'pub const RECONCILE_PENDING: &str = "DISPLAY_SLEEP_RECONCILE_PENDING";' \
  'display-sleep RECONCILE_PENDING storage key'

# Existing server routes only: /api/display/off|on with the PIN-bypassing body.
need "$DSLEEP" '"/api/display/off"' 'display-sleep POST /api/display/off route'
need "$DSLEEP" '"/api/display/on"' 'display-sleep POST /api/display/on route'
need "$DSLEEP" '"automatic":true' 'display-sleep {"automatic":true} POST body'

# Existing SSE route only.
need "$LSYNC" '"/api/todo/stream"' 'list-SSE /api/todo/stream route'

# Beat file (plan:84/D10) and the one-shot import marker (C4).
need "$HOOKS" 'kiosk-beat.json' 'hook beat file kiosk-beat.json'
need "$IMPORT" '.t6-imported' 'importer one-shot marker .t6-imported'

# The importer discards `dashboardControlToken` (sessionStorage, per-tab). Today the
# discard list is the `**Discarded:**` doc paragraph in import.rs, so assert the
# token stays inside that list rather than anywhere in the file.
if ! sed -n '/\*\*Discarded:\*\*/,+6p' "$IMPORT" 2>/dev/null | grep -qF 'dashboardControlToken'; then
  fail "importer discard list in $IMPORT must name dashboardControlToken"
fi

printf '%s\n' '== T6 negative contract: no TLS, no DNS, no non-loopback dial =='

# 1. No https:// string literal except the WebView map-embed template. That URL is
#    rendered by the embedded view (it is never dialed); everything else -- radar,
#    tiles, geocoding -- goes through the Go control server.
https_hits="$(search 'https://')"
if [ -n "$https_hits" ]; then
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    file="${hit%%:*}"
    rest="${hit#*:}"
    lineno="${rest%%:*}"
    content="${rest#*:}"
    trimmed="${content#"${content%%[![:space:]]*}"}"
    case "$trimmed" in //*) continue ;; esac
    case "$content" in
      *'"https://maps.google.com/maps?output=embed&q={}&z={}&hl=en&iwloc=addr"'*) continue ;;
    esac
    fail "no-TLS: $file:$lineno carries an https:// URL literal outside the WebView map template: $trimmed"
  done <<< "$https_hits"
fi

# 2. No resolver: std's ToSocketAddrs conversion or DNS lookup calls.
for resolver in 'to_socket_addrs' 'lookup_host' 'ToSocketAddrs'; do
  hits="$(search "$resolver")"
  if [ -n "$hits" ]; then
    printf '%s\n' "$hits" >&2
    fail "no-DNS: $resolver must not appear in the kiosk source (dial 127.0.0.1 by literal)"
  fi
done

# 3. Every TCP connect must be the loopback-only connect_timeout helper. The
#    `&addr.into()` form is asserted so a bare `TcpStream::connect("host:port")`
#    (which resolves) cannot creep in.
if [ -n "$(search 'TcpStream::connect\(')" ]; then
  search 'TcpStream::connect\(' >&2
  fail 'no-DNS: bare TcpStream::connect( resolves its address; use the 127.0.0.1 literal helper'
fi
connect_hits="$(search 'TcpStream::connect_timeout')"
[ -n "$connect_hits" ] || fail "no-dial-invariant: expected the loopback connect_timeout helper in $HTTP"
while IFS= read -r hit; do
  [ -n "$hit" ] || continue
  file="${hit%%:*}"
  rest="${hit#*:}"
  lineno="${rest%%:*}"
  content="${rest#*:}"
  case "$content" in
    *'TcpStream::connect_timeout(&addr.into(),'*) ;;
    *) fail "no-dial-invariant: $file:$lineno must dial the literal SocketAddrV4 (got: $content)" ;;
  esac
  grep -qF 'Ipv4Addr::new(127, 0, 0, 1)' "$file" ||
    fail "no-dial-invariant: $file dials without a 127.0.0.1 SocketAddrV4"
done <<< "$connect_hits"
ipv4_hits="$(search 'Ipv4Addr::new\(')"
if [ -n "$ipv4_hits" ]; then
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    case "$hit" in
      *'Ipv4Addr::new(127, 0, 0, 1)'*) continue ;;
    esac
    fail "no-non-loopback: ${hit%%:*} pins a non-loopback IPv4 address: $hit"
  done <<< "$ipv4_hits"
fi
if [ -n "$(search 'Ipv6Addr')" ]; then
  fail 'no-non-loopback: the kiosk must not pin or dial an IPv6 address'
fi

printf '%s\n' '== T6 negative contract: no writes under ui/, no localStorage =='

# 4. Every `ui/` string literal must be the read-only font directory. The only
#    legitimate hits are `{home}/dashboard/ui/fonts` / `ui/fonts` fallbacks used to
#    register fonts; a write verb on such a line (or an `app/ui` path) fails.
ui_hits="$(search '"[^"]*(ui/|dashboard/ui)')"
if [ -n "$ui_hits" ]; then
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    file="${hit%%:*}"
    rest="${hit#*:}"
    lineno="${rest%%:*}"
    content="${rest#*:}"
    trimmed="${content#"${content%%[![:space:]]*}"}"
    case "$trimmed" in //*) continue ;; esac
    case "$content" in
      *'fs::write'*|*'File::create'*|*'OpenOptions'*|*'create_dir_all'*|*'remove_file'*|*'remove_dir'*|*'rename('*|*'append('*)
        fail "no-ui-write: $file:$lineno writes through a ui/ path literal: $trimmed" ;;
    esac
    case "$content" in
      *'"ui/fonts"'*|*'/ui/fonts"'*) ;;
      *) fail "no-ui-write: $file:$lineno carries a ui/ path literal that is not the fonts directory: $trimmed" ;;
    esac
  done <<< "$ui_hits"
fi
# An explicit write API taking an `app/ui` path is a violation regardless of quoting.
appui_hits="$(search 'app/ui')"
if [ -n "$appui_hits" ]; then
  while IFS= read -r hit; do
    [ -n "$hit" ] || continue
    trimmed="${hit#*:*:}"
    trimmed="${trimmed#"${trimmed%%[![:space:]]*}"}"
    case "$trimmed" in //*) continue ;; esac
    case "$hit" in
      *'write'*|*'create'*|*'remove'*|*'rename'*)
        fail "no-ui-write: ${hit%%:*} writes under app/ui: $hit" ;;
    esac
  done <<< "$appui_hits"
fi

# 5. No localStorage client: the native kiosk has no WebView storage API. A
#    mention only survives as a comment or a diagnostic string (the importer
#    reads WebKitGTK's LSDB file directly via data/lsdb.rs); any property/call/
#    index access -- `localStorage.setItem`, `localStorage[...]`,
#    `window.localStorage` -- is a violation.
for ls_pat in 'localStorage[[:space:]]*[.(\[]' 'window\.localStorage' 'globalThis\.localStorage'; do
  ls_hits="$(search "$ls_pat")"
  if [ -n "$ls_hits" ]; then
    while IFS= read -r hit; do
      [ -n "$hit" ] || continue
      trimmed="${hit#*:*:}"
      trimmed="${trimmed#"${trimmed%%[![:space:]]*}"}"
      case "$trimmed" in //*) continue ;; esac
      printf '%s\n' "$hit" >&2
      fail "no-localStorage: the kiosk must not access a localStorage client (pattern: $ls_pat)"
    done <<< "$ls_hits"
  fi
done

printf '%s\n' 'PASS: kiosk T6 Rust-source contract holds'
