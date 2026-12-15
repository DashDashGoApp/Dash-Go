//! `cal_decor` — the calendar seasonal/observance decor DECISION
//! (app/ui/js/calendar-seasonal-decor.js:9-103 + the calendar-decor-art-* arrays it indexes).
//! Which kind a theme selects, which mode the settings chain resolves, the enable/signature
//! gate, the djb2 month rotation, the eligible-cell filter (FX107: events win — a visible chip
//! or "+N more" row reaching the decal zone hides the decal), density counts (standard ~every
//! other eligible day, subtle ~every fourth), cellIndex placement + dedupe, and the decor
//! class strings / svg array index. The SVG
//! markup itself is T5 scope — only the index crosses this seam (T3 inventory #54: DOM
//! classes only, no geometry reads). Not previously ported: cal_plan.rs only carries the
//! decor signature string through as an opaque layout input (build_calendar_plan `decor`).
//! Gate: tests/layout_cal_decor.rs against fixtures/layout/calendar_decor.json.

use serde_json::{json, Value};

/// THEME_DECOR_MAP (calendar-seasonal-decor.js:13-20) is the identity map over these kinds;
/// every one of them exists in SEASONAL_DECOR_SVGS with exactly 8 unique entries (pinned by
/// the recorder across all 27 art arrays).
pub const DECOR_KINDS: [&str; 27] = [
    "christmas", "halloween", "thanksgiving", "winter", "spring", "autumn", "summer", "valentine", "stpatricks",
    "easter", "newyear", "america", "pride", "mardigras", "lunar", "oktoberfest", "earthday", "cincodemayo",
    "juneteenth", "muertos", "memorialday", "laborday", "veterans", "mothersday", "fathersday", "hanukkah", "kwanzaa",
];

/// `seasonalDecorKind` (:22-25): String(CURRENT_THEME || data-theme || '').toLowerCase()
/// through the map; unknown -> "". (JS toLowerCase vs Rust to_lowercase agree on every theme
/// string in the recorded corpus, incl. the Unicode garbage probe.)
pub fn seasonal_decor_kind(current_theme: &str, data_theme: &str) -> String {
    let raw = if !current_theme.is_empty() { current_theme } else { data_theme };
    let lowered = raw.to_lowercase();
    if DECOR_KINDS.contains(&lowered.as_str()) { lowered } else { String::new() }
}

/// `seasonalDecorMode` (:26-29): runtime.seasonalDecor || CONFIG.seasonalDecor || 'off'
/// (falsy chain: null/absent/empty-string all fall through).
pub fn seasonal_decor_mode(runtime: Option<&str>, config: Option<&str>) -> String {
    runtime.filter(|s| !s.is_empty()).or(config.filter(|s| !s.is_empty())).unwrap_or("off").to_string()
}

/// `seasonalDecorEnabledForCurrentTheme` (:31-34): mode !== 'off' && the kind has an art
/// array (all 27 are length 8 — recorder-pinned).
pub fn seasonal_decor_enabled(kind: &str, mode: &str) -> bool {
    mode != "off" && DECOR_KINDS.contains(&kind)
}

/// `seasonalDecorSignature` (:35-37).
pub fn seasonal_decor_signature(kind: &str, mode: &str) -> String {
    if seasonal_decor_enabled(kind, mode) { format!("{mode}:{kind}") } else { "off".into() }
}

/// `seasonalDecorHash` (:48-52): djb2 with XOR, per UTF-16 code unit, kept in int32 then
/// `>>>0`. Rust wrapping i32 math equals ToInt32(double) here (hash*33 never leaves the
/// exact-integer double range before the |0 truncation to the same low 32 bits).
pub fn seasonal_decor_hash(value: &str) -> u32 {
    let mut hash: i32 = 5381;
    for cu in value.encode_utf16() {
        hash = hash.wrapping_mul(33) ^ cu as i32;
    }
    hash as u32
}

/// `seasonalDecorRotationOffset` (:53-57): (hash(kind) + year*12+month0) % length.
pub fn seasonal_decor_rotation(kind: &str, length: u32, year: i64, month0: u32) -> u32 {
    if length == 0 {
        return 0;
    }
    let month_id = (year * 12 + month0 as i64) as u64;
    (seasonal_decor_hash(kind) as u64 + month_id) as u32 % length
}

/// One `#calscroll` cell's six facts (seasonalDecorCells). FX107: `ev_overlap` is the owner
/// rule — visible event content (chips or the "+N more" row) reaching the decal zone; the
/// event wins and the decal is skipped. JS measures it from the live rects; the native port
/// derives it from `CellFit::content_bottom` vs the evlist height + the 4px bottom inset.
pub struct DecorCell {
    pub today: bool,
    pub other: bool,
    /// dataset.cellLanes as JS sees it: absent / "" / "0" / "2"... (truthy && +v > 0 rejects).
    pub lanes: Option<String>,
    pub has_evlist: bool,
    pub visible_event: bool,
    pub ev_overlap: bool,
}

fn lanes_gt0(lanes: &Option<String>) -> bool {
    match lanes {
        None => false,
        Some(s) => !s.is_empty() && {
            match js_number(s) {
                Some(n) => n > 0.0,
                None => false,
            }
        },
    }
}

/// JS unary `+string` for the dataset values in the corpus (integer/decimal strings, else NaN).
fn js_number(s: &str) -> Option<f64> {
    let t = s.trim();
    if t.is_empty() {
        return Some(0.0);
    }
    t.parse::<f64>().ok()
}

/// `seasonalDecorCells` — the eligible cell indices in DOM order. FX107: an event cell is
/// eligible only when its visible content does NOT reach the decal zone (`!ev_overlap`);
/// empty cells stay eligible exactly as before.
pub fn seasonal_decor_cells(cells: &[DecorCell]) -> Vec<usize> {
    cells
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            !(c.today || c.other) && !lanes_gt0(&c.lanes) && c.has_evlist && !(c.visible_event && c.ev_overlap)
        })
        .map(|(i, _)| i)
        .collect()
}

/// FX107 density counts (`SEASONAL_DECOR_DENSITY`): standard ~every other eligible day,
/// subtle ~every fourth; an unknown mode places nothing (replaces the fixed 5/10 ceilings).
fn decor_count_for_mode(mode: &str, eligible: usize) -> usize {
    let div = match mode {
        "subtle" => 4usize,
        "standard" => 2,
        _ => 0,
    };
    if div == 0 {
        0
    } else {
        (eligible + div - 1) / div
    }
}

/// JS `Math.round` (half toward +inf) — the placement formula uses it on positive values.
fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// `applySeasonalDecor` (:66-91) for one date/state/cells-table: kind, mode, signature,
/// and the placed decals (eligible-cell slot, class string, svg index). `root` = #calscroll
/// exists (else ret=false, nothing placed).
pub fn apply_seasonal_decor(
    theme: &str, attr: &str, runtime: Option<&str>, config: Option<&str>,
    year: i64, month0: u32, cells: &[DecorCell], root: bool,
) -> Value {
    let kind = seasonal_decor_kind(theme, attr);
    let mode = seasonal_decor_mode(runtime, config);
    let sig = seasonal_decor_signature(&kind, &mode);
    if !root {
        return json!({ "kind": kind, "mode": mode, "sig": sig, "ret": false, "sigAfter": "", "decels": [] });
    }
    let eligible = seasonal_decor_cells(cells);
    let n = eligible.len();
    let sig_after = if sig == "off" { "off".to_string() } else { sig.clone() };
    if n == 0 || sig == "off" {
        return json!({ "kind": kind, "mode": mode, "sig": sig, "ret": true, "sigAfter": sig_after, "decels": [] });
    }
    let rotation = seasonal_decor_rotation(&kind, 8, year, month0);
    let count = decor_count_for_mode(&mode, n).min(n);
    let mut used: Vec<usize> = Vec::new();
    let mut decels: Vec<Value> = Vec::new();
    let mut index = 0usize;
    while index < count {
        let mut cell = js_round((index as f64 + 1.0) * n as f64 / (count as f64 + 1.0)) as i64 - 1;
        cell = cell.clamp(0, n as i64 - 1);
        while used.contains(&(cell as usize)) && (cell as usize) < n - 1 {
            cell += 1;
        }
        used.push(cell as usize);
        let mut cls = format!("seasonal-decor decor-{kind}");
        if mode == "subtle" {
            cls.push_str(" decor-subtle");
        }
        decels.push(json!({
            "c": eligible[cell as usize], "cls": cls,
            "i": (rotation + index as u32) % 8, "aria": "true",
        }));
        index += 1;
    }
    json!({ "kind": kind, "mode": mode, "sig": sig, "ret": true, "sigAfter": sig_after, "decels": decels })
}
