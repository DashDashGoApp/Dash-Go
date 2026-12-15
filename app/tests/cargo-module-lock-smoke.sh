#!/usr/bin/env bash
# Release-blocking reviewed-crate inventory contract for the Rust kiosk
# (app/kiosk, Dash-Go 2.0.0). Offline and cargo-free so it runs with the
# normal source checks, mirroring go-module-lock-smoke.sh. The Builder's
# pinned cargo-audit/cargo-deny gates are authoritative for advisories,
# licenses and sources; this smoke pins the reviewed lock itself: every
# Cargo.lock package (name, version, crates.io .crate SHA-256) must equal the
# reviewed list below, exactly — no additions, removals or checksum drift.
# A dependency change is therefore a reviewed two-file change: Cargo.lock +
# this list (plus the Builder SBOM/notices follow-up).
set -euo pipefail

ROOT="$(CDPATH='' cd -- "$(dirname -- "$0")/.." && pwd)"
KIOSK="$ROOT/kiosk"
MANIFEST="$KIOSK/Cargo.toml"
LOCK="$KIOSK/Cargo.lock"
TOOLCHAIN="$KIOSK/rust-toolchain.toml"
CRATES_IO='registry+https://github.com/rust-lang/crates.io-index'
fail(){ printf 'FAIL: %s\n' "$*" >&2; exit 1; }
need_line(){ grep -Fqx -- "$2" "$1" || fail "missing exact line in ${1#"$ROOT"/}: $2"; }

[ -s "$MANIFEST" ] || fail 'app/kiosk/Cargo.toml must be present'
[ -s "$LOCK" ] || fail 'app/kiosk/Cargo.lock must be present and non-empty in every source handoff'
[ -s "$TOOLCHAIN" ] || fail 'app/kiosk/rust-toolchain.toml must be present'

# Exact toolchain pin and the server's five release targets — nothing more.
need_line "$TOOLCHAIN" 'channel = "1.100.0"'
[ "$(grep -Ec '^[[:space:]]*channel[[:space:]]*=' "$TOOLCHAIN")" = 1 ] || fail 'rust-toolchain.toml must declare exactly one channel'
actual_targets="$(sed -n '/^targets[[:space:]]*=[[:space:]]*\[/,/\]/p' "$TOOLCHAIN" | grep -Eo '"[^"]+"' | tr -d '"' | LC_ALL=C sort)"
expected_targets="$(printf '%s\n' \
  aarch64-unknown-linux-musl \
  arm-unknown-linux-musleabihf \
  armv7-unknown-linux-musleabihf \
  i686-unknown-linux-musl \
  x86_64-unknown-linux-musl | LC_ALL=C sort)"
[ "$actual_targets" = "$expected_targets" ] || fail "rust-toolchain.toml targets must be exactly the five musl release targets; found: $(printf '%s' "$actual_targets" | tr '\n' ' ')"

# x11rb must stay pure Rust: allow-unsafe-code pulls the libxcb FFI
# (as-raw-xcb-connection) and breaks the rust-lld-only static musl build.
grep -Eq '^[[:space:]]*x11rb[[:space:]]*=' "$MANIFEST" || fail 'x11rb dependency line not found in Cargo.toml'
if grep -Fq 'allow-unsafe-code' "$MANIFEST"; then
  fail 'x11rb allow-unsafe-code feature must not be enabled (libxcb FFI)'
fi
need_line "$MANIFEST" 'x11rb = { version = "0.13.2", features = ["xinput", "shm"] }'

need_line "$LOCK" 'version = 4'

# Parse Cargo.lock without cargo: one "name version source checksum" row per package.
rows="$(awk '
  function flush() { if (name != "") printf "%s %s %s %s\n", name, version, (source == "" ? "-" : source), (checksum == "" ? "-" : checksum) }
  /^\[\[package\]\]$/ { flush(); name = version = source = checksum = ""; next }
  /^name = "/     { v = $0; sub(/^name = "/, "", v); sub(/"$/, "", v); name = v; next }
  /^version = "/  { v = $0; sub(/^version = "/, "", v); sub(/"$/, "", v); version = v; next }
  /^source = "/   { v = $0; sub(/^source = "/, "", v); sub(/"$/, "", v); source = v; next }
  /^checksum = "/ { v = $0; sub(/^checksum = "/, "", v); sub(/"$/, "", v); checksum = v; next }
  END { flush() }
' "$LOCK")"
[ -n "$rows" ] || fail 'could not parse any [[package]] from Cargo.lock'

# No C toolchain or system-library crates anywhere in the lock.
for banned in cc cmake pkg-config bindgen vcpkg openssl-sys ring aws-lc-sys as-raw-xcb-connection; do
  if printf '%s\n' "$rows" | awk -v n="$banned" '$1 == n { found = 1 } END { exit !found }'; then
    fail "Cargo.lock must not contain the C/FFI crate: $banned"
  fi
done

# Exactly one local package: the kiosk itself (no path or workspace extras), stamped with the
# release version (R1 audit §12.3: kiosk-beat.json's version is the crate version, so the crate
# carries the release identity — app/VERSION — and a cut that forgets the stamp fails here).
release_version="$(tr -d '[:space:]' < "$ROOT/VERSION")"
local_rows="$(printf '%s\n' "$rows" | awk '$3 == "-"')"
[ "$local_rows" = "dashgo-kiosk $release_version - -" ] || fail "unexpected local (path) packages in Cargo.lock (want dashgo-kiosk $release_version): $local_rows"

# Every other package comes from crates.io and carries a SHA-256 checksum.
bad_source="$(printf '%s\n' "$rows" | awk -v s="$CRATES_IO" '$3 != "-" && $3 != s { print $1 " " $2 " " $3 }')"
[ -z "$bad_source" ] || fail "non-crates.io source in Cargo.lock (git or alternate registry): $bad_source"
bad_sum="$(printf '%s\n' "$rows" | awk '$3 != "-" && $4 !~ /^[0-9a-f]{64}$/ { print $1 " " $2 }')"
[ -z "$bad_sum" ] || fail "crates.io package without a SHA-256 checksum: $bad_sum"

actual="$(printf '%s\n' "$rows" | awk '$3 != "-" { print $1 " " $2 " " $4 }' | LC_ALL=C sort)"

# Reviewed Cargo.lock inventory (name version checksum). Reviewed 2026-11-19
# against Rust 1.100.0, cargo-audit 0.23.0 (RustSec 074ea9a7) and
# cargo-deny 0.22.0: no advisories, licenses within the deny.toml allow-list.
reviewed="$(printf '%s\n' \
  'adler2 2.0.1 320119579fcad9c21884f5c4861d16174d0e06250625266f50fe6898340abefa' \
  'arrayref 0.3.9 76a2e8124351fda1ef8aaaa3bbd7ebbcb486bbcd4225aca0aa0d84bb2db8fecb' \
  'arrayvec 0.7.8 d3fb67a6e08acf24fdeccbac2cb6ac4305825bd1f117462e0e6f2f193345ad56' \
  'autocfg 1.5.1 f2032f911046de80f0a198e0901378627c33f59ea0ac00e363d481118bd70a53' \
  'base64 0.23.1 ac07cdecf99051d9a5238b80f35af32cdeba5b336e55d957b318b50137e18da5' \
  'bitflags 2.13.2 3ded4057c258ba199e2d26386d3af3780957ecaee6c4ef4041c6b4b8b97c0b06' \
  'block-buffer 0.10.4 3078c7629b62d3f0439517fa394996acacc5cbc91c5a20d8c658e77abd503a71' \
  'bytemuck 1.25.2 95832e849adfb21180ccb6826a99da14e5d266ae5c2e668e1602cf234f153797' \
  'bytemuck_derive 1.12.1 6a1f896587b6f2c069c73d2f0913e2d590c3990285cd2f0b6aa02b786b4c679c' \
  'byteorder-lite 0.1.0 8f1fe948ff07f4bd06c30984e69f5b4899c516a3ef74f34df92a2df2ab535495' \
  'cfg-if 1.0.5 4e7648175b45a9a48536d676f68d918270699102aa8dab5496df06904c914600' \
  'color_quant 1.1.0 3d7b894f5411737b7867f4827955924d7c254fc9f4d91a6aad6b097804b1018b' \
  'cpufeatures 0.2.17 59ed5838eebb26a2bb2e58f6d5b5316989ae9d08bab10e0e6d103e656d1b0280' \
  'crc32fast 1.5.5 2b929dd2a135771f40afabd1073f85eed59c800b7c61901e5c254270497dad64' \
  'crypto-common 0.1.7 78c8292055d1c1df0cce5d180393dc8cce0abec0a7102adb6c7b1eef6016d60a' \
  'data-url 0.3.2 be1e0bca6c3637f992fc1cc7cbc52a78c1ef6db076dbf1059c4323d6a2048376' \
  'digest 0.10.7 9ed9a281f7bc9b7576e61468ba615a66a5c8cfdff42420a70aa82701a3b1e292' \
  'errno 0.3.15 e35d6e78f4cebb90e51d543db8fe41528851d6deeef6ef21ebd4bfdc1e784776' \
  'euclid 0.22.14 f1a05365e3b1c6d1650318537c7460c6923f1abdd272ad6842baa2b509957a06' \
  'fdeflate 0.3.7 1e6853b52649d4ac5c0bd02320cddc5ba956bdb407c4b75a2c6b75bf51500f8c' \
  'flate2 1.1.11 626d4928326b646e70f65ed36fc7cf9f206bdb68a0019ee7c6b4709da4e084c4' \
  'float-cmp 0.9.0 98de4bbd547a563b716d8dfa9aad1cb19bfab00f4fa09a6a4ed21dbcf44ce9c4' \
  'foldhash 0.2.0 77ce24cb58228fbb8aa041425bb1050850ac19177686ea6e0f41a70416f56fdb' \
  'font-types 0.12.7 835ae9d781464a79026cde387f9cbc650c9a4909d7cf7e658b127e3c35d2f35d' \
  'fontconfig-parser 0.5.8 bbc773e24e02d4ddd8395fd30dc147524273a83e54e0f312d986ea30de5f5646' \
  'fontdb 0.24.0 2660c5e9157bf76d2db1294e4a9feba604ef610819a3b591088d0d8392a3290f' \
  'generic-array 0.14.7 85649ca51fd72272d7821adaf274ad91c288277713d9c18820d8499a7ff69e9a' \
  'gethostname 1.1.0 1bd49230192a3797a9a4d6abe9b3eed6f7fa4c8a8a4947977c6f80025f92cbd8' \
  'gif 0.14.2 ee8cfcc411d9adbbaba82fb72661cc1bcca13e8bba98b364e62b2dba8f960159' \
  'harfrust 0.15.0 865dcc4105d51c323d8fedbb2d75b5e9c8ecddf5613f74c82f851d0afbc97114' \
  'image-webp 0.2.4 525e9ff3e1a4be2fbea1fdf0e98686a6d98b4d8f937e1bf7402245af1909e8c3' \
  'imagesize 0.15.0 65b27460c2c92b037f3f94c538ed9a3342f3fdf923606781629ccb35f82d042a' \
  'itoa 1.0.19 3bd1574e617a9a6c1f8f8181bd7e841e1f20e4277607ef28945765188d6284d4' \
  'kurbo 0.13.1 4b60dfc32f652b926df6192e55525b16d186c69d47876c3ead4da5cc9f8450e2' \
  'libc 0.2.191 65cd87c9a6d60536580b316ad985726104730a5151c99845f2490428ef91240a' \
  'linux-raw-sys 0.12.1 32a66949e030da00e8c7d4434b251670a91556f4144941d37452769c25d58a53' \
  'log 0.4.35 5d15f86d12da44cd8d4ec3c73984537eb7f4cadcb9776a575a0a8a05ca11005c' \
  'memchr 2.8.3 cf8baf1c55e62ffcace7a9f06f4bd9cd3f0c4beb022d3b367256b91b87513d98' \
  'memmap2 0.9.12 6b0ca1155a9ecc25aa12e8313a119f32edf0255fea2f44839c4ac0a12b2ac157' \
  'miniz_oxide 0.8.9 1fa76a2c86f704bdb222d66965fb3d63269ce38518b83cb0575fca855ebb6316' \
  'miniz_oxide 0.9.1 b63fbc4a50860e98e7b2aa7804ded1db5cbc3aff9193adaff57a6931bf7c4b4c' \
  'num-traits 0.2.19 071dfc062690e90b734c0b2273ce72ad0ffa95f0c74596bc250dcfd960262841' \
  'once_cell 1.21.4 9f7c3e4beb33f85d45ae3e3a1792185706c8e16d043238c593331cc7cd313b50' \
  'pico-args 0.5.0 5be167a7af36ee22fe3115051bc51f6e6c7054c9348e28deb4f49bd6f705a315' \
  'png 0.18.1 60769b8b31b2a9f263dae2776c37b1b28ae246943cf719eb6946a1db05128a61' \
  'polycool 0.4.0 50596ddc09eb5ad5f75cacd40209568e66df71baf86e1499a0e99c4cff12a5a6' \
  'proc-macro2 1.0.107 985e7ec9bb745e6ce6535b544d84d6cd6f7ad8bd711c398938ae983b91a766d9' \
  'quick-error 2.0.1 a993555f31e5a609f617c12db6250dedcac1b0a85076912c436e6fc9b2c8e6a3' \
  'quote 1.0.47 1fbf4db142a473a8d80c26bbf18454ed458bf8d26c8219c331daecfdbd079001' \
  'read-fonts 0.41.0 046a7d674daf459825b32f5062056d6882db0d2f5a479fbd76ccfc870ac18709' \
  'read-fonts 0.46.0 bdaa4fffe9ff3ca2c353fa9729792805b9b3e324695ff5a081f860612e81b330' \
  'resvg 0.50.0 77bb4b284cf8a5c8ae721594af53387fb755d2196fddb32b2acfb4fa9251fa0c' \
  'rgb 0.8.53 47b34b781b31e5d73e9fbc8689c70551fd1ade9a19e3e28cfec8580a79290cc4' \
  'roxmltree 0.20.0 6c20b6793b5c2fa6553b250154b78d6d0db37e72700ae35fad9387a46f487c97' \
  'roxmltree 0.21.2 9da7f59328b09405b181fee1018925fad50f157afb43c0c0f5c522c256dd5907' \
  'rustix 1.1.6 e5e76742e5294153d4dde1207dbec5bdd81eef6fabdc0d2118babadabfd858aa' \
  'serde 1.0.230 8437a8b4601ee770ce0c773480d21c760ee62f8fd64acfa662c4ab70a984f7a9' \
  'serde_core 1.0.230 10d1b8f4d9b0d838d1d99669695e4f1624eee663c864b8082bf19e9ee97d9d28' \
  'serde_derive 1.0.230 b0ae7ca74a3d1f19b1f0505dd53c9be96d8f4b54175516764124da7422cfb85e' \
  'serde_json 1.0.157 debc07d7854b58dfc9e9b75c1ed833dbc8fa7e5a1458fc0c7e33d217567eb9cc' \
  'sha2 0.10.9 a7507d819769d01a365ab707794a4084392c824f54a7a6a7862f8c3d0892b283' \
  'simd-adler32 0.3.10 3a219298ac11a56ea9a6d2120044824d6f01aeb034955e7af7bc16858527deea' \
  'simplecss 0.2.2 7a9c6883ca9c3c7c90e888de77b7a5c849c779d25d74a1269b0218b14e8b136c' \
  'siphasher 1.0.4 33f4fe9184a62d842c9ef383018f3306d8ba224fd9d836f56d7288308847c256' \
  'skrifa 0.44.0 819ab7d62b1d3e72d9d9dea5650bac30424f9111364bb94928dbf5ecad1baa68' \
  'skrifa 0.49.0 a7459fb60888ad9a5f367dd293fa2fb9df142cb451aa6bfd6cd66a7d6a9b739d' \
  'slotmap 1.1.1 bdd58c3c93c3d278ca835519292445cb4b0d4dc59ccfdf7ceadaab3f8aeb4038' \
  'smallvec 1.16.6 3244542535d5de959d90ec55d1b5ff0fd2bb7b1310223907d5f11932847f7b59' \
  'stable_deref_trait 1.2.1 6ce2be8dc25455e1f91df71bfa12ad37d7af1092ae736f3a6cd0e37bc7810596' \
  'strict-num 0.1.1 6637bab7722d379c8b41ba849228d680cc12d0a45ba1fa2b48f2a30577a06731' \
  'svgtypes 0.16.2 9f12b12995e3638c70618c1facb1ce65302f6a6f706b675f07c58a5d7391120e' \
  'swash 0.2.10 6c2499c2d826531388872b2268718aed907a39bd785ab0dcfe57fab26283f92e' \
  'syn 3.0.10 4ae9ccbea3a7b0b09443036490c8f34a8b1b760fd345e5c0dae0aac718faea79' \
  'synstructure 0.14.0 901704edd0dfe137f1987838ee4f259e4e063c31371bdb423f7ae38ec6f77f02' \
  'tiny-skia 0.12.0 47ffee5eaaf5527f630fb0e356b90ebdec84d5d18d937c5e440350f88c5a91ea' \
  'tiny-skia-path 0.12.0 edca365c3faccca67d06593c5980fa6c57687de727a03131735bb85f01fdeeb9' \
  'tinyvec 1.13.3 fd3ca314f692efd6c868f8408f53fe444634a845f96c028b97d35f6a1f79f0ee' \
  'typenum 1.20.1 b6f5e870be6c3b371b77fe0ee0bafb859fa4964b4404c27de1d380043c4dda20' \
  'unicode-bidi 0.3.18 5c1cb5db39152898a79168971543b1cb5020dff7fe43c8dc468b0885f5e29df5' \
  'unicode-ident 1.0.27 a2c754d6c33795a1c324727428e5a7dedb5b06195f9890bdbcba760d3e246563' \
  'unicode-script 0.5.9 aa04c955db05429d464c74d495c1ee677e1866e783a4c3747f9c0cef7756cabf' \
  'unicode-vo 0.1.0 b1d386ff53b415b7fe27b50bb44679e2cc4660272694b7b6f3326d8480823a94' \
  'usvg 0.50.0 bdb896f04730b97805bbc3191fc57e4bf03face0f14577dd42e783c4d8c98802' \
  'version_check 0.9.5 0b928f33d975fc6ad9f86c8f283853ad26bdd5b10b7f1542aa2fa15e2289105a' \
  'weezl 0.1.12 a28ac98ddc8b9274cb41bb4d9d4d5c425b6020c50c46f25559911905610b4a88' \
  'windows-link 0.2.1 f0805222e57f7521d6a62e36fa9163bc891acd422f971defe97d64e70d0a4fe5' \
  'windows-sys 0.61.2 ae137229bcbd6cdf0f7b80a31df61766145077ddf49416a728b02cb3921ff3fc' \
  'x11rb 0.13.2 9993aa5be5a26815fe2c3eacfc1fde061fc1a1f094bf1ad2a18bf9c495dd7414' \
  'x11rb-protocol 0.13.2 ea6fc2961e4ef194dcbfe56bb845534d0dc8098940c7e5c012a258bfec6701bd' \
  'xmlwriter 0.1.0 ec7a2a501ed189703dba8b08142f057e887dfc4b2cc4db2d343ac6376ba3e0b9' \
  'yazi 0.2.2 ac366ea532fa8ee6a992cec9dea525b1dc284e69702f36c2ab5fbebadc81ec86' \
  'yoke 0.8.4 417ef3fcf6c300b7dbd25c85531a746931c02ad536f3cf4786ed1e88223340b3' \
  'yoke-derive 0.8.4 ec8ebde2db3681e8c9980cc27822030e68752690ddfa9473e739aeb4dbde6d71' \
  'zeno 0.3.3 6df3dc4292935e51816d896edcd52aa30bc297907c26167fec31e2b0c6a32524' \
  'zerofrom 0.1.8 0ec05a11813ea801ff6d75110ad09cd0824ddba17dfe17128ea0d5f68e6c5272' \
  'zerofrom-derive 0.1.8 f75b4683f6c7f45248d4d64056a24298c6281e0993356d7d1b4a1a962ef10d4a' \
  'zlib-rs 0.6.8 b268e58e7c693d7c271f93ffc4ba3b380412554231c85bf61ca7af91042a4112' \
  'zmij 1.0.23 29666d0abbfad1e3dc4dcf6144730dd3a3ab225bbbdac83319345b1b44ccfc1b' \
  'zune-core 0.5.3 d56377fd46368984a170bc5aac5567e52ca5da874caa60bea39fcbca78fb658b' \
  'zune-jpeg 0.5.15 27bc9d5b815bc103f142aa054f561d9187d191692ec7c2d1e2b4737f8dbd7296' \
  | LC_ALL=C sort)"

if [ "$actual" != "$reviewed" ]; then
  printf 'Cargo.lock differs from the reviewed crate inventory:\n' >&2
  diff <(printf '%s\n' "$reviewed") <(printf '%s\n' "$actual") | sed -n '/^[<>]/p' | sed 's/^</  reviewed-only:/; s/^>/  lock-only:    /' >&2 || true
  fail 'review the dependency change, then update the reviewed list in this smoke'
fi

# --- Notices and license texts: the SHIPPED closure, not only the direct crates ---
# THIRD_PARTY_NOTICES.md must cover every crate the release binary links, and every
# license it names must ship as text in third_party_licenses/. Cargo.lock is
# target-independent, so two kinds of row are legitimately absent from the notices: the
# test build's dev-only crates, and crates reachable only through a Windows target (the
# five release binaries are Linux). A crate that is linked on Linux is never allowed out.
# The notices list exactly the release builder's linked set (`cargo tree -e normal,no-proc-macro`
# for each release target), so two more kinds of lock row are absent by design: build-time
# procedural-macro crates and their helpers (bytemuck_derive proc-macro2 quote serde_derive syn
# synstructure unicode-ident yoke-derive zerofrom-derive), and crates behind features or
# backends the release build does not enable (errno euclid num-traits serde zlib-rs).
NOTICES="$ROOT/../THIRD_PARTY_NOTICES.md"
LICENSES="$ROOT/../third_party_licenses"
[ -s "$NOTICES" ] || fail 'THIRD_PARTY_NOTICES.md is missing'
UNSHIPPED=' autocfg block-buffer cpufeatures crypto-common digest generic-array sha2 typenum version_check windows-link windows-sys bytemuck_derive proc-macro2 quote serde_derive syn synstructure unicode-ident yoke-derive zerofrom-derive errno euclid num-traits serde zlib-rs '
license_file(){  # SPDX id -> the text that must ship
  case "$1" in
    MIT) printf 'MIT.txt' ;;
    Apache-2.0) printf 'Apache-2.0.txt' ;;
    Apache-2.0-LLVM) printf 'Apache-2.0-LLVM-exception.txt' ;;
    BSD-2-Clause) printf 'BSD-2-Clause.txt' ;;
    BSD-3-Clause) printf 'BSD-3-Clause.txt' ;;
    Zlib) printf 'Zlib.txt' ;;
    0BSD) printf '0BSD.txt' ;;
    Unlicense) printf 'Unlicense.txt' ;;
    Unicode-3.0) printf 'Unicode-3.0.txt' ;;
    *) return 1 ;;
  esac
}
rust_section="$(sed -n '/^## Included Rust software/,/^## Font software/p' "$NOTICES")"
[ -n "$rust_section" ] || fail 'THIRD_PARTY_NOTICES.md has no Rust kiosk section'
notices_rows="$(printf '%s\n' "$rust_section" | grep -E '^\| `')"
missing_notice="$(printf '%s\n' "$rows" | awk '$3 != "-" {print $1 "\t" $2}' | while IFS=$'\t' read -r name version; do
  case "$UNSHIPPED" in *" $name "*) continue ;; esac
  printf '%s\n' "$notices_rows" | grep -Fq "| \`$name\` | \`$version\` |" || printf '%s %s\n' "$name" "$version"
done)"
[ -z "$missing_notice" ] || fail "the Rust notices do not cover every shipped crate: $(printf '%s' "$missing_notice" | tr '\n' ' ')"
license_cells="$(printf '%s\n' "$rust_section" | awk -F'|' '/^\| `/ {print $4}' | sed 's/Apache-2\.0 WITH LLVM-exception/Apache-2.0-LLVM/g')"
unknown_license="$(printf '%s\n' "$license_cells" | tr '()' '  ' | tr ' ' '\n' | sed '/^$/d;/^OR$/d;/^AND$/d' | LC_ALL=C sort -u | while IFS= read -r id; do
  license_file "$id" >/dev/null || printf '%s\n' "$id"
done)"
[ -z "$unknown_license" ] || fail "the Rust notices name a license with no text in third_party_licenses: $(printf '%s' "$unknown_license" | tr '\n' ' ')"
for id in MIT Apache-2.0 'Apache-2.0 WITH LLVM-exception' BSD-2-Clause BSD-3-Clause Zlib 0BSD Unlicense Unicode-3.0; do
  printf '%s' "$rust_section" | grep -Fq "$id" || continue
  [ -s "$LICENSES/$(license_file "$id")" ] || fail "required third-party license text is missing or empty: third_party_licenses/$(license_file "$id")"
done

printf 'PASS: Rust 1.100.0 five-target pin, pure-Rust x11rb, no C crates, %s reviewed crates.io locks match Cargo.lock exactly, and the notices cover every shipped crate with its license text\n' "$(printf '%s\n' "$reviewed" | wc -l | tr -d ' ')"
