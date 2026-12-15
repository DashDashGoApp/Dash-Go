#!/usr/bin/env bash
# 2.0.1 retired Microsoft To Do sync (Microsoft retires the To Do apps on
# 2027-06-30). The installer must no longer offer Microsoft sign-in, an Entra
# app registration or an Azure CLI install, must not back up or restore the
# old Microsoft token file, and the server must no longer accept the
# installer's Microsoft settings CLI.
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
INSTALL="$ROOT/../installer/install.sh"
SERVER="$ROOT/cmd/dashboard-control-server"
[ -f "$INSTALL" ] || { echo "FAIL: installer missing: $INSTALL" >&2; exit 1; }
bash -n "$INSTALL"
for retired in \
  'OPT_TODO' 'DO_APP_SETUP' 'configure_app_setup' 'valid_microsoft_client_id' 'write_todo_app_settings' \
  'todo_azure_cli' 'install_azure_cli_for_todo_registration' 'register_todo_private_app_with_azure_cli' \
  'write_todo_app_registration_guide' 'Dash-Go_Microsoft_To_Do_Setup.txt' '--installer-todo-settings' \
  'packages.microsoft.com' 'az ad app create' 'az login' '.dashboard-todo.json' 'Microsoft To Do'; do
  if grep -Fq -- "$retired" "$INSTALL"; then
    echo "FAIL: installer still carries retired Microsoft To Do setup: $retired" >&2
    exit 1
  fi
done
if grep -RFq -- '--installer-todo-settings' "$SERVER"/*.go; then
  echo 'FAIL: the server still accepts the retired --installer-todo-settings CLI' >&2
  exit 1
fi
grep -Fq 'a.retireTodoMicrosoftSync()' "$SERVER/main.go" || {
  echo 'FAIL: server start no longer retires leftover Microsoft To Do state' >&2
  exit 1
}
printf 'PASS: installer offers no Microsoft To Do setup and the server retires leftover Microsoft state at start\n'
