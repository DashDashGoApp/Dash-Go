#!/usr/bin/env bash
# A "#" in a calendar color must never reach a calendar file name: the event
# cache reads it as a URL fragment and the calendar silently disappears. Also
# covers the [y/N] edit prompt, which must accept "n".
set -euo pipefail
ROOT="$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
fail(){ echo "FAIL: $*" >&2; exit 1; }

export HOME="$TMP/home"
export DASH="$HOME/dashboard"
VDIR="$HOME/.dashboard-vdirsyncer"
mkdir -p "$DASH/bin" "$DASH/calendars" "$DASH/config" "$VDIR"
cp "$ROOT/bin/setup-vdirsyncer.sh" "$ROOT/bin/private-calendar-selection.sh" "$DASH/bin/"

# 1. Guided setup: the answer decides access; suggested and typed colors lose "#".
cat > "$TMP/choose.sh" <<'EOS'
DASHGO_TEST_LIBRARY_ONLY=1 source "$DASH/bin/setup-vdirsyncer.sh"
trap - EXIT HUP INT TERM
BIN_DIR="$STUB_BIN"
PRIVATE_DRAFT="$STUB_BIN/draft"; PRIVATE_TX="$STUB_BIN/tx"; PRIVATE_BASE_PAIR=base
mkdir -p "$PRIVATE_DRAFT" "$PRIVATE_TX"
printf 'calendar\tbase\tcaldav\tconn\tremote-1\tHome\t%s\n' "$SUGGESTED" > "$PRIVATE_DRAFT/candidates.tsv"
private_choose_and_activate caldav
EOS
mkdir -p "$TMP/stub"
cat > "$TMP/stub/private-calendar-selection.sh" <<'EOS'
#!/usr/bin/env bash
printf '%s %s\n' "$5" "$6" > "$STUB_BIN/chosen"
printf 'activated\tcalendars/pc_1.x.ics\tHome\tcaldav\tdash_pc_1\tremote-1\tready\n'
EOS
chmod +x "$TMP/stub/private-calendar-selection.sh"
export STUB_BIN="$TMP/stub"
choose(){ # suggested color, typed color, edit answer, expected "color editable"
  rm -f "$STUB_BIN/chosen"
  printf '1\n%s\n%s\nq\n' "$2" "$3" | SUGGESTED="$1" bash "$TMP/choose.sh" > "$TMP/choose.out" 2>&1 || true
  [ "$(cat "$STUB_BIN/chosen" 2>/dev/null)" = "$4" ] || { cat "$TMP/choose.out" >&2; fail "suggested '$1', typed '$2', answer '$3': wanted '$4', got '$(cat "$STUB_BIN/chosen" 2>/dev/null)'"; }
}
for answer in n N no NO ''; do choose blue '' "$answer" 'blue 0'; done
for answer in y Y yes; do choose blue '' "$answer" 'blue 1'; done
choose '#2986CC' '' n '2986CC 0'
choose '#2986CCFF' '' n '2986CC 0'
choose blue '#38761D' n '38761D 0'
choose blue 38761d n '38761d 0'
choose '#2986CC' teal n 'teal 0'

# 2. Dashboard Control calls the selection helper directly with provider colors.
cat > "$TMP/vdirsyncer" <<'EOS'
#!/usr/bin/env bash
exit 0
EOS
chmod +x "$TMP/vdirsyncer"
export DASH_VDIRSYNCER_BIN="$TMP/vdirsyncer"
printf 'base|blue||dash_base|%s/collections/base|https://dav.example/|me||caldav||Account|acct|\n' "$VDIR" > "$VDIR/pairs"
: > "$VDIR/calendars.map"
out="$("$DASH/bin/private-calendar-selection.sh" --activate dash_base remote-2 Work '#E69138FF' 0)" || fail "activation rejected an iCloud color: $out"
printf '%s\n' "$out" | grep -Eq $'^activated\tcalendars/pc_[0-9]+\.E69138\.ics\t' || fail "activation kept the raw color: $out"

# 3. An update repairs calendars saved by 2.1.0 and keeps their edit switch.
printf 'pc_9|#2986CC||dash_pc_9|%s/collections/pc_9|https://dav.example/|me|r9|caldav||Trips|acct|c9\npc_8|teal|holiday|dash_pc_8|%s/collections/pc_8|https://dav.example/|me|r8|caldav||Days|acct|c8\n' "$VDIR" "$VDIR" > "$VDIR/pairs"
printf 'pc_9|#2986CC||dash_pc_9|%s/collections/pc_9|1|r9|Trips|caldav|acct|c9\npc_8|teal|holiday|dash_pc_8|%s/collections/pc_8|0|r8|Days|caldav|acct|c8\n' "$VDIR" "$VDIR" > "$VDIR/calendars.map"
mkdir -p "$VDIR/collections/pc_9/c9"
printf 'mirror\n' > "$DASH/calendars/pc_9.#2986CC.ics"
printf 'other\n' > "$DASH/calendars/pc_8.teal.holiday.ics"
printf '{"version":2,"enabled":true,"requirePin":false,"calendars":[{"source":"calendars/pc_9.#2986CC.ics","enabled":false}]}\n' > "$DASH/config/calendar-writeback.json"
for tool in gen-calendars.sh dashboard-control-server; do
  printf '#!/usr/bin/env bash\nprintf "%%s %%s\\n" "${0##*/}" "$*" >> "%s/rebuilt"\n' "$TMP" > "$DASH/bin/$tool"; chmod +x "$DASH/bin/$tool"
done
mkdir "$VDIR/sync.lock"
"$DASH/bin/setup-vdirsyncer.sh" --refresh > /dev/null
[ -f "$DASH/calendars/pc_9.#2986CC.ics" ] || fail 'migration ran under a live sync'
rmdir "$VDIR/sync.lock"
"$DASH/bin/setup-vdirsyncer.sh" --refresh > /dev/null
[ "$(cat "$DASH/calendars/pc_9.2986CC.ics" 2>/dev/null)" = mirror ] || fail 'saved calendar mirror was not renamed'
[ ! -e "$DASH/calendars/pc_9.#2986CC.ics" ] || fail 'the old mirror was left behind'
[ "$(cat "$DASH/calendars/pc_8.teal.holiday.ics")" = other ] || fail 'an unaffected calendar changed'
! grep -q '|#' "$VDIR/pairs" "$VDIR/calendars.map" || fail 'a saved row still has "#"'
grep -q '^pc_8|teal|holiday|' "$VDIR/calendars.map" || fail 'an unaffected row changed'
grep -q '"source":"calendars/pc_9.2986CC.ics".*"enabled":false' "$DASH/config/calendar-writeback.json" || fail 'the per-calendar edit switch was lost'
grep -q 'gen-events-cache' "$TMP/rebuilt" || fail 'the event cache was not rebuilt'
rm "$TMP/rebuilt"
"$DASH/bin/setup-vdirsyncer.sh" --refresh > /dev/null
[ ! -e "$TMP/rebuilt" ] || fail 'a second refresh repeated the migration'

# 4. Read-only calendar links use the same file-name scheme.
awk '/^valid_color\(\)/{t=1} /^i=0$/{exit} t{print}' "$ROOT/bin/setup-ical-urls.sh" > "$TMP/ical.sh"
[ "$(bash -c 'source "$1"; normalize_color "#2986CC"; printf " "; normalize_color teal' _ "$TMP/ical.sh")" = '2986CC teal' ] || fail 'calendar links keep "#"'
grep -Fq 'c="$(normalize_color "$c")"' "$ROOT/bin/setup-ical-urls.sh" || fail 'calendar links do not normalize the color'

echo 'PASS: calendar colors never put "#" in a file name, saved ones are repaired, and the edit prompt accepts n'
