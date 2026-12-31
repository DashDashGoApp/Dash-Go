#!/usr/bin/env bash
# An administrator's own unattended-upgrades policy is a decision, not a failed
# install step, and a finished install must not end with "Install stopped".
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALLER="$ROOT/../installer/install.sh"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fail(){ echo "FAIL: $*" >&2; exit 1; }
take(){ awk -v fn="^$1\\\\(\\\\)" '$0 ~ fn {t=1} t{print} t&&/^}/{exit}' "$INSTALLER"; }

{ take configure_security_maintenance; take ensure_security_maintenance_once; } > "$TMP/policy.sh"
mkdir -p "$TMP/root/etc/apt/apt.conf.d"
printf 'Unattended-Upgrade::Origins-Pattern {\n  "origin=Debian";\n};\n' > "$TMP/root/etc/apt/apt.conf.d/60owner-updates"
cat > "$TMP/run.sh" <<'EOS'
ok(){ printf 'OK: %s\n' "$*"; }; warn(){ printf 'WARN: %s\n' "$*"; }
source "$HELPER"
source_security_maintenance_helper(){ return 0; }
dashboard_security_maintenance_supported(){ return 0; }
security_maintenance_sudo(){ echo 'TOUCHED SYSTEM'; return 1; }
SECURITY_MAINTENANCE_ATTEMPTED=0; SECURITY_MAINTENANCE_RESULT=""
source "$1"
ensure_security_maintenance_once "$2" || exit 1
ensure_security_maintenance_once "$2"
EOS
run(){ env HELPER="$ROOT/bin/dashboard-security-maintenance.sh" DASHGO_APT_ROOT="$TMP/root" bash "$TMP/run.sh" "$TMP/policy.sh" "$1" 2>&1; }
for reason in install system update; do
  out="$(run "$reason")" || fail "$reason reports the owner policy as a failure: $out"
  case "$out" in *60owner-updates*'left them unchanged'*) ;; *) fail "$reason does not name the owner policy: $out";; esac
  case "$out" in *WARN*|*TOUCHED*) fail "$reason warned about or touched the owner policy: $out";; esac
done
if out="$(run repair)"; then fail 'an explicit repair must say its policy was not applied'; fi
case "$out" in *'will not overwrite it'*) ;; *) fail "repair gave no reason: $out";; esac

take installer_exit_summary > "$TMP/exit.sh"
cat > "$TMP/exit-run.sh" <<'EOS'
warn(){ printf '%s\n' "$*"; }; stop_sudo_keepalive(){ :; }
INTERACTIVE_INSTALLER=1; INSTALLER_INTERRUPTED=0; INSTALLER_STAGE='step 7/7: x'
source "$1"
trap installer_exit_summary EXIT
[ "$2" = finished ] && INSTALLER_RECAP_SHOWN=1
exit 1
EOS
out="$(bash "$TMP/exit-run.sh" "$TMP/exit.sh" early)" && fail 'an early failure must exit non-zero'
case "$out" in *'Install stopped at step 7/7'*) ;; *) fail 'an early failure lost its reminder';; esac
out="$(bash "$TMP/exit-run.sh" "$TMP/exit.sh" finished)" && fail 'a finished install with failed steps must exit non-zero'
[ -z "$out" ] || fail "a finished install still says it stopped: $out"
recap="$(grep -n '^INSTALLER_RECAP_SHOWN=1' "$INSTALLER" | cut -d: -f1)"
summary="$(grep -n 'skipped or failed step(s):' "$INSTALLER" | cut -d: -f1)"
[ -n "$recap" ] && [ "$recap" -gt "$summary" ] || fail 'the recap flag is not set after the recap'

echo 'PASS: an administrator-owned update policy is respected without a failed step, and finished installs do not say they stopped'
