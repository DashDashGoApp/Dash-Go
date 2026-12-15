#!/usr/bin/env bash
# Release-blocking coverage for the installer's native-kiosk step (2.0.0 R1):
#
#   * a kiosk binary built for ANOTHER cpu is quarantined, so kiosk.sh's `auto`
#     rule fails closed to the web runtime instead of exec'ing it;
#   * a host-arch binary is kept and made executable (the manifest copy is
#     `cp -p`, so an asset built without the exec bit would otherwise be dead);
#   * a selector script (like bin/dashboard-control-server) is kept as-is;
#   * a release with no kiosk binary says so and changes nothing;
#   * the staged payload commit actually calls the validator, and its chmod
#     covers dashgo-kiosk*.
#
# The four validator functions are extracted from installer/install.sh and run in
# a temp $BIN_DIR. No root, no network, no install.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
INSTALLER="${1:-$ROOT/../installer/install.sh}"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }
[ -f "$INSTALLER" ] || fail "installer not found: $INSTALLER"
command -v python3 >/dev/null 2>&1 || fail 'python3 is required'

# The source contract first: the commit path must validate and chmod the kiosk.
grep -Fq 'native_kiosk_validate || true' "$INSTALLER" || fail 'install_release_payload never validates the native kiosk'
grep -Fq '"$DASH/bin"/dashgo-kiosk*' "$INSTALLER" || fail 'the payload chmod does not cover dashgo-kiosk'
grep -Fq 'dashgo-kiosk-linux-' "$INSTALLER" || fail 'the installer does not know the per-arch kiosk name'
# The Builder instructions are the other half of that contract: a release kit that
# does not put the kiosk in the asset makes every 2.x install refuse to commit.
RELEASING="$ROOT/../RELEASING.md"
[ -f "$RELEASING" ] || fail 'RELEASING.md is missing'
grep -Fq 'kioskRuntime' "$RELEASING" || fail 'RELEASING.md does not require the kioskRuntime declaration'
grep -Fq 'bin/dashgo-kiosk-linux-amd64' "$RELEASING" || fail 'RELEASING.md does not list the per-arch kiosk binaries'
grep -Fq 'kiosk-data/visual/styles_' "$RELEASING" || fail 'RELEASING.md does not list the kiosk style tables'

for fn in native_kiosk_goarch native_kiosk_elf_machine native_kiosk_host_can_exec native_kiosk_validate manifest_kiosk_runtime_problem; do
  awk -v name="$fn" '
    $0 == name "(){" { f=1 }
    f { print }
    f && /^}$/ { exit }
  ' "$INSTALLER" > "$TMP/$fn.sh"
  [ -s "$TMP/$fn.sh" ] || fail "cannot extract $fn from the installer"
done
# shellcheck disable=SC1090
. "$TMP/native_kiosk_goarch.sh"
. "$TMP/native_kiosk_elf_machine.sh"
. "$TMP/native_kiosk_host_can_exec.sh"
. "$TMP/native_kiosk_validate.sh"
. "$TMP/manifest_kiosk_runtime_problem.sh"

ok(){ printf 'ok: %s\n' "$*" >> "$TMP/out"; }
warn(){ printf 'warn: %s\n' "$*" >> "$TMP/out"; }

elf(){  # path machine
  python3 - "$1" "$2" <<'PY'
import struct, sys
path, machine = sys.argv[1], int(sys.argv[2])
with open(path, "wb") as f:
    f.write(b"\x7fELF" + bytes([2, 1, 1, 0]) + b"\x00" * 8)
    f.write(struct.pack("<H", 2))
    f.write(struct.pack("<H", machine))
    f.write(b"\x00" * 32)
PY
}

host_machine(){  # the machine number THIS host runs
  case "$(uname -m)" in
    x86_64|amd64) printf '62\n' ;;
    i?86) printf '3\n' ;;
    aarch64|arm64) printf '183\n' ;;
    armv7l|armv8l|armv6l) printf '40\n' ;;
    *) printf '62\n' ;;
  esac
}
foreign_machine(){
  case "$(host_machine)" in
    62) printf '183\n' ;;
    *) printf '62\n' ;;
  esac
}

case_run(){  # name
  BIN_DIR="$TMP/$1/bin"; mkdir -p "$BIN_DIR"; : > "$TMP/out"
}

# 1. Foreign-arch binary: quarantined, warned, not left in place.
case_run foreign
elf "$BIN_DIR/dashgo-kiosk" "$(foreign_machine)"; chmod +x "$BIN_DIR/dashgo-kiosk"
native_kiosk_validate
[ ! -e "$BIN_DIR/dashgo-kiosk" ] || fail 'a foreign-arch kiosk binary was left in place'
[ -f "$BIN_DIR/.native-kiosk-quarantine/dashgo-kiosk" ] || fail 'the foreign-arch binary was not quarantined'
grep -Fq 'built for another CPU' "$TMP/out" || fail 'the quarantine was not reported'
printf 'PASS: a foreign-arch kiosk binary is quarantined\n'

# 2. Host-arch binary: kept, exec bit applied.
case_run host
elf "$BIN_DIR/dashgo-kiosk" "$(host_machine)"; chmod 0644 "$BIN_DIR/dashgo-kiosk"
native_kiosk_validate
[ -x "$BIN_DIR/dashgo-kiosk" ] || fail 'the host-arch binary was not made executable'
grep -Fq 'native kiosk binary for this device is installed' "$TMP/out" || fail 'the installed binary was not reported'
printf 'PASS: a host-arch kiosk binary is kept and made executable\n'

# 3. Selector script: kept (exec decides which target it runs).
case_run selector
printf '#!/bin/sh\nexec "$(dirname "$0")/dashgo-kiosk-linux-amd64" "$@"\n' > "$BIN_DIR/dashgo-kiosk"
native_kiosk_validate
[ -x "$BIN_DIR/dashgo-kiosk" ] || fail 'the selector script was not made executable'
grep -Fq 'native kiosk selector is installed' "$TMP/out" || fail 'the selector was not reported'
printf 'PASS: a selector script is kept\n'

# 4. No kiosk binary at all: nothing changes, and the web runtime stays selected.
case_run absent
native_kiosk_validate
grep -Fq 'carries no native kiosk binary' "$TMP/out" || fail 'a payload without a kiosk binary was not reported'
[ -z "$(ls -A "$BIN_DIR")" ] || fail 'the validator created files in an empty bin dir'
printf 'PASS: a payload with no kiosk binary is reported and left alone\n'

# --- 5. 2.0.0 manifest declaration, proven against the v1.5.26 reader --------
# The device upgrades 1.5.26 -> 2.0.0 with the installer/updater already on it.
# That code is replayed verbatim below (git show v1.5.26:installer/install.sh):
# it reads only `version` and the path/sha256 pairs, so an added
# `kioskRuntime` key and the unchanged `runtime: "go"` must be invisible to it.
# The 2.0.0 reader, on the other hand, must fail closed without the declaration.
grep -Fq 'manifest_kiosk_runtime_require "$manifest_file" "$src" "$version"' "$INSTALLER" ||
  fail 'the payload commit does not check the native kiosk declaration'
grep -Fq 'manifest_kiosk_runtime_require "$DASH/manifest.json" "$DASH" "$version"' "$INSTALLER" ||
  fail 'the post-install integrity check does not re-check the declaration'
grep -Fq 'kioskRuntime' "$INSTALLER" || fail 'the installer does not know the kioskRuntime declaration'

cat > "$TMP/v1526-reader.sh" <<'V1526_READER'
# Verbatim from v1.5.26 installer/install.sh (bootstrap manifest reader).
json_field_shell(){
  local file="$1" field="$2" raw group key
  raw="$(tr -d '\n\r' < "$file" 2>/dev/null || true)"
  [ -n "$raw" ] || return 1
  case "$field" in
    assets.release.*) group='release'; key="${field#assets.release.}" ;;
    assets.checksums.*) group='checksums'; key="${field#assets.checksums.}" ;;
    *) group=''; key="$field" ;;
  esac
  if [ -n "$group" ]; then
    raw="$(printf '%s' "$raw" | sed -nE 's/.*"'"$group"'"[[:space:]]*:[[:space:]]*\\{([^}]*)\\}.*/\\1/p')"
  fi
  case "$key" in
    immutable) printf '%s' "$raw" | sed -nE 's/.*"immutable"[[:space:]]*:[[:space:]]*(true|false).*/\1/p' | head -n1 ;;
    *) printf '%s' "$raw" | sed -nE 's/.*"'"$key"'"[[:space:]]*:[[:space:]]*"([^"]*)".*/\1/p' | head -n1 ;;
  esac
}
manifest_entries_shell(){
  awk '
    /"path"[[:space:]]*:/ { path=$0; sub(/.*"path"[[:space:]]*:[[:space:]]*"/, "", path); sub(/".*/, "", path) }
    /"sha256"[[:space:]]*:/ { hash=$0; sub(/.*"sha256"[[:space:]]*:[[:space:]]*"/, "", hash); sub(/".*/, "", hash) }
    /}[[:space:]]*,?[[:space:]]*$/ { if (path != "" || hash != "") { if (path != "" && hash != "") print path "\t" hash; path=""; hash="" } }
  ' "$1"
}
manifest_verify_shell(){
  local manifest="$1" root="$2" version="$3" target_bin="$4" path expected actual saw=0
  [ "$(json_field_shell "$manifest" version 2>/dev/null || true)" = "$version" ] || return 1
  while IFS=$'\t' read -r path expected; do
    [ -n "$path" ] && [ -n "$expected" ] || return 1
    case "$path" in /*|*'..'*|*$'\n'*|*$'\r'*) return 1;; esac
    [ -f "$root/$path" ] || return 1
    saw=1
    case "$path" in
      manifest.json) continue;;
      bin/dashboard-control-server-linux-*) [ -n "$target_bin" ] && [ "$path" != "$target_bin" ] && continue;;
    esac
    actual="$(sha256sum "$root/$path" 2>/dev/null | awk '{print $1}')" || return 1
    [ "$actual" = "$expected" ] || return 1
  done < <(manifest_entries_shell "$manifest")
  [ "$saw" = 1 ]
}
V1526_READER
# shellcheck disable=SC1090
. "$TMP/v1526-reader.sh"

REL="$TMP/release"
mkdir -p "$REL/bin" "$REL/kiosk-data/themes" "$REL/kiosk-data/visual"
printf '<!doctype html>\n' > "$REL/index.html"
printf '#!/bin/sh\nexec "$(dirname "$0")/dashgo-kiosk-linux-amd64" "$@"\n' > "$REL/bin/dashgo-kiosk"
printf 'kiosk-binary-placeholder\n' > "$REL/bin/dashgo-kiosk-linux-amd64"
printf '{}\n' > "$REL/kiosk-data/themes/basic_palette.json"
printf '{}\n' > "$REL/kiosk-data/visual/styles_1920x1080.json"
chmod +x "$REL/bin/dashgo-kiosk" "$REL/bin/dashgo-kiosk-linux-amd64"
python3 - "$REL" <<'PY_MANIFEST'
import hashlib, json, os, sys
root = sys.argv[1]
files = []
for dirpath, _, names in os.walk(root):
    for name in names:
        path = os.path.join(dirpath, name)
        rel = os.path.relpath(path, root).replace(os.sep, '/')
        if rel == 'manifest.json':
            continue
        data = open(path, 'rb').read()
        files.append({'path': rel, 'sha256': hashlib.sha256(data).hexdigest(), 'size': len(data)})
files.sort(key=lambda item: item['path'])
manifest = {'app': 'dash-go', 'displayName': 'Dash-Go', 'runtime': 'go',
            'kioskRuntime': 'native', 'schema': 1, 'version': '2.0.0', 'files': files}
with open(os.path.join(root, 'manifest.json'), 'w', encoding='utf-8') as handle:
    json.dump(manifest, handle, indent=2)
    handle.write('\n')
PY_MANIFEST
MAN="$REL/manifest.json"
manifest_verify_shell "$MAN" "$REL" "2.0.0" "" ||
  fail 'the v1.5.26 installer reader rejects the new 2.0.0 manifest'
printf 'PASS: the v1.5.26 installer reader accepts the new 2.0.0 manifest unchanged\n'
[ -z "$(manifest_kiosk_runtime_problem "$MAN" "$REL" 2.0.0)" ] ||
  fail "the 2.0.0 check rejects a complete declared manifest: $(manifest_kiosk_runtime_problem "$MAN" "$REL" 2.0.0)"
printf 'PASS: the 2.0.0 installer check accepts the declared manifest\n'
[ -z "$(manifest_kiosk_runtime_problem "$MAN" "$REL" 1.5.26)" ] ||
  fail 'the 2.0.0 check rejects an unrelated 1.5.x manifest'
printf 'PASS: a 1.5.x manifest (no declaration) is still accepted\n'

python3 - "$MAN" <<'PY_STRIP'
import json, sys
path = sys.argv[1]
data = json.load(open(path, encoding='utf-8'))
data.pop('kioskRuntime', None)
with open(path, 'w', encoding='utf-8') as handle:
    json.dump(data, handle, indent=2)
    handle.write('\n')
PY_STRIP
PROBLEM="$(manifest_kiosk_runtime_problem "$MAN" "$REL" 2.0.0)"
[ -n "$PROBLEM" ] || fail 'a 2.0.0 manifest without kioskRuntime was accepted'
printf '%s' "$PROBLEM" | grep -Fq 'kioskRuntime' || fail "the refusal does not name kioskRuntime: $PROBLEM"
printf 'PASS: a 2.0.0 manifest without the declaration fails closed (%s)\n' "$PROBLEM"
# The old reader is deliberately blind to the declaration: it still accepts the
# stripped manifest, which is exactly why the *new* code has to enforce it.
manifest_verify_shell "$MAN" "$REL" "2.0.0" "" ||
  fail 'the v1.5.26 reader unexpectedly rejected a 2.0.0 manifest without the declaration'
printf 'PASS: the v1.5.26 reader is tolerant (so 2.0.0 must enforce the declaration itself)\n'

# --- 6. The update's display recycle must find the SHIPPED process shape ------
# `bin/dashgo-kiosk` is a selector that execs `dashgo-kiosk-linux-<arch>`; after
# that exec the kernel reports the longer name and `comm` is truncated to 15
# characters ("dashgo-kiosk-li"). A comm/exact-name match finds nothing, so an
# update would neither recycle the native display nor tell the verifier it is
# alive. Prove the matcher against a real process tree.
for fn in dashboard_kiosk_pids dashboard_native_pids; do
  awk -v name="$fn" '
    $0 == name "(){" { f=1 }
    f { print }
    f && /^}$/ { exit }
  ' "$INSTALLER" > "$TMP/$fn.sh"
  [ -s "$TMP/$fn.sh" ] || fail "cannot extract $fn from the installer"
done
# shellcheck disable=SC1090
. "$TMP/dashboard_kiosk_pids.sh"
. "$TMP/dashboard_native_pids.sh"

DASH="$TMP/dash"; mkdir -p "$DASH/bin"
cp /bin/sh "$DASH/bin/dashgo-kiosk-linux-amd64"; chmod +x "$DASH/bin/dashgo-kiosk-linux-amd64"
cat > "$DASH/bin/dashgo-kiosk" <<'EOSEL'
#!/bin/sh
exec "$(dirname "$0")/dashgo-kiosk-linux-amd64" "$@"
EOSEL
chmod +x "$DASH/bin/dashgo-kiosk"
# The fixture loops like the launcher does: a child whose argv carries `run`,
# kept alive by /bin/sh (the stand-in binary) for the duration of the check.
cat > "$DASH/kiosk.sh" <<'EOKIOSK'
#!/bin/bash
"$(dirname "$0")/bin/dashgo-kiosk-linux-amd64" -c 'sleep 60' run --port 8090 &
wait
EOKIOSK
chmod +x "$DASH/kiosk.sh"
bash "$DASH/kiosk.sh" >/dev/null 2>&1 &
fake_loop=$!
native_pid=""
for _ in $(seq 1 40); do
  loop_pid="$(pgrep -f "$DASH/kiosk.sh" 2>/dev/null | head -1 || true)"
  [ -n "$loop_pid" ] || { sleep 0.1; continue; }
  native_pid="$(pgrep -P "$loop_pid" 2>/dev/null | head -1 || true)"
  [ -n "$native_pid" ] && break
  sleep 0.1
done
[ -n "$native_pid" ] || { kill "$fake_loop" 2>/dev/null; fail 'fixture kiosk loop did not start a native child'; }
[ "$(cat "/proc/$native_pid/comm" 2>/dev/null)" = "dashgo-kiosk-li" ] || {
  kill "$fake_loop" 2>/dev/null
  fail 'fixture child is not named like the shipped selector (comm truncation changed?)'
}
found="$(dashboard_native_pids | tr '\n' ' ')"
kill "$fake_loop" 2>/dev/null; wait "$fake_loop" 2>/dev/null || true
[ "$found" = "$native_pid " ] || fail "dashboard_native_pids missed the selector-launched display (found: '$found', want: '$native_pid')"
printf 'PASS: the update recognises a selector-launched native display (pid %s)\n' "$native_pid"

# --- 7. ONE per-arch naming: installer quarantine, launcher, RELEASING.md -----
# The installer quarantines `dashgo-kiosk-linux-<goarch>` and the manifest check
# accepts only that spelling, so the launcher (and Doctor, which mirrors it) must
# resolve the very same file name from `uname -m`. A `dashgo-kiosk-<uname -m>`
# resolver silently finds nothing on every released payload.
LIB="$ROOT/bin/dashboard-kiosk-lib.sh"
[ -f "$LIB" ] || fail 'app/bin/dashboard-kiosk-lib.sh is missing'
awk '
  $0 == "kiosk_release_arch(){" { f=1 }
  f { print }
  f && /^}$/ { exit }
' "$LIB" > "$TMP/kiosk_release_arch.sh"
[ -s "$TMP/kiosk_release_arch.sh" ] || fail 'cannot extract kiosk_release_arch from the launcher library'
# shellcheck disable=SC1090
. "$TMP/kiosk_release_arch.sh"
REAL_UNAME="$(command -v uname)"
machine_path(){  # machine -> a PATH dir whose uname -m prints machine
  local machine="$1" dir="$TMP/uname-$1"
  mkdir -p "$dir"
  {
    printf '#!/bin/sh\n'
    printf 'case "${1:-}" in\n  -m) printf "%%s\\n" "%s" ;;\n  *) exec "%s" "$@" ;;\nesac\n' "$machine" "$REAL_UNAME"
  } > "$dir/uname"
  chmod +x "$dir/uname"
  printf '%s\n' "$dir"
}
for machine in x86_64 amd64 aarch64 arm64 armv7l armv8l armv6l i386 i486 i586 i686; do
  dir="$(machine_path "$machine")"
  installer_arch="$(PATH="$dir:$PATH" bash -c "$(declare -f native_kiosk_goarch); native_kiosk_goarch")"
  launcher_arch="$(PATH="$dir:$PATH" bash -c "$(declare -f kiosk_release_arch); kiosk_release_arch")"
  [ -n "$installer_arch" ] || fail "the installer cannot name a kiosk asset for uname -m $machine"
  [ "$installer_arch" = "$launcher_arch" ] ||
    fail "uname -m $machine: the installer wants '$installer_arch' but the launcher looks for '$launcher_arch'"
  grep -Fq "bin/dashgo-kiosk-linux-$installer_arch" "$RELEASING" ||
    fail "RELEASING.md does not list bin/dashgo-kiosk-linux-$installer_arch"
done
printf 'PASS: installer, launcher, and RELEASING.md agree on one per-arch kiosk asset name\n'

printf 'PASS: installer native-kiosk validation (arch, exec bit, selector, absent, manifest declaration)\n'
