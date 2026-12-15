#!/usr/bin/env bash
# Keep the build/test gate discoverable and release-blocking rather than an
# undocumented one-off. The source archive must carry its runner and the
# maintainer instruction together. Since 2.0.0 the local runner IS the release
# gate: RELEASING.md says so, and it must not require a GitHub Actions workflow
# the repository does not ship (it once named `.github/workflows/verify.yml`,
# which never existed, so this contract could not pass).
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
REPO="$(CDPATH= cd -- "$ROOT/.." && pwd)"
RUNNER="$ROOT/tests/run-all.sh"
RELEASING="$REPO/RELEASING.md"
for file in "$RUNNER" "$RELEASING"; do
  [ -f "$file" ] || { echo "FAIL: missing release gate component: $file" >&2; exit 1; }
done
bash -n "$RUNNER"
need(){ grep -Fq -- "$2" "$1" || { echo "FAIL: missing $3" >&2; exit 1; }; }
need "$RUNNER" 'GOFMT_BIN' 'gofmt gate'
need "$RUNNER" 'mod verify' 'Go module verification'
need "$RUNNER" 'vet ./...' 'Go vet gate'
need "$RUNNER" 'test -count=1 ./...' 'Go test gate'
need "$RUNNER" 'shellcheck' 'shellcheck gate'
need "$RUNNER" 'SHELLCHECK_REQUIRED_VERSION="0.9.0"' 'pinned ShellCheck version'
need "$RUNNER" 'cd "$APP_ROOT"' 'repository-root working-directory normalization'
need "$RUNNER" '--severity=error' 'ShellCheck release-blocking severity policy'
need "$RUNNER" "-name '*-smoke.sh'" 'shell smoke discovery'
need "$RUNNER" "-name '*-smoke.mjs'" 'Node smoke discovery'
need "$RELEASING" 'app/tests/run-all.sh' 'release checklist gate requirement'
need "$RELEASING" 'This local gate IS the release gate' 'local gate is the release gate'
need "$RELEASING" 'ShellCheck 0.9.0' 'release checklist ShellCheck policy'
need "$RELEASING" '--bootstrap-selector-integrity' 'beta.6 bridge release instruction'
if grep -Fq '.github/workflows/' "$RELEASING" && [ ! -d "$REPO/.github/workflows" ]; then
  echo 'FAIL: RELEASING.md requires a GitHub workflow the repository does not ship' >&2
  exit 1
fi
printf '%s\n' 'PASS: the local release gate and the beta.6 migration requirement remain release-documentation contracts'
