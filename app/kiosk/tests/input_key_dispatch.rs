// D2 gate: the hardware-keydown dispatch table (src/input/key_dispatch.rs +
// key_surfaces.rs + keys.rs) replayed against `tests/fixtures/keydown_k0.json`, which
// `tools/recorder/record_keydown.mjs` produces by executing the REAL 1.5.26 keydown
// handlers (sliced verbatim out of app/ui/**) in a node:vm with a stub DOM.
//
// So every row below is a RECORDED expectation: the key, the precondition state, the
// listener hits, the effects (as action tokens), and whether the default got prevented.
// Only two kinds of row are hand-derived and they say so: (a) the D37-Q7 text-edit rows
// at the bottom (1.5.26 has no handler for ←/→/Home/End/Delete — the recorder proves no
// listener consumed them and the default was left alone; the routing to a TextEdit action
// is the owner ruling, and the caret itself is D8/D9), and (b) the D31 / F5 / non-vacuity
// assertions, which are properties of the corpus rather than K0 §5 rows.
//
// Fixture rows marked `glue` still run the real handler body; only the enclosing factory
// plumbing (promptText's `finish`, choosePerson's `cancel`, the Ctrl+Alt+T loader promise)
// is transcribed. `DomRemove:*` tokens are DOM plumbing inside the real
// `clearListsPrompt`/`closePicker`, performed by the Rust Resolve* actions instead, so
// they are filtered from the comparison.
use dashgo_kiosk::input::key_dispatch::{self as kd, Action, AppState, Focus, Household, House, Prompt, Surf, Target};
use dashgo_kiosk::input::keys::KeyEvent;
use serde_json::Value;

fn fixture() -> Value {
    let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/keydown_k0.json");
    serde_json::from_str(&std::fs::read_to_string(p).expect("fixture present; run tools/recorder/record_keydown.mjs")).expect("valid json")
}

/// `DomRemove:<id>` = the DOM detach inside the real clearListsPrompt/closePicker.
fn recorded_actions(row: &Value) -> Vec<String> {
    row["actions"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).filter(|a| !a.starts_with("DomRemove:")).collect()
}

/// Q45/Q46/Q47 (owner ruling D51, 2026-11-30: "I'd rather them be fixed and correct rather than
/// 1:1 with 1.5.26") — the recorded 1.5.26 rows this lane DELIBERATELY moved. `(case id, recorded
/// output, new output)`. The replay test reads it in both directions: a row absent here must still
/// equal its recording, and a row present here must NOT (a listed case that still matches 1.5.26
/// means the fix was lost). No recorded case is ever deleted from the fixture.
///
/// * Q45 — one `Escape` closed EVERY open surface (no 1.5.26 listener stops the key). It now
///   closes only the top one (`key_dispatch::escape_owner`).
/// * Q46 — the same rule at the model level: the Lists prompt's dismissal no longer also closes
///   the Lists app in the same press.
/// * Q47 — the PIN keypad no longer accepts a chorded digit (`pin_digit_shift`), and
///   Ctrl+Alt+Shift+(t|T) no longer takes the Ctrl+Alt+T terminal path.
const DELIBERATE_DELTAS: &[(&str, &[&str], &[&str], Option<bool>)] = &[
    // Q46: 1.5.26 resolved the prompt AND closed Lists in one press; now only the prompt.
    ("K1_escape_prompt_and_lists_open", &["HideOsk", "Resolve(\"milk\")", "CloseLists"], &["HideOsk", "Resolve(\"milk\")"], None),
    // Q45: the keypad is the top surface, so radar (K2) / the prompt + Lists (K13) survive.
    ("K2_escape_pin_and_radar", &["CloseKeypad", "CloseRadar"], &["CloseKeypad"], None),
    ("K13_escape_pin_and_prompt", &["CloseKeypad", "HideOsk", "Resolve(\"milk\")", "CloseLists"], &["CloseKeypad"], None),
    // Q45: seven closes for one press; the Family Board's open form is the top surface.
    ("K3_escape_everything_open", &["CloseLists", "HideOsk", "Render", "CloseBoard", "CloseRadar", "CloseFitSheet", "CloseLauncher"], &["HideOsk", "Render"], None),
    ("K4_escape_repeat_everything", &["CloseLists", "HideOsk", "Render", "CloseBoard", "CloseRadar", "CloseFitSheet", "CloseLauncher"], &["HideOsk", "Render"], None),
    // Q47: a Shift+digit chord no longer types into the PIN (and consumes nothing).
    ("pin_digit_shift", &["Draw(3)"], &[], Some(false)),
    // Q47: Ctrl+Alt+Shift+T no longer takes the Ctrl+Alt+T terminal path.
    ("ctlaltt_upper", &["LazyOpenCtrl", "OpenTerminal"], &[], Some(false)),
];

/// Q47's PIN-value deltas, same two-way rule: `(case id, recorded value, new value)`.
const PIN_DELTAS: &[(&str, &str, &str)] = &[("pin_digit_shift", "125", "12")];

fn delta_for(id: &str) -> Option<&'static (&'static str, &'static [&'static str], &'static [&'static str], Option<bool>)> {
    DELIBERATE_DELTAS.iter().find(|e| e.0 == id)
}
fn pin_delta_for(id: &str) -> Option<&'static (&'static str, &'static str, &'static str)> {
    PIN_DELTAS.iter().find(|e| e.0 == id)
}

fn tokens(v: &[Action]) -> Vec<String> {
    v.iter().map(Action::token).collect()
}
fn target_of(s: &str) -> Target {
    match s {
        "radarfull" => Target::RadarRoot,
        "mapsearch" => Target::MapSearch,
        "row" => Target::EventMapRow,
        "pill" => Target::HealthPill,
        _ => Target::Document,
    }
}

/// Rebuild the precondition state the recorder drove the JS with. Each fixture row's `id`
/// names its arm (`familyboard_escape_form`, `pin_enter_short`, `rove_ArrowLeft_1_3`, …);
/// the recorded `live` list is taken from the fixture, never re-derived.
fn state_for(id: &str) -> AppState {
    let mut s = AppState::default();
    let kitchen = id.starts_with('K') && id.contains('_');
    if kitchen {
        s.lists_open = true;
        s.family_open = true;
        s.family = House { form: true, ..Default::default() };
        s.chalkboard_open = true;
        s.radar_open = true;
        s.fit_open = true;
        s.launcher_open = true;
        s.ctrl_token = true;
        s.row_count = 3;
        s.row_active = 1;
        if id.contains("pin") {
            s.pin_open = true;
            s.pin_value = "12".into();
        }
        if id.contains("prompt") {
            s.prompt = Some(Prompt::Text { value: "eggs".into(), initial: "milk".into() });
        }
        return s;
    }
    // ---- per-surface rows ----
    if id.starts_with("prompt") || id.starts_with("confirm") {
        s.prompt = Some(if id.starts_with("confirm") { Prompt::Confirm } else { Prompt::Text { value: if id.contains("empty") { String::new() } else { "eggs".into() }, initial: "milk".into() } });
        return s;
    }
    if id.starts_with("shell") {
        s.lists_open = !id.contains("closed");
        if id.contains("prompt") {
            s.prompt = Some(Prompt::Confirm);
        }
        return s;
    }
    if id.starts_with("picker") {
        s.picker_open = true;
        return s;
    }
    for (name, app) in [("familyboard", Household::FamilyBoard), ("maintenance", Household::Maintenance), ("routines", Household::Routines), ("chorewheel", Household::ChoreWheel)] {
        if !id.starts_with(name) {
            continue;
        }
        let open = !id.contains("closed");
        let arm = id.rsplit('_').next().unwrap_or("").to_string();
        let st = match arm.as_str() {
            "confirm" => House { confirm: true, ..Default::default() },
            "form" | "enter" | "open" => House { form: true, ..Default::default() },
            "inboxPrompt" => House { inbox_prompt: true, ..Default::default() },
            "inboxDraft" => House { inbox_draft: true, ..Default::default() },
            "inboxConfirm" => House { inbox_confirm: true, ..Default::default() },
            _ => House::default(),
        };
        let st = if id.ends_with("_enter_open") { House { form: true, ..Default::default() } } else { st };
        match app {
            Household::FamilyBoard => {
                s.family_open = open;
                s.family = st;
            }
            Household::Maintenance => {
                s.maintenance_open = open;
                s.maintenance = st;
            }
            Household::Routines => {
                s.routines_open = open;
                s.routines = st;
            }
            Household::ChoreWheel => {
                s.chore_open = open;
                s.chore = st;
            }
        }
        return s;
    }
    if id.starts_with("pin") {
        s.pin_open = !id.contains("closed");
        s.pin_value = match id {
            "pin_digit_overflow" => "12345678",
            "pin_enter_short" => "123",
            "pin_enter_ok" | "pin_backspace" => "1234",
            "pin_backspace_empty" => "",
            _ => "12",
        }
        .into();
        return s;
    }
    if id.starts_with("map") {
        return s;
    }
    if id.starts_with("ctlaltt") {
        s.ctrl_locked = id.contains("locked");
        s.ctrl_token = !s.ctrl_locked;
        return s;
    }
    if id.starts_with("launcher") {
        s.launcher_open = !id.contains("closed");
        return s;
    }
    if id.starts_with("fit") {
        s.fit_open = !id.contains("closed");
        return s;
    }
    if id.starts_with("radar") {
        s.radar_open = !id.contains("closed");
        return s;
    }
    if id.starts_with("board") {
        s.chalkboard_open = !id.contains("closed");
        s.chalkboard_clear_confirm = id.contains("confirm");
        return s;
    }
    if id.starts_with("rove") {
        let mut it = id.split('_');
        it.next();
        let _k = it.next().unwrap_or("");
        let act: i32 = it.next().unwrap_or("-1").parse().unwrap_or(-1);
        let n: usize = it.next().unwrap_or("0").parse().unwrap_or(0);
        s.row_count = n;
        s.row_active = act;
        return s;
    }
    if id.starts_with("pill") {
        s.pill_hidden = id.contains("hidden");
        return s;
    }
    if id.starts_with("overlay") {
        s.overlay_open = !id.contains("none");
        s.map_full_open = id.contains("mapfull");
        return s;
    }
    if id.starts_with("sleep") {
        s.sleeping = id == "sleep_wake" || id == "sleep_escape";
        s.sleep_pending_off = id.contains("pending");
        return s;
    }
    panic!("no precondition builder for fixture row {id}");
}

fn event_of(row: &Value) -> KeyEvent {
    let e = &row["event"];
    KeyEvent::synthetic(e["key"].as_str().unwrap())
        .with_mods(e["ctrl"].as_bool().unwrap(), e["alt"].as_bool().unwrap(), e["shift"].as_bool().unwrap())
        .let_repeat(e["repeat"].as_bool().unwrap())
}

trait Repeat {
    fn let_repeat(self, b: bool) -> KeyEvent;
}
impl Repeat for KeyEvent {
    fn let_repeat(self, b: bool) -> KeyEvent {
        if b {
            self.repeating()
        } else {
            self
        }
    }
}

fn run(row: &Value) -> (AppState, KeyEvent) {
    let id = row["id"].as_str().unwrap();
    let mut st = state_for(id);
    st.live = row["live"].as_array().unwrap().iter().flat_map(|l| Surf::from_fixture(l.as_str().unwrap())).collect();
    st.target = target_of(row["target"].as_str().unwrap());
    (st, event_of(row))
}

#[test]
fn every_k0_row_replays_the_recorded_actions_in_recorded_order() {
    let rows = fixture()["rows"].as_array().unwrap().clone();
    assert!(rows.len() >= 100, "recorder produced {} rows", rows.len());
    let mut seen_surfaces = 0usize;
    let mut failures: Vec<String> = vec![];
    let mut seen_deltas: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for row in &rows {
        let id = row["id"].as_str().unwrap();
        let (st, ev) = run(row);
        let out = kd::dispatch(&st, &ev);
        let want = recorded_actions(row);
        let new = tokens(&out.actions);
        let mut want_pd = row["defaultPrevented"].as_bool().unwrap();
        match delta_for(id) {
            Some(e) => {
                seen_deltas.insert(e.0.to_string());
                if new.iter().map(String::as_str).collect::<Vec<_>>() != e.2 {
                    failures.push(format!("{id}: new {:?} != DELIBERATE_DELTAS new {:?}", new, e.2));
                }
                if want.iter().map(String::as_str).collect::<Vec<_>>() != e.1 {
                    failures.push(format!("{id}: recorded {want:?} != DELIBERATE_DELTAS old {:?}", e.1));
                }
                if new == want {
                    failures.push(format!("{id}: listed as a Q45/Q46/Q47 delta but still equals the 1.5.26 recording"));
                }
                if let Some(pd) = e.3 {
                    want_pd = pd; // the delta also moved whether the default was prevented
                }
            }
            None => {
                if new != want {
                    failures.push(format!("{id}: actions {new:?} != recorded {want:?}"));
                }
            }
        }
        if out.prevent_default != want_pd {
            failures.push(format!("{id}: preventDefault {} != recorded {}", out.prevent_default, want_pd));
        }
        if out.stop_propagation != row["stopPropagation"].as_bool().unwrap() {
            failures.push(format!("{id}: stopPropagation {} != recorded {}", out.stop_propagation, row["stopPropagation"].as_bool().unwrap()));
        }
        if let Some(after) = row["stateAfter"].as_object() {
            if let Some(v) = after.get("value") {
                // The keypad snapshot only exists while its capture listener is live
                // (`pin_digit_closed` records the untouched value with no listener at all).
                assert_eq!(out.pin.is_some(), st.live.contains(&Surf::PinKeypad), "{id} keypad liveness");
                let got = out.pin.unwrap_or_else(|| (st.pin_value.clone(), st.pin_notice.clone()));
                let want_v = v.as_str().unwrap_or_default();
                match pin_delta_for(id) {
                    Some(p) => {
                        seen_deltas.insert(p.0.to_string());
                        if got.0 != p.2 {
                            failures.push(format!("{id}: new pin value {:?} != DELIBERATE_DELTAS new {:?}", got.0, p.2));
                        }
                        if want_v != p.1 {
                            failures.push(format!("{id}: recorded pin value {want_v:?} != DELIBERATE_DELTAS old {:?}", p.1));
                        }
                        if got.0 == want_v {
                            failures.push(format!("{id}: listed as a Q47 PIN delta but still equals the 1.5.26 recording"));
                        }
                    }
                    None => {
                        if got.0 != want_v {
                            failures.push(format!("{id}: pin value {:?} != recorded {want_v:?}", got.0));
                        }
                    }
                }
                if got.1 != after["notice"].as_str().unwrap() {
                    failures.push(format!("{id}: pin notice {:?} != recorded {:?}", got.1, after["notice"]));
                }
            }
            if let Some(serial) = after.get("serial") {
                if out.wake_bumps != serial.as_u64().unwrap() as u32 {
                    failures.push(format!("{id}: wake serial bumps {} != recorded {}", out.wake_bumps, serial));
                }
            }
            if row["surface"].as_str().unwrap() == "lists_prompt" {
                if out.prompt_closed != after["promptCleared"].as_bool().unwrap() {
                    failures.push(format!("{id}: prompt cleared {} != recorded {}", out.prompt_closed, after["promptCleared"]));
                }
            }
        }
        seen_surfaces += 1;
    }
    // A listed case the fixture no longer carries would silently stop being checked.
    for e in DELIBERATE_DELTAS.iter().map(|e| e.0).chain(PIN_DELTAS.iter().map(|e| e.0)) {
        if !seen_deltas.contains(e) {
            failures.push(format!("DELIBERATE_DELTAS names {e}, which no recorded row carries"));
        }
    }
    assert_eq!(failures.len(), 0, "{} mismatch(es):\n{}", failures.len(), failures.join("\n"));
    assert_eq!(seen_surfaces, rows.len());
}

#[test]
fn every_k0_row_label_has_a_recorded_row() {
    let rows = fixture()["rows"].as_array().unwrap().clone();
    let mut labels = std::collections::BTreeSet::new();
    for r in &rows {
        labels.insert(r["k0"].as_str().unwrap().split('-').next().unwrap().to_string());
    }
    for n in 1..=19 {
        assert!(labels.contains(&format!("row{n}")), "K0 §5 row {n} has no recorded case");
    }
    // The 17 listeners group into the plan's 10 surfaces; every listener file must appear.
    let srcs: Vec<String> = rows.iter().flat_map(|r| r["sources"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string())).collect();
    for f in ["lists-actions.js", "lists-people.js", "family-board.js", "maintenance.js", "routines.js", "chore-wheel.js", "control-people-pin-keypad.js", "radar-overlay.js", "app-launcher.js", "dashboard-fit.js", "popup-overlays.js", "settings-display-sleep.js", "map-interactive.js", "event-maps.js", "health-warning-actions.js", "chalkboard.js", "control-lazy-loader.js"] {
        assert!(srcs.iter().any(|s| s.contains(f)), "no recorded listener from {f}");
    }
}

#[test]
fn q45_one_escape_closes_only_the_top_surface() {
    // The recording proves the 1.5.26 shape: no listener stops the key, and the "kitchen sink"
    // rows fire 6+ closes for ONE Escape. DELIBERATE DELTA (Q45/Q46, owner D51): the native table
    // routes Escape to the top surface only — see `DELIBERATE_DELTAS`.
    let rows = fixture()["rows"].as_array().unwrap().clone();
    assert!(rows.iter().all(|r| r["stopPropagation"].as_bool().unwrap() == false));
    let multi = rows.iter().filter(|r| r["actions"].as_array().unwrap().len() >= 4).count();
    assert!(multi >= 2, "expected the multi-action cascade rows (K1/K3/K13), found {multi}");

    let (_, ev) = run(rows.iter().find(|r| r["id"] == "K3_escape_everything_open").unwrap());
    let mut st = state_for("K3_escape_everything_open");
    st.live = vec![Surf::OverlayIdle, Surf::DisplayWake, Surf::ListsShell, Surf::FamilyBoard, Surf::Chalkboard, Surf::RadarClose, Surf::FitSheet, Surf::ControlTerminal, Surf::AppLauncher];
    let out = kd::dispatch(&st, &ev);
    // The two passive capture hooks and Ctrl+Alt+T still see the key (they close nothing); every
    // other Escape listener is skipped: the app shell is the top surface and its form arm answers.
    assert_eq!(out.hits, vec![Surf::OverlayIdle, Surf::DisplayWake, Surf::FamilyBoard, Surf::ControlTerminal], "only the top surface runs");
    assert_eq!(out.actions, vec![Action::HideOsk, Action::ReRender], "one surface, one cascade step");
    assert!(out.actions.iter().all(|a| !matches!(a, Action::CloseListsApp | Action::CloseChalkboard | Action::CloseRadar | Action::CloseFitSheet | Action::CloseAppLauncher)));

    // Q46 at the model level: a Lists text prompt is the top surface, so the press resolves the
    // prompt and the Lists app stays open (1.5.26 recorded both in one press — K1/K13).
    let mut st = AppState::default();
    st.live = vec![Surf::ListsPrompt, Surf::ListsShell];
    st.lists_open = true;
    st.prompt = Some(Prompt::Text { value: "eggs".into(), initial: "milk".into() });
    let out = kd::dispatch(&st, &KeyEvent::synthetic("Escape"));
    assert_eq!(out.actions, vec![Action::HideOsk, Action::ResolvePrompt("milk".into())], "Escape leaves the prompt only");
    assert!(!out.actions.contains(&Action::CloseListsApp), "the Lists app must survive Q46's Escape");

    // The keypad sits above the prompt: with both open it is the one that answers.
    st.pin_open = true;
    st.pin_value = "12".into();
    st.live = vec![Surf::PinKeypad, Surf::ListsPrompt, Surf::ListsShell];
    let out = kd::dispatch(&st, &KeyEvent::synthetic("Escape"));
    assert_eq!(out.actions, vec![Action::PinClose], "the keypad is the top surface");
    assert!(!out.prompt_closed);
}

#[test]
fn ctrl_alt_t_is_never_swallowed_by_another_surface() {
    // Plan §T7: kiosk.sh intercepts Ctrl+Alt+T before the app, so the app must only ever
    // ask for the terminal (or the unlock message) and never a close/hide.
    let rows = fixture()["rows"].as_array().unwrap().clone();
    for r in rows.iter().filter(|r| r["event"]["ctrl"].as_bool().unwrap() && r["event"]["alt"].as_bool().unwrap()) {
        let id = r["id"].as_str().unwrap();
        let (st, ev) = run(r);
        let out = kd::dispatch(&st, &ev);
        for a in &out.actions {
            assert!(matches!(a, Action::ControlOpenFlow | Action::ControlTerminal | Action::ControlMsg(_)), "{id}: Ctrl+Alt chord produced {a:?}");
        }
    }
}

#[test]
fn d25_f5_clearing_a_focused_osk_field_always_hides_the_keyboard() {
    // The only D25 fix with a hardware-keydown leg: every recorded row that clears the
    // focused OSK field must also hide the keyboard (1.5.26 already does on the Lists
    // prompt leg and the household form legs; chore-wheel has no form leg at all).
    let rows = fixture()["rows"].as_array().unwrap().clone();
    let mut checked = 0usize;
    for r in &rows {
        let (st, ev) = run(r);
        let out = kd::dispatch(&st, &ev);
        let clears_field = out.actions.iter().any(|a| matches!(a, Action::ResolvePrompt(_) | Action::ResolveConfirm(_)));
        if clears_field {
            assert!(out.actions.contains(&Action::HideOsk), "{}: cleared the OSK target without HideOsk", r["id"]);
            checked += 1;
        }
    }
    assert!(checked >= 6, "expected the prompt/modal legs to exercise F5, saw {checked}");
}

#[test]
fn d31_microsoft_to_do_key_rows_are_dropped() {
    // D31: Microsoft To Do is Do Not Port. Its keyboard rows in the K0 ledger are the two
    // `#ctrltodo` submit rows (ui/js/control-todo.js:192 Microsoft client-ID field with
    // oskSetSubmit "Link" → linkAccount.click() at :202, and control-todo.js:240 new-list
    // name with submit "Create" while Microsoft sync is active) — neither is a hardware
    // keydown listener, and no ported row may come from control-todo.js.
    let rows = fixture()["rows"].as_array().unwrap().clone();
    let srcs: Vec<String> = rows.iter().flat_map(|r| r["sources"].as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_string())).collect();
    assert!(!srcs.iter().any(|s| s.contains("control-todo")), "a Microsoft To Do row leaked into the keydown table");
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert!(ids.iter().all(|i| !i.contains("todo") && !i.contains("microsoft")));
}

#[test]
fn d37_q7_caret_keys_route_to_text_edit_only_on_non_readonly_fields() {
    // HAND-DERIVED (owner ruling D37 Q7): 1.5.26 has no handler for these keys, which the
    // recorded K6/K7 rows prove (no action, default not prevented). The native kiosk
    // routes them to a text-edit action; the caret model itself is D8/D9.
    for (k, want) in [("ArrowLeft", Action::TextEdit(kd::TextEditKind::Left)), ("ArrowRight", Action::TextEdit(kd::TextEditKind::Right)), ("Home", Action::TextEdit(kd::TextEditKind::LineStart)), ("End", Action::TextEdit(kd::TextEditKind::LineEnd)), ("Delete", Action::TextEdit(kd::TextEditKind::ForwardDelete))] {
        let mut s = AppState::default();
        s.focus = Focus::HouseholdField;
        s.live = vec![Surf::OverlayIdle, Surf::ListsShell, Surf::FamilyBoard];
        s.lists_open = true;
        s.family_open = true;
        let out = kd::dispatch(&s, &KeyEvent::synthetic(k));
        assert_eq!(out.actions, vec![want.clone()], "{k} on a household field");
        assert!(!out.prevent_default, "{k}: 1.5.26 left the native edit to the browser");
        for f in [Focus::Nothing, Focus::ListsPromptField, Focus::ReadOnlyField] {
            let mut s2 = s.clone();
            s2.focus = f;
            assert_eq!(kd::dispatch(&s2, &KeyEvent::synthetic(k)).actions, vec![], "{k} must not route with focus {f:?}");
        }
    }
    // Backspace is not part of the Q7 set and no surface outside the PIN keypad eats it.
    let mut s = AppState { focus: Focus::HouseholdField, ..AppState::default() };
    s.live = vec![Surf::PinKeypad];
    s.pin_open = true;
    s.pin_value = "5".into();
    assert_eq!(kd::dispatch(&s, &KeyEvent::synthetic("Backspace")).actions, vec![Action::PinErase { display: 0 }]);
    s.live = vec![];
    assert!(kd::dispatch(&s, &KeyEvent::synthetic("Backspace")).actions.is_empty());
}

#[test]
fn q47_modifier_chords_never_type_a_pin_or_take_the_terminal() {
    // DELIBERATE DELTA (Q47, owner D51). 1.5.26 guards the keypad with `/^\d$/.test(event.key)`
    // only (`control-people-pin-keypad.js:103-110`), so a keypad emitting `key:"5"` with Shift held
    // appended a digit (recorded row `pin_digit_shift`), and the Ctrl+Alt+T listener lowercased
    // `key` without checking Shift (`control-lazy-loader.js:97`), so Ctrl+Alt+Shift+T opened a
    // terminal. Both chords are now inert.
    let mut st = AppState::default();
    st.live = vec![Surf::PinKeypad];
    st.pin_open = true;
    st.pin_value = "12".into();
    for (ctrl, alt, shift) in [(false, false, true), (true, false, false), (false, true, false), (true, true, false)] {
        let ev = KeyEvent::synthetic("5").with_mods(ctrl, alt, shift);
        let out = kd::dispatch(&st, &ev);
        assert_eq!(out.actions, vec![], "chord ctrl={ctrl} alt={alt} shift={shift} must not type");
        assert_eq!(out.pin.as_ref().unwrap().0, "12", "the value is untouched");
        assert!(!out.prevent_default, "an ignored chord leaves the default alone");
    }
    // The unmodified digit still appends (non-vacuity).
    let out = kd::dispatch(&st, &KeyEvent::synthetic("5"));
    assert_eq!(out.actions, vec![Action::PinAppend { digit: 5, display: 3 }]);

    // Ctrl+Alt+T still works; Ctrl+Alt+Shift+T and Ctrl+Alt+Meta+T do not.
    let mut st = AppState::default();
    st.live = vec![Surf::ControlTerminal];
    st.ctrl_token = true;
    let t = KeyEvent::synthetic("t");
    assert_eq!(kd::dispatch(&st, &t.clone().with_mods(true, true, false)).actions, vec![Action::ControlOpenFlow, Action::ControlTerminal]);
    for (ctrl, alt, shift) in [(true, true, true), (false, true, false), (true, false, false)] {
        assert_eq!(kd::dispatch(&st, &t.clone().with_mods(ctrl, alt, shift)).actions, vec![], "ctrl={ctrl} alt={alt} shift={shift} must not open a terminal");
    }
    // The shifted KEY is a different chord too: Shift+Ctrl+Alt+t reports `T`.
    assert_eq!(kd::dispatch(&st, &KeyEvent::synthetic("T").with_mods(true, true, true)).actions, vec![]);
}

#[test]
fn dispatch_is_not_vacuous() {
    // Non-vacuity, measured on the corpus rather than asserted by hand: the table must
    // produce many distinct action vectors, both polarity outcomes, and ignored keys.
    let rows = fixture()["rows"].as_array().unwrap().clone();
    let mut vectors = std::collections::BTreeSet::new();
    let mut pd_true = 0usize;
    let mut ignored = 0usize;
    let mut digits = 0usize;
    for r in &rows {
        let (st, ev) = run(r);
        let out = kd::dispatch(&st, &ev);
        vectors.insert(tokens(&out.actions).join("|"));
        if out.prevent_default {
            pd_true += 1;
        } else {
            ignored += 1;
        }
        if out.actions.iter().any(|a| matches!(a, Action::PinAppend { .. })) {
            digits += 1;
        }
    }
    let non_empty = vectors.iter().filter(|v| !v.is_empty()).count();
    assert!(vectors.len() >= 35, "only {} distinct outcome vectors — the table is too flat", vectors.len());
    assert!(non_empty >= 25, "only {non_empty} distinct non-empty outcome vectors");
    assert!(pd_true >= 30 && ignored >= 25, "polarity split {pd_true}/{ignored}");
    assert!(digits >= 3);
    // A row nobody wrote a builder for would panic; a builder that ignored its arm would
    // collapse several ids onto one outcome, which the vector count above would catch.
    let ids: Vec<&str> = rows.iter().map(|r| r["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), std::collections::BTreeSet::<&str>::from_iter(ids.iter().copied()).len(), "duplicate fixture ids");
}
