#!/usr/bin/env bash
# "sudo -v" asks for a password unless EVERY matching sudoers entry is NOPASSWD,
# so an account that never needs a password could not install. Uses a fake sudo.
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALLER="$ROOT/../installer/install.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fail(){ echo "FAIL: $*" >&2; exit 1; }
mkdir "$TMP/bin"
cat > "$TMP/bin/sudo" <<'EOS'
#!/usr/bin/env bash
printf '%s\n' "$*" >> "$SUDO_LOG"
case "$SUDO_MODE:$*" in
  nopasswd:*-v*) exit 1 ;;            # would prompt: verifypw=all
  nopasswd:*) exit 0 ;;
  cached:"-k -n true") exit 1 ;;      # a password is needed once the cache is ignored
  cached:*) exit 0 ;;
  password:*-n*) exit 1 ;;
  password:-v) exit 0 ;;              # the user typed it
  *) exit 1 ;;
esac
EOS
chmod +x "$TMP/bin/sudo"
export PATH="$TMP/bin:$PATH" SUDO_LOG="$TMP/log"
{
  awk '/^sudo_authorize\(\)/{t=1} t{print} t&&/^}/{exit}' "$INSTALLER"
  for fn in stop_sudo_keepalive start_sudo_keepalive remove_require_sudo repair_prepare_root_access; do
    awk -v fn="^$fn\\\\(\\\\)" '$0 ~ fn {t=1} t{print} t&&/^}/{exit}' "$INSTALLER"
  done
} > "$TMP/functions.sh"
cat > "$TMP/run.sh" <<'EOS'
warn(){ printf 'WARN: %s\n' "$*"; }; repair_log(){ :; }; repair_add_warning(){ warn "$*"; }
SUDO=sudo; SUDO_KEEPALIVE_PID=""; REPAIR_SYSTEM=1; REPAIR_SYSTEM_ROOT=0
source "$1"
start_sudo_keepalive || exit 11
[ -n "$SUDO_KEEPALIVE_PID" ] && echo keepalive
stop_sudo_keepalive
remove_require_sudo || exit 12
repair_prepare_root_access || exit 13
[ "$REPAIR_SYSTEM_ROOT" = 1 ] || exit 14
EOS
run(){ : > "$SUDO_LOG"; SUDO_MODE="$1" bash "$TMP/run.sh" "$TMP/functions.sh" 2>&1; }

out="$(run nopasswd)" || fail "a NOPASSWD account was refused: $out"
[ -z "$out" ] || fail "a NOPASSWD account needs no keepalive or warning: $out"
! grep -q -- '-v' "$SUDO_LOG" || fail 'a NOPASSWD account was asked to validate a password'
[ "$(run cached)" = keepalive ] || fail 'a cached password must be kept alive'
[ "$(run password)" = keepalive ] || fail 'a typed password must be kept alive'
grep -qx -- '-v' "$SUDO_LOG" || fail 'an account that needs a password was never asked'
if out="$(run denied)"; then fail 'an account without sudo was accepted'; fi

echo 'PASS: passwordless sudo installs, removes, and repairs without a password prompt'
