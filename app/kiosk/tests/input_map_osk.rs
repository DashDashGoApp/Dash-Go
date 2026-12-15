// D1 gate: the MAP OSK engine (src/input/map_osk.rs, from map-keyboard-controls.js:2-52 +
// map-interactive.js:107-137) replayed snapshot-by-snapshot against
// fixtures/input/map_osk.json, recorded from the REAL 1.5.26 JS by
// tools/recorder/record_map_osk.mjs (61 cases >= 60: the 7 K0 map cases (matrix §6.7
// rows 51-57, values cross-checked against K0_osk_corpus.json at record time) plus the
// extended corpus: every key type x shift/symbol/caps layer x empty/non-empty field,
// backspace at start, clear/space/Search, the 700 ms double-tap boundary, reopen cases).
// "Full state after each key" = value, Search-fired-with, layer/shift/caps, rendered rows.
//
// Two replays per fixture:
//  * legacy (f4_fixed=false): MUST equal the golden 1.5.26 recording byte-equal, labels
//    included — this proves the port models the frozen runtime exactly.
//  * fixed (f4_fixed=true, native 2.0.0): identical everywhere EXCEPT the snapshots in
//    DELIBERATE_DELTAS below (plan D25 F4: labels always match the shift state on
//    re-open; K0 Q5). A case outside the table that diverges fails the gate; a tabled
//    case whose replay still equals the OLD output fails it too. F4 changes ONLY
//    rendered labels — value/searched/layer/shift/caps must stay golden-equal in both.
//
// Non-vacuity: every tabled old!=new; every tabled snapshot must actually diverge; the
// corpus exercises CAPS and SHIFT labels, both layers, both letter cases, Search fired
// AND blank-Search-not-fired, and backspace-at-start. One deliberate mutation (double-tap
// window `<` -> `<=`, caught by EX-BND-700's exactly-700 ms gap) made this gate fail
// before being reverted.
use dashgo_kiosk::input::map_osk::{Layer, MapOsk};
use serde_json::Value;

fn load() -> Value {
    let src = std::fs::read(format!("{}/fixtures/input/map_osk.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    serde_json::from_slice(&src).unwrap()
}
type Grid = Vec<Vec<String>>;
fn grid(v: &Value) -> Grid {
    v.as_array().unwrap().iter().map(|r| r.as_array().unwrap().iter().map(|c| c.as_str().unwrap().to_string()).collect()).collect()
}
fn layer(s: &str) -> Layer { if s == "symbols" { Layer::Symbols } else { Layer::Letters } }
fn jstr(v: &Value, f: &str) -> String { v[f].as_str().unwrap().to_string() }
fn searched(v: &Value) -> Option<String> { if v["searched"].is_null() { None } else { Some(v["searched"].as_str().unwrap().to_string()) } }

/// Replay one fixture case; compare each snapshot after each token (engine state vs the
/// golden snapshot), with `label_ctx` deciding which labels are expected.
fn replay_case(fixed: bool, case: &Value, snap_count: &mut usize) {
    let id = jstr(case, "id");
    let mut eng = MapOsk::new(fixed);
    let snaps = case["snapshots"].as_array().unwrap();
    for (si, tok) in case["seq"].as_array().unwrap().iter().enumerate() {
        let tok = tok.as_str().unwrap();
        if let Some(q) = tok.strip_prefix("page:") { eng.page_open(q); }
        else if let Some(q) = tok.strip_prefix("reopen:") { eng.open(q); }
        else if tok == "close" { eng.close(); }
        else if let Some(ms) = tok.strip_prefix("wait:") { eng.wait(ms.parse().unwrap()); }
        else { assert!(eng.press(tok), "{id}[{si}] press {tok:?} unresolved"); }
        *snap_count += 1;
        assert!(eng.labels().len() <= 5 && eng.labels().iter().all(|r| !r.is_empty()), "{id}[{si}] degenerate labels");
        let g = &snaps[si];
        let ctx = format!("{id}[{si}] after {tok:?}");
        assert_eq!(eng.value(), g["value"].as_str().unwrap(), "{ctx} value");
        assert_eq!(eng.searched(), searched(g).as_deref(), "{ctx} searched");
        assert_eq!(eng.layer(), layer(&jstr(g, "layer")), "{ctx} layer");
        assert_eq!(eng.shift(), g["shift"].as_bool().unwrap(), "{ctx} shift");
        assert_eq!(eng.caps_lock(), g["caps"].as_bool().unwrap(), "{ctx} caps");
        check_labels(&ctx, si, &id, fixed, eng.labels(), grid(&g["labels"]));
    }
    assert_eq!(snaps.len(), case["seq"].as_array().unwrap().len(), "{id} snapshot/token count");
}

/// Label expectation: golden, except DELIBERATE_DELTAS snapshots in fixed mode.
fn check_labels(ctx: &str, si: usize, id: &str, fixed: bool, got: Grid, golden: Grid) {
    match DELIBERATE_DELTAS.iter().find(|(cid, idx, _, _)| *cid == id && *idx == si) {
        None => assert_eq!(got, golden, "{ctx} labels (F4 must not touch this case)"),
        Some((_, _, old, new)) => {
            assert_eq!(golden, to_grid(old), "{ctx} tabled OLD must equal the 1.5.26 recording");
            if fixed {
                assert_ne!(got, golden, "{ctx} tabled case still equals the OLD output (F4 not applied)");
                assert_eq!(got, to_grid(new), "{ctx} F4 labels");
            } else {
                assert_eq!(got, golden, "{ctx} legacy labels");
            }
        }
    }
}

// ---- F4 deliberate deltas (plan D25, K0 Q5): the map keyboard's labels always match the
// shift state on re-open. Each entry = (case, snapshot index, OLD 1.5.26 labels, NEW
// native labels). All are re-open snapshots: 1.5.26 kept the previous session's rendered
// labels (buildMapKeyboard without force); values/searched/state are identical. ----
type GridRef = &'static [&'static [&'static str]];
const L_DIGITS: &[&str] = &["1", "2", "3", "4", "5", "6", "7", "8", "9", "0"];
const L_UPPER: &[&[&str]] = &[
    L_DIGITS, &["Q", "W", "E", "R", "T", "Y", "U", "I", "O", "P"],
    &["A", "S", "D", "F", "G", "H", "J", "K", "L", "'"],
    &["Z", "X", "C", "V", "B", "N", "M", ",", ".", ":"]];
const L_LOWER: &[&[&str]] = &[
    L_DIGITS, &["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"],
    &["a", "s", "d", "f", "g", "h", "j", "k", "l", "'"],
    &["z", "x", "c", "v", "b", "n", "m", ",", ".", ":"]];
const SYM: &[&[&str]] = &[
    &["!", "@", "#", "$", "%", "&", "*", "(", ")", "/"],
    &["-", "_", "=", "+", "\\", "?", ";", ":", "'", "\""],
    &[",", ".", "<", ">", "[", "]", "{", "}", "|", "`"]];
const LAST_SHIFT: &[&str] = &["?123", "SHIFT", "space", "clear", "\u{232b}", "Search"];
const LAST_CAPS: &[&str] = &["?123", "CAPS", "space", "clear", "\u{232b}", "Search"];
const LAST_ABC: &[&str] = &["ABC", "SHIFT", "space", "clear", "\u{232b}", "Search"];
const NEW: GridRef = &[L_UPPER[0], L_UPPER[1], L_UPPER[2], L_UPPER[3], LAST_SHIFT]; // letters + shift-on
const OLD_LOWER: GridRef = &[L_LOWER[0], L_LOWER[1], L_LOWER[2], L_LOWER[3], LAST_SHIFT];
const OLD_CAPS: GridRef = &[L_UPPER[0], L_UPPER[1], L_UPPER[2], L_UPPER[3], LAST_CAPS];
const OLD_SYM: GridRef = &[SYM[0], SYM[1], SYM[2], LAST_ABC];
const DELIBERATE_DELTAS: &[(&str, usize, GridRef, GridRef)] = &[
    ("K0-57", 2, OLD_LOWER, NEW),
    ("EX-SR-reopen", 2, OLD_LOWER, NEW),
    ("EX-SR-reopen", 3, OLD_LOWER, NEW), // Search never rebuilds: the delta persists
    ("EX-RP-off", 3, OLD_LOWER, NEW),
    ("EX-RP-caps", 5, OLD_CAPS, NEW),
    ("EX-RP-sym", 3, OLD_SYM, NEW),
    ("EX-RP-sym-clean", 4, OLD_LOWER, NEW),
    ("EX-RP-double", 4, OLD_CAPS, NEW),
    ("EX-RP-double", 5, OLD_CAPS, NEW),
    ("EX-RP-close-mid", 4, OLD_LOWER, NEW),
    ("EX-RP-sym-shifted", 4, OLD_SYM, NEW),
    ("EX-RP-shift-label", 2, OLD_LOWER, NEW),
];
fn to_grid(g: GridRef) -> Grid {
    g.iter().map(|r| r.iter().map(|c| c.to_string()).collect()).collect()
}

#[test]
fn map_osk_legacy_replays_the_1_5_26_golden_exactly() {
    let fx = load();
    let cases = fx["output"].as_array().unwrap();
    assert!(cases.len() >= 60, "corpus {}", cases.len());
    let mut n = 0usize;
    for case in cases.iter() { replay_case(false, case, &mut n); }
    println!("legacy replay: {} cases, {} snapshots, byte-equal to the 1.5.26 golden", cases.len(), n);
}

#[test]
fn map_osk_f4_fixed_replay_matches_golden_except_deliberate_deltas() {
    let fx = load();
    let cases = fx["output"].as_array().unwrap();
    let mut n = 0usize;
    for case in cases.iter() { replay_case(true, case, &mut n); }
    // Non-vacuity: deltas real, listed, and every one actually diverged above.
    assert!(!DELIBERATE_DELTAS.is_empty());
    for (id, si, old, new) in DELIBERATE_DELTAS {
        assert_ne!(to_grid(old), to_grid(new), "{id}[{si}] tabled old == new");
    }
    let ids: Vec<&str> = DELIBERATE_DELTAS.iter().map(|e| e.0).collect();
    assert!(ids.contains(&"K0-57"), "the K0 Q5 case must be tabled");
    println!("fixed replay: {} cases, {} snapshots, F4 deltas applied at {} snapshots", cases.len(), n, DELIBERATE_DELTAS.len());
}

#[test]
fn map_osk_corpus_is_not_vacuous() {
    let fx = load();
    let cases = fx["output"].as_array().unwrap();
    let case_by = |id: &str| cases.iter().find(|c| c["id"] == id).expect(id);
    // both rendered letter cases, both layers, both shift labels:
    let all = cases.iter().flat_map(|c| c["snapshots"].as_array().unwrap().clone())
        .flat_map(|s| s["labels"].as_array().unwrap().clone())
        .flat_map(|r| r.as_array().unwrap().clone()).collect::<Vec<_>>();
    let has = |l: &str| all.iter().any(|v| v == l);
    assert!(has("Q") && has("q") && has("?123") && has("ABC") && has("SHIFT") && has("CAPS") && has("!") && has("`"));
    // Search fired and blank Search never fired (trim quirk):
    assert!(case_by("K0-56")["snapshots"].as_array().unwrap().iter().any(|s| s["searched"] == "tacos"));
    assert!(case_by("EX-SR-blank")["snapshots"].as_array().unwrap().iter().all(|s| s["searched"].is_null()));
    // backspace at start is a no-op; typing survives close (fallback quirk):
    assert_eq!(case_by("EX-BC-bs-at-start")["snapshots"].as_array().unwrap().last().unwrap()["value"], "");
    assert_eq!(case_by("EX-RP-close-mid")["snapshots"][3]["value"], "Ab");
    // the 700 ms boundary case exists (mutation bait for the double-tap window):
    case_by("EX-BND-700");
    // the golden really contains stale labels after reopen (F4's old side is real):
    let k = case_by("K0-57");
    let snaps = k["snapshots"].as_array().unwrap();
    assert_eq!(snaps[2]["shift"], true);
    assert_eq!(grid(&snaps[2]["labels"])[1][0], "q");
}
