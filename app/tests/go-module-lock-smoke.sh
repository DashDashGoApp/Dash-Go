#!/usr/bin/env bash
# Release-blocking reviewed-dependency inventory contract. This stays offline
# so it can run with normal source checks. The pinned `go mod tidy -diff`
# gate is authoritative for the lock. The release SBOM is narrower: it derives
# authenticated runtime dependencies from matching build metadata in all five
# released Linux binaries, so graph-only and upstream test modules are never
# promoted into runtime DEPENDS_ON relationships merely because they exist.
set -euo pipefail

ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
MOD="$ROOT/go.mod"
SUM="$ROOT/go.sum"
NOTICES="$ROOT/../THIRD_PARTY_NOTICES.md"
LICENSES="$ROOT/../third_party_licenses"
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }
need_line(){ grep -Fqx -- "$2" "$1" || fail "missing exact dependency lock: $2"; }
need_notice(){ grep -Fq -- "| \`$1\` | \`$2\` | $3 |" "$NOTICES" || fail "THIRD_PARTY_NOTICES.md does not cover $1 $2 as $3"; }
need_file(){ [ -s "$1" ] || fail "required third-party license text is missing or empty: ${1#$ROOT/../}"; }

[ -s "$SUM" ] || fail 'go.sum must be present and non-empty in every source handoff'
need_line "$MOD" 'require github.com/unraid/apprise-go v0.4.1'

# Apprise-Go must remain a tagged module dependency, never a moving branch,
# a local path override, or an unchecked replacement.
if grep -Eq '^[[:space:]]*replace[[:space:]].*github\.com/unraid/apprise-go|^[[:space:]]*github\.com/unraid/apprise-go[[:space:]].*=>' "$MOD"; then
  fail 'Apprise-Go must not be replaced by a local path, branch, or alternate module'
fi
if grep -Eq 'github\.com/unraid/apprise-go[[:space:]]+v?(main|master|head|latest|dev)([[:space:]]|$)' "$MOD"; then
  fail 'Apprise-Go must use the exact reviewed v0.4.1 tag'
fi

need_line "$SUM" 'github.com/unraid/apprise-go v0.4.1 h1:D+wjhADuoESwjPyUwY9y+PbZHI67T3s0/Tsrt+wyuU8='
need_line "$SUM" 'github.com/unraid/apprise-go v0.4.1/go.mod h1:iX7pmg7XAKMeqcrZZ6FbTuIV+Z/p5TIB3RmNmJycc/g='
need_line "$SUM" 'github.com/gomarkdown/markdown v0.0.0-20261124143954-1814b856890d h1:TNmJpszOE9CvuUDlgmImqL+nCH75TCmY0GrSPA0/gEw='

# Generated browser-bundle minification is part of the compiled server's asset
# generator. Keep both the direct minifier and its parser dependency pinned,
# authenticated, noticed, and free of local replacements.
need_line "$MOD" 'require github.com/tdewolff/minify/v2 v2.24.13'
for module in github.com/tdewolff/minify/v2 github.com/tdewolff/parse/v2; do
  escaped_module=${module//./\.}
  if grep -Eq "^[[:space:]]*replace[[:space:]].*${escaped_module}|^[[:space:]]*${escaped_module}[[:space:]].*=>" "$MOD"; then
    fail "${module} must not be replaced by a local or alternate module"
  fi
done
need_line "$SUM" 'github.com/tdewolff/minify/v2 v2.24.13 h1:xrcF7gKDnUszseEY9WX9mUlZII2v2Go/QAcAwRASw58='
need_line "$SUM" 'github.com/tdewolff/minify/v2 v2.24.13/go.mod h1:emvwoYeIl8bfAKqRU5ww95LX9Gpggpqv/naal9a8Yq0='
need_line "$SUM" 'github.com/tdewolff/parse/v2 v2.8.12 h1:5BBjfaCv482v3nltlS0u6wH1xJaxjR6ofDrWttNvROg='
need_line "$SUM" 'github.com/tdewolff/parse/v2 v2.8.12/go.mod h1:Hwlni2tiVNKyzR1o6nUs4FOF07URA+JLBLd6dlIXYqo='
need_line "$SUM" 'github.com/tdewolff/test v1.0.11/go.mod h1:XPuWBzvdUzhCuxWO1ojpXsyzsA5bFoS3tO/Q3kFuTG8='
need_line "$SUM" 'github.com/tdewolff/test v1.0.12 h1:7F21DqIajswxuche0geHdrUZRCWE4oko4b7bcmkkrxk='
need_line "$SUM" 'github.com/tdewolff/test v1.0.12/go.mod h1:XPuWBzvdUzhCuxWO1ojpXsyzsA5bFoS3tO/Q3kFuTG8='
if grep -Fq '| `github.com/tdewolff/test` |' "$NOTICES"; then
  fail 'the upstream minifier test helper is graph-only and must not be promoted into release notices or runtime SBOM dependencies'
fi
need_notice 'github.com/tdewolff/minify/v2' 'v2.24.13' 'MIT'
need_notice 'github.com/tdewolff/parse/v2' 'v2.8.12' 'MIT'

# Only modules required by the app's imported package graph remain explicit.
# Do not retain a stale indirect requirement merely because it also appears in
# the broader module metadata graph; `go mod tidy -diff` blocks that drift.
for spec in \
  'golang.org/x/net v0.64.0 BSD 3-Clause' \
  'golang.org/x/crypto v0.60.0 BSD 3-Clause'; do
  module=${spec%% *}
  rest=${spec#* }
  version=${rest%% *}
  license=${rest#* }
  escaped_module=${module//./\.}
  escaped_version=${version//./\.}
  grep -Eq "^[[:space:]]*${escaped_module}[[:space:]]+${escaped_version}[[:space:]]+//[[:space:]]+indirect[[:space:]]*$" "$MOD" || fail "${module} must be selected at exact reviewed ${version}"
  if grep -Eq "^[[:space:]]*replace[[:space:]].*${escaped_module}|^[[:space:]]*${escaped_module}[[:space:]].*=>" "$MOD"; then
    fail "${module} must not be replaced by a local or alternate module"
  fi
  need_notice "$module" "$version" "$license"
done

# Keep this broader reviewed source/module-graph inventory and its license texts
# in the public handoff. The builder emits only the subset actually linked into
# all five release binaries as SPDX runtime dependencies.
for spec in \
  'github.com/unraid/apprise-go|v0.4.1|BSD 2-Clause' \
  'github.com/Azure/go-amqp|v1.7.0|MIT' \
  'github.com/ProtonMail/go-crypto|v1.5.2|BSD 3-Clause' \
  'github.com/cloudflare/circl|v1.6.5|BSD 3-Clause' \
  'github.com/gomarkdown/markdown|v0.0.0-20261124143954-1814b856890d|BSD 2-Clause' \
  'github.com/rabbitmq/amqp091-go|v1.17.0|BSD 2-Clause' \
  'golang.org/x/crypto|v0.60.0|BSD 3-Clause' \
  'golang.org/x/mod|v0.42.0|BSD 3-Clause' \
  'golang.org/x/net|v0.64.0|BSD 3-Clause' \
  'golang.org/x/sync|v0.25.0|BSD 3-Clause' \
  'golang.org/x/sys|v0.50.0|BSD 3-Clause' \
  'golang.org/x/text|v0.44.0|BSD 3-Clause' \
  'golang.org/x/tools|v0.52.0|BSD 3-Clause' \
  'gopkg.in/yaml.v3|v3.0.1|MIT AND Apache-2.0' \
  'mellium.im/reader|v0.1.0|BSD 2-Clause' \
  'mellium.im/sasl|v0.3.2|BSD 2-Clause' \
  'mellium.im/xmlstream|v0.15.4|BSD 2-Clause' \
  'mellium.im/xmpp|v0.23.0|BSD 2-Clause'; do
  IFS='|' read -r module version license <<< "$spec"
  need_notice "$module" "$version" "$license"
done
for license in BSD-2-Clause.txt BSD-3-Clause.txt MIT.txt Apache-2.0.txt OFL-1.1.txt; do
  need_file "$LICENSES/$license"
done

if grep -Fq 'golang.org/x/net v0.54.0' "$MOD" "$SUM"; then
  fail 'vulnerable golang.org/x/net v0.54.0 lock residue must not remain'
fi
if grep -Fq 'golang.org/x/crypto v0.51.0' "$MOD" "$SUM"; then
  fail 'vulnerable golang.org/x/crypto v0.51.0 lock residue must not remain'
fi
if grep -Fq 'github.com/unraid/apprise-go v0.2.6' "$MOD" "$SUM"; then
  fail 'superseded Apprise-Go v0.2.6 lock residue must not remain'
fi
need_line "$SUM" 'golang.org/x/crypto v0.60.0 h1:ZZMKc4TJTB73XU6H3cfAlI5bOWTnn47DUwAop52Vv/I='
need_line "$SUM" 'golang.org/x/crypto v0.60.0/go.mod h1:NhOHI5RBk/SM9yMD4GtHS6kNo+dnvAWYDXffMinM6+U='
need_line "$SUM" 'golang.org/x/net v0.64.0 h1:53ifrhEzp+ONK30skBCpjs0ucZyn/eIpWUhqQQjrFNM='
need_line "$SUM" 'golang.org/x/net v0.64.0/go.mod h1:gOcQcV4PHo2QhD63hJ2d6hB5KrznRWNqYXmFsfIVSWc='

printf 'PASS: reviewed Go dependency notices and tidy Go dependency locks are present; the builder will verify the linked release-binary graph\n'
