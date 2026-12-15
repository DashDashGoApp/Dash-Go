//! `map_osk` — the MAP on-screen keyboard engine (Dash-Go 2.0.0 T4 D1, K0 audit §2.12),
//! the second keyboard used by the full-screen map search (`#mapsearch` + `#mapkeyboard`).
//! Ported 1:1 from app/ui/js/map-keyboard-controls.js:2-52 (`_mapOsk*` state :2-5,
//! `mapKeyboardRows` :6, `mapKeyboardType` :14-19, `buildMapKeyboard` :20-52) plus the
//! keyboard half of app/ui/js/map-interactive.js (`mapKeyType` :131-137,
//! `runInteractiveMapSearch` :126-130, `openInteractiveMap` state reset :107-110). Rows
//! are the shared `DASH_OSK_*` consts (crate::layout::osk_rows). This is the pure state
//! machine; the shared OSK (D7), X input (D4) and OSM rendering (D17) are out of scope.
//!
//! F4 (plan D25, owner ruling on K0 Q5): 1.5.26 reopened the map with
//! `buildMapKeyboard()` *without* `force`, which early-returns once the container is
//! `_built`, so labels kept the previous session's case/layer while the state was
//! letters+shift-on (stale labels while shifted). F4 makes every open force the rebuild:
//! labels always match the shift state on re-open. `f4_fixed=true` is the native 2.0.0
//! behaviour (this crate); `false` models the frozen 1.5.26 web runtime for the replay
//! gate. The fix touches ONLY rendered labels — values, `searched`, and the logical
//! layer/shift/caps state are identical in both modes (asserted in tests/input_map_osk.rs,
//! which pins the old outputs in its DELIBERATE_DELTAS table).
//!
//! Pinned 1.5.26 quirks kept (fixtures/input/map_osk.json note): the
//! `_mapOskLastShiftTap=0` sentinel means the first SHIFT tap after an open is a single
//! tap (it drops the open one-shot shift; CAPS via double-tap is unreachable until shift
//! is back on); only the `mapKeyboardType` path consumes one-shot shift — space, clear,
//! backspace, Search, SHIFT and the layer key never do — and a symbol-layer tap consumes
//! it invisibly; `runInteractiveMapSearch` fires with the raw (untrimmed) value iff the
//! trimmed value is non-empty; typing keeps working after close via the `#mapsearch`
//! fallback. `#mapsearch` has no maxlength (F2 N/A) and Search is the submit key (F1/F5/
//! F6 do not apply to this keyboard). `wait:`/default-gap timing mirrors the K0 oracle
//! (`DEFAULT_GAP_MS` before each keypress; `wait:<ms>` replaces it; page/reopen/close add
//! no time).
use crate::layout::osk_rows::{LETTER_ROWS, SYMBOL_ROWS};

/// `map-interactive.js:5` double-tap window in the shared 700 ms machine (:36).
pub const DOUBLE_TAP_WINDOW_MS: u64 = 700;
/// K0-oracle default inter-tap gap applied before each keypress (inside the window).
pub const DEFAULT_GAP_MS: u64 = 100;
/// The JS `Date.now()` epoch in the K0 oracle's clock domain (>> 700): the
/// `_mapOskLastShiftTap = 0` sentinel then always reads "long ago" (quirk kept 1:1).
pub const ORACLE_EPOCH_MS: u64 = 1_000_000;

/// `_mapOskLayer` (:2): "letters" | "symbols" (no numeric mode on this keyboard).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layer { Letters, Symbols }

/// Which key a resolved tap activates. Char carries the ROW's raw char (the JS click
/// closure captures the un-shifted row char, never the rendered label — :28).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MapKey { Char(&'static str), Space, Clear, Backspace, Shift, LayerToggle, Search }

const SPACE: &str = " ";
const BACKSPACE: &str = "\u{232b}"; // "⌫"

/// JS `/^[a-z]$/.test(ch)` (map-keyboard-controls.js:16,:27).
fn lower_letter(ch: &str) -> bool { ch.len() == 1 && ch.as_bytes()[0].is_ascii_lowercase() }

/// The :27 label renderer for one row char under a build-time (layer, shift, caps).
fn display(ch: &str, layer: Layer, shift: bool, caps: bool) -> String {
    if layer == Layer::Letters && lower_letter(ch) && (shift || caps) { ch.to_uppercase() } else { ch.to_string() }
}

/// The last row's rendered labels (:32-47): layer key, shift key, space, clear, ⌫, Search.
fn last_labels(layer: Layer, caps: bool) -> Vec<String> {
    vec![
        if layer == Layer::Symbols { "ABC".to_string() } else { "?123".to_string() },
        if caps { "CAPS".to_string() } else { "SHIFT".to_string() },
        "space".to_string(), "clear".to_string(), BACKSPACE.to_string(), "Search".to_string(),
    ]
}

/// Full keyboard state machine; labels live in `rendered` (the last `buildMapKeyboard`
/// snapshot) exactly like the DOM: they only change when a build actually happens.
pub struct MapOsk {
    f4_fixed: bool,
    layer: Layer,
    shift: bool,
    caps_lock: bool,
    last_shift_tap: u64,
    clock: u64,
    value: String,
    built: bool, // `container._built` (:22,:51)
    rendered: Option<(Layer, bool, bool)>,
    searched: Option<String>, // set by setInteractiveMapQuery, reset per open
}

impl MapOsk {
    /// `f4_fixed=true` → native 2.0.0 (labels match shift on re-open); `false` → the
    /// frozen 1.5.26 web runtime (stale labels after a non-forced re-open).
    pub fn new(f4_fixed: bool) -> Self {
        MapOsk {
            f4_fixed, layer: Layer::Letters, shift: false, caps_lock: false,
            last_shift_tap: 0, clock: ORACLE_EPOCH_MS, value: String::new(), built: false,
            rendered: None, searched: None,
        }
    }

    pub fn value(&self) -> &str { &self.value }
    pub fn searched(&self) -> Option<&str> { self.searched.as_deref() }
    pub fn layer(&self) -> Layer { self.layer }
    pub fn shift(&self) -> bool { self.shift }
    pub fn caps_lock(&self) -> bool { self.caps_lock }
    /// Rendered rows (row chars + last row) from the last build; empty before first.
    pub fn labels(&self) -> Vec<Vec<String>> {
        let Some((l, s, c)) = self.rendered else { return Vec::new() };
        let mut rows: Vec<Vec<String>> = if l == Layer::Letters { &LETTER_ROWS[..] } else { &SYMBOL_ROWS[..] }
            .iter().map(|r| r.iter().map(|ch| display(ch, l, s, c)).collect()).collect();
        rows.push(last_labels(l, c));
        rows
    }

    /// Fresh page load + `openInteractiveMap(q)` (map-interactive.js:105-115): the
    /// container is unbuilt, so the open builds regardless of F4.
    pub fn page_open(&mut self, q: &str) { self.built = false; self.open(q); }

    /// `openInteractiveMap(q)` (:107-110 keyboard half): layer→letters, one-shot shift
    /// ON, caps off, `_mapOskLastShiftTap=0`, `buildMapKeyboard()` WITHOUT force.
    /// F4 (D25): the native build forces that rebuild so labels match the fresh state.
    pub fn open(&mut self, q: &str) {
        self.layer = Layer::Letters;
        self.shift = true;
        self.caps_lock = false;
        self.last_shift_tap = 0; // JS 0-sentinel: `now - 0 >= 700` in any epoch (quirk)
        self.build(self.f4_fixed);
        self.value = q.to_string(); // setInteractiveMapQuery(q) + _mapSearchTarget=input
        self.searched = None;
    }

    /// `closeInteractiveMap()` (:120-125): nulls `_mapSearchTarget`; keyboard typing
    /// still works via the `#mapsearch` fallback (quirk) and nothing rebuilds.
    pub fn close(&mut self) {}

    /// The K0 oracle `wait:<ms>` token: advance the clock only (no key press).
    pub fn wait(&mut self, ms: u64) { self.clock += ms; }

    /// The K0 oracle `mpress`: advance the default gap, resolve the token against the
    /// RENDERED labels (first hit wins, like `mpress`'s find), activate it. False when
    /// no rendered button matches (stale-label layouts can hide keys — the replay never
    /// feeds such tokens; guards in tests keep it that way).
    pub fn press(&mut self, tok: &str) -> bool {
        self.clock += DEFAULT_GAP_MS;
        match self.resolve(tok) {
            Some(MapKey::Char(ch)) => self.type_key(ch),
            Some(MapKey::Space) => self.map_key_type(SPACE),
            Some(MapKey::Clear) => self.map_key_type("clear"),
            Some(MapKey::Backspace) => self.map_key_type("\u{8}"),
            Some(MapKey::Shift) => self.shift_tap(),
            Some(MapKey::LayerToggle) => { self.layer = flip(self.layer); self.build(true); }
            Some(MapKey::Search) => self.search(),
            None => return false,
        }
        true
    }

    /// `mpress` resolution: first rendered button whose text is `tok` or `tok.toUpperCase()`.
    fn resolve(&self, tok: &str) -> Option<MapKey> {
        let (l, s, c) = self.rendered?;
        let up = tok.to_uppercase();
        let hit = |lab: &str| lab == tok || lab == up;
        if let Some(ch) = if l == Layer::Letters { &LETTER_ROWS[..] } else { &SYMBOL_ROWS[..] }
            .iter().flat_map(|r| r.iter()).copied().find(|ch| hit(&display(ch, l, s, c))) {
            return Some(MapKey::Char(ch));
        }
        let last = last_labels(l, c);
        // mpress special cases: the "SHIFT" token also matches the rendered "CAPS"
        // label, and "?123"/"ABC" name the same physical layer key (under F4 a re-open
        // shows "?123" where 1.5.26's stale render showed "ABC"; legacy never sees a
        // cross-token — the recorder throws on an unresolvable mpress).
        let hit_last = |lab: &str| {
            hit(lab)
                || (tok == "SHIFT" && lab == "CAPS")
                || ((tok == "?123" || tok == "ABC") && (lab == "?123" || lab == "ABC"))
        };
        let lab = last.iter().find(|x| hit_last(x))?;
        Some(match lab.as_str() {
            "?123" | "ABC" => MapKey::LayerToggle,
            "SHIFT" | "CAPS" => MapKey::Shift,
            "space" => MapKey::Space,
            "clear" => MapKey::Clear,
            _ if lab == BACKSPACE => MapKey::Backspace,
            _ => MapKey::Search,
        })
    }

    /// `mapKeyboardType(ch)` (:14-19): the letter rows' click handler (and only it).
    /// ⌫ in a row would route to backspace (it never is); case is applied from the
    /// LOGICAL state; one-shot shift is consumed by ANY such tap (incl. symbol/digit
    /// taps, where it is invisible) and triggers a forced rebuild.
    fn type_key(&mut self, ch: &str) {
        if ch == BACKSPACE { return self.map_key_type("\u{8}"); }
        let out = if self.layer == Layer::Letters && lower_letter(ch) && (self.shift || self.caps_lock) {
            ch.to_uppercase()
        } else { ch.to_string() };
        self.map_key_type(&out);
        if self.shift && !self.caps_lock { self.shift = false; self.build(true); }
    }

    /// `mapKeyType(ch)` (map-interactive.js:131-137): the target always exists here (the
    /// recorder's `$` answers `#mapsearch` after close too — fallback quirk), so no
    /// no-op branch. `\b` slices the last char; "clear" empties; else append. The
    /// 5-min idle re-arm is a timer side effect, outside this pure machine.
    fn map_key_type(&mut self, s: &str) {
        if s == "\u{8}" { self.value.pop(); }
        else if s == "clear" { self.value.clear(); }
        else { self.value.push_str(s); }
    }

    /// SHIFT key (:34-41), the same 700 ms machine as the shared OSK.
    fn shift_tap(&mut self) {
        let now = self.clock;
        if self.shift && now.wrapping_sub(self.last_shift_tap) < DOUBLE_TAP_WINDOW_MS {
            self.caps_lock = !self.caps_lock;
            self.shift = self.caps_lock;
        } else if self.caps_lock {
            self.caps_lock = false;
            self.shift = false;
        } else {
            self.shift = !self.shift;
        }
        self.last_shift_tap = now;
        self.build(true);
    }

    /// `runInteractiveMapSearch` (map-interactive.js:126-130): fires with the RAW value
    /// iff the trimmed value is non-empty (Search is this keyboard's submit; label fixed
    /// "Search", no submit-label plumbing).
    fn search(&mut self) {
        if !self.value.trim().is_empty() { self.searched = Some(self.value.clone()); }
    }

    /// `buildMapKeyboard(force)` (:20-22,:51): returns early once built unless forced;
    /// otherwise snapshots the labels from the CURRENT logical state.
    fn build(&mut self, force: bool) {
        if self.built && !force { return; }
        self.built = true;
        self.rendered = Some((self.layer, self.shift, self.caps_lock));
    }
}

fn flip(l: Layer) -> Layer { if l == Layer::Symbols { Layer::Letters } else { Layer::Symbols } }
