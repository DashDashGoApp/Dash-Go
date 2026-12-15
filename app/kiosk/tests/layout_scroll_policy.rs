// C6c gates (part 1): the SCROLL ANCHOR lifecycle (app/ui/js/settings-scroll-lifecycle.js) and the
// CONTROL geometry anchor math + transaction (app/ui/js/settings-calendar-geometry.js), replayed
// state-machine exact against fixtures recorded by the recorder presets `scroll-anchor` (56
// sequences) and `scroll-geo` (64 sequences). Steps are the fixture's own call sequence (metrics ->
// capture -> wipe -> restore -> frame ...); the compared payload after every step is the exact
// decision stream (scrollTop writes as raw f64, anchor objects, rAF arm/fire, home sets, tx flags).
//
// D32 filter (documented in src/layout/scroll_policy.rs): the prewarm mechanics and the verify-jump
// fallback are filtered from BOTH sides via scroll_policy::skip_decision; nothing else is dropped,
// and none of those kinds occurs in these two fixtures at all (asserted below).
//
// Non-vacuity (computed from the fixtures, not asserted from prose):
//  * anchor: the `shift` family restores via the element anchor (scrollTop = wipe + (newTop -
//    captureRel)) while `removed` lands on the clamped numeric fallback — both write, to different
//    values; `gesture` writes nothing at all where the same steps without a move (`gestureTop`) do.
//  * geo: `cap*` families produce home / week (varying weekOffset+fractional ratio) / raw anchors
//    across the tables; `roundTrip` restores land on the shifted rows; `beginRace` leaves the tx
//    committed-but-not-restored (no st write) while `beginClose` restores.
use dashgo_kiosk::layout::scroll_anchor::{run_deferred_restore, AItem, ARoot, AnchorCtl};
use dashgo_kiosk::layout::scroll_geo::{anchor_from, capture_anchor, GeoAnchor, GeoHome, GeoTx, Row};
use dashgo_kiosk::layout::scroll_policy::{boot_current_week, load_json_strict, skip_decision};
use serde_json::{json, Value};
use std::collections::VecDeque;


/// JSON equality that compares numbers by value (the recorder writes `0`, the port emits `0.0`).
fn jeq(a: &Value, b: &Value) -> bool {
    use serde_json::Value::*;
    match (a, b) {
        (Number(x), Number(y)) => x.as_f64() == y.as_f64() || x.to_string() == y.to_string(),
        (Array(x), Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(p, q)| jeq(p, q)),
        (Object(x), Object(y)) => x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| jeq(v, w))),
        (Bool(x), Bool(y)) => x == y,
        (String(x), String(y)) => x == y,
        (Null, Null) => true,
        _ => false,
    }
}

/// Slice form for decision streams.
fn jeqv(a: &[Value], b: &[Value]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(p, q)| jeq(p, q))
}

fn load(name: &str) -> Value {
    // strict loader: see scroll_policy::load_json_strict (serde_json 1.0.154 fast-path ulp quirk)
    let src = std::fs::read_to_string(format!("{}/fixtures/layout/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap();
    load_json_strict(&src)
}

fn f(v: &Value, k: &str) -> f64 {
    v.get(k).and_then(Value::as_f64).unwrap_or(0.0)
}

// --------------------------------------------------------------- anchor replay
fn run_anchor_case(inp: &Value) -> (Vec<Vec<Value>>, Value) {
    let mut root = ARoot::default();
    let mut ctl = AnchorCtl::default();
    let mut last: Option<dashgo_kiosk::layout::scroll_anchor::Snapshot> = None;
    let mut rafq: VecDeque<(u64, dashgo_kiosk::layout::scroll_anchor::Snapshot, bool)> = VecDeque::new();
    let set_items = |items: &Value, root: &mut ARoot| {
        root.items = items
            .as_array()
            .unwrap()
            .iter()
            .map(|it| AItem {
                key: it.get("key").and_then(Value::as_str).map(|s| s.to_string()),
                top: f(it, "top"),
                bottom: f(it, "bottom"),
            })
            .collect();
    };
    root.rect_top = f(inp, "rt");
    root.rect_bottom = f(inp, "rb");
    root.scroll_height = f(inp, "sh");
    root.client_height = f(inp, "ch");
    root.scroll_top = f(inp, "top");
    set_items(&inp["items"], &mut root);
    let mut steps_out: Vec<Vec<Value>> = vec![vec![]];
    for s in inp["steps"].as_array().unwrap() {
        let mut out: Vec<Value> = vec![];
        match s["a"].as_str().unwrap() {
            "metrics" => {
                if let Some(v) = s.get("top").and_then(Value::as_f64) {
                    root.scroll_top = v;
                }
                if let Some(v) = s.get("rt").and_then(Value::as_f64) {
                    root.rect_top = v;
                }
                if let Some(v) = s.get("rb").and_then(Value::as_f64) {
                    root.rect_bottom = v;
                }
                if s.get("items").is_some() {
                    set_items(&s["items"], &mut root);
                }
                if let Some(v) = s.get("sh").and_then(Value::as_f64) {
                    root.scroll_height = v;
                }
                if let Some(v) = s.get("ch").and_then(Value::as_f64) {
                    root.client_height = v;
                }
                if let Some(v) = s.get("connected").and_then(Value::as_bool) {
                    root.connected = v;
                }
            }
            "capture" => {
                let a = ctl.capture(&root);
                out.push(json!({"t": "anchor", "k": a.key, "rel": a.relative_top, "fbt": a.fallback_top, "ep": a.input_epoch}));
                last = Some(a);
            }
            "restore" => {
                if let Some(snap) = last.clone() {
                    let tok = ctl.take_restore_token();
                    out.push(json!({"t": "rafArm"}));
                    rafq.push_back((tok, snap, true));
                }
            }
            "wipe" => root.scroll_top = 0.0,
            "input" => ctl.input_event(),
            "raf" => {
                while let Some((tok, snap, done)) = rafq.pop_front() {
                    run_deferred_restore(&ctl, &mut root, tok, &snap, done, false, &mut out);
                }
            }
            other => panic!("anchor step {other}"),
        }
        steps_out.push(out);
    }
    let final_v = json!({"st": root.scroll_top, "ep": ctl.epoch(), "conn": root.connected});
    (steps_out, final_v)
}

#[test]
fn scroll_anchor_sequences_replay_exactly() {
    let fx = load("scroll_anchor.json");
    assert!(fx["engine"].as_str().unwrap().starts_with("node v26"), "engine {}", fx["engine"]);
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 56);
    let mut mism = vec![];
    let (mut writes, mut distinct_st, mut anchor_objs) = (0usize, std::collections::BTreeSet::new(), 0usize);
    let skip_seen = output
        .iter()
        .flat_map(|o| o["steps"].as_array().unwrap().iter())
        .flat_map(|st| st.as_array().unwrap().iter())
        .filter(|d| skip_decision(d, 35000.0))
        .count();
    for (inp, want) in inputs.iter().zip(output) {
        let id = inp["id"].as_str().unwrap();
        let (got_steps, got_final) = run_anchor_case(inp);
        let want_steps = want["steps"].as_array().unwrap();
        assert_eq!(got_steps.len(), want_steps.len(), "{id}: step count");
        for (i, (g, w)) in got_steps.iter().zip(want_steps).enumerate() {
            let w: Vec<Value> = w.as_array().unwrap().iter().filter(|d| !skip_decision(d, 35000.0)).cloned().collect();
            let gs: Vec<Value> = g.iter().filter(|d| !skip_decision(d, 35000.0)).cloned().collect();
            if !jeqv(&gs, &w) {
                mism.push(format!("{id} step {i}: got {gs:?} want {w:?}"));
            }
            for d in &w {
                if d["t"] == "st" {
                    writes += 1;
                    distinct_st.insert(d["v"].as_f64().unwrap().to_bits().to_string());
                }
                if d["t"] == "anchor" {
                    anchor_objs += 1;
                }
            }
        }
        if !jeq(&want["final"], &got_final) {
            mism.push(format!("{id} final: got {got_final} want {}", want["final"]));
        }
    }
    assert!(mism.is_empty(), "{} anchor mismatches:\n{}", mism.len(), mism[..mism.len().min(6)].join("\n"));
    // Non-vacuity + skip-inertness: anchors and writes actually happen; no D32-skipped kind appears.
    assert!(writes > 20 && distinct_st.len() > 10, "anchor writes {writes} distinct {distinct_st:?}");
    assert!(anchor_objs > 30);
    assert_eq!(skip_seen, 0, "anchor fixture must not contain D32-skipped decisions");
}

// --------------------------------------------------------------- geo replay
fn rows_of(v: &Value) -> Vec<Row> {
    v.as_array().unwrap().iter().map(|r| Row { top: r[0].as_f64().unwrap(), height: r[1].as_f64().unwrap() }).collect()
}

fn run_geo_case(inp: &Value) -> (Vec<Vec<Value>>, Value) {
    let id = inp["id"].as_str().unwrap().to_string();
    // Recorder wiring: the alt/first/last tables run with renderCalendar + calendarAfterLayoutFit
    // stubs present; the .rt table runs without them (finishCommit lands inside the rAF). The
    // explicit `stubs` step toggles either way (renderStubs.* pins both sides on each table).
    let mut stubs = !id.ends_with(".rt");
    let mut rows = rows_of(&inp["rows"]);
    let mut cw = inp["cw"].as_i64().unwrap_or(-1);
    let mut home = GeoHome { top: 0.0, ready: inp["homeReady"].as_bool().unwrap_or(true), suspended: false };
    let mut st = f(inp, "initTop");
    let mut tx = GeoTx::default();
    let mut ctrl_show = true;
    let mut last: Option<GeoAnchor> = None;
    enum Raf {
        Outer(u64),
        Inner(u64),
    }
    let mut rafq: VecDeque<Raf> = VecDeque::new();
    let mut fit_serial: Option<u64> = None;
    let home_top = |rows: &Vec<Row>, cw: i64| -> f64 { if cw >= 0 { rows[cw as usize].top.max(0.0) } else { 0.0 } };
    let mut steps_out: Vec<Vec<Value>> = vec![vec![]];
    for s in inp["steps"].as_array().unwrap() {
        let mut out: Vec<Value> = vec![];
        match s["a"].as_str().unwrap() {
            "metrics" => {
                if let Some(v) = s.get("top").and_then(Value::as_f64) {
                    st = v;
                }
                if s.get("rows").is_some() {
                    rows = rows_of(&s["rows"]);
                    cw = s.get("cw").map(|v| v.as_i64().unwrap()).unwrap_or(cw);
                }
            }
            "capture" => {
                let a = capture_anchor(&rows, cw, home, st);
                out.push(a.to_decision());
                last = Some(a);
            }
            "restore" => {
                if cw >= 0 {
                    // calendarGeometryRestoreAnchor returns before any write when #currentweek is absent.
                    let a = match s.get("anchor") {
                        Some(v) if !v.is_null() => anchor_from(v),
                        _ => last.clone(),
                    };
                    dashgo_kiosk::layout::scroll_geo::restore_anchor(a.as_ref(), &rows, cw, home_top(&rows, cw), &mut out);
                }
            }
            "begin" | "begin2" => {
                let a = capture_anchor(&rows, cw, home, st);
                let prev_serial = tx.serial;
                tx.begin_preview(ctrl_show, a.clone(), &mut out);
                if tx.serial != prev_serial {
                    last = tx.anchor.clone(); // begin_preview only stores it when it actually began
                    home.suspended = true; // calendarScrollSnapSuspend(true) via the wrapped module fn
                }
            }
            "close" => {
                if let Some(serial) = tx.commit_after_close(&mut out) {
                    rafq.push_back(Raf::Outer(serial));
                }
            }
            "finish" => tx.finish_commit(s["s"].as_u64().unwrap(), &rows, cw, home_top(&rows, cw), &mut out),
            "ctrl" => ctrl_show = s["show"].as_bool().unwrap(),
            "homeSet" => {
                let n = f(s, "v");
                out.push(json!({"t": "home", "top": if n.is_finite() && n != 0.0 { n } else if n == 0.0 { 0.0 } else { 0.0 }}));
                home.top = if n.is_finite() && n >= 0.0 { n } else { 0.0 };
                home.ready = true;
            }
            "stubs" => stubs = s["v"].as_bool().unwrap(),
            "fitDone" => {
                if let Some(serial) = fit_serial.take() {
                    tx.finish_commit(serial, &rows, cw, home_top(&rows, cw), &mut out);
                }
            }
            "raf" => {
                // harness rafDrain semantics: the step runs only the frames queued BEFORE the
                // step; a frame armed by a fired frame runs in the NEXT raf step.
                let batch: Vec<Raf> = rafq.drain(..).collect();
                for job in batch {
                    out.push(json!({"t": "rafFire"}));
                    match job {
                        Raf::Outer(serial) => {
                            if let Some(s2) = tx.raf_outer(serial, &mut out) {
                                rafq.push_back(Raf::Inner(s2));
                            }
                        }
                        Raf::Inner(serial) => {
                            if let Some(s3) = tx.raf_inner(serial, stubs, &mut out) {
                                fit_serial = Some(s3);
                            } else {
                                tx.finish_commit(serial, &rows, cw, home_top(&rows, cw), &mut out);
                            }
                        }
                    }
                }
            }
            "timers" => {}
            other => panic!("geo step {other}"),
        }
        // scrollTop writes from the module apply to the live root (silent: no scroll events in
        // the subset); setCalendarScrollHomeTop updates the shared home state + readiness.
        for d in &out {
            match d["t"].as_str().unwrap_or("") {
                "st" => st = d["v"].as_f64().unwrap(),
                "home" => {
                    home.top = d["top"].as_f64().unwrap();
                    home.ready = true;
                }
                "homeSusp" => home.suspended = d["v"].as_bool().unwrap(),
                _ => {}
            }
        }
        steps_out.push(out);
    }
    let final_v = json!({
        "st": st, "now": 0.0,
        "tx": {"pending": tx.pending, "committing": tx.committing, "serial": tx.serial, "anchorNull": tx.anchor.is_none()},
        "home": {"top": home.top, "ready": home.ready, "suspended": home.suspended},
    });
    (steps_out, final_v)
}

#[test]
fn scroll_geo_sequences_replay_exactly() {
    let fx = load("scroll_geo.json");
    assert!(fx["engine"].as_str().unwrap().starts_with("node v26"));
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 64);
    let mut mism = vec![];
    let (mut kinds, mut st_writes) = (std::collections::BTreeSet::new(), 0usize);
    for (inp, want) in inputs.iter().zip(output) {
        let id = inp["id"].as_str().unwrap();
        let (got_steps, got_final) = run_geo_case(inp);
        let want_steps = want["steps"].as_array().unwrap();
        assert_eq!(got_steps.len(), want_steps.len(), "{id}: step count");
        for (i, (g, w)) in got_steps.iter().zip(want_steps).enumerate() {
            if !jeqv(g, w.as_array().unwrap()) {
                mism.push(format!("{id} step {i}: got {g:?} want {w}"));
            }
            for d in w.as_array().unwrap() {
                if d["t"] == "geoAnchor" {
                    kinds.insert(d["kind"].as_str().unwrap().to_string());
                }
                if d["t"] == "st" {
                    st_writes += 1;
                }
            }
        }
        let mut want_final = want["final"].clone();
        want_final["now"] = json!(got_final["now"]);
        if !jeq(&want_final, &got_final) {
            mism.push(format!("{id} final: got {got_final} want {want_final}"));
        }
    }
    assert!(mism.is_empty(), "{} geo mismatches:\n{}", mism.len(), mism[..mism.len().min(6)].join("\n"));
    assert!(kinds.len() == 3 && st_writes > 10, "geo kinds {kinds:?} writes {st_writes}");
}

#[test]
fn boot_current_week_decision_and_d32_filter() {
    // T3a #51 seam: the surviving boot decision is "position the list at #currentweek's top" —
    // exactly the value the idle controller then calls home. The nudge/retry mechanics are not ported.
    let d = boot_current_week(1404.0, 600.0, 1248.0).expect("content exists");
    assert_eq!(d.scroll_top, 1248.0);
    assert_eq!(d.home_top, 1248.0);
    assert!(boot_current_week(600.0, 600.0, 1248.0).is_none(), "no content -> no decision (no retry loop)");
    // D32 filter semantics: prewarm mechanics + jump drop; the comparable policy decisions never do.
    let skip = |d: Value, delay: f64| skip_decision(&d, delay);
    assert!(skip(json!({"t": "arm", "d": 400.0}), 35000.0));
    assert!(skip(json!({"t": "fire", "d": 34600.0}), 35000.0));
    assert!(skip(json!({"t": "arm", "d": 600.0}), 1000.0));
    assert!(skip(json!({"t": "prewarm", "top": 1.0}), 35000.0));
    assert!(skip(json!({"t": "clearPrewarm", "top": 0.0}), 35000.0));
    assert!(skip(json!({"t": "jump"}), 35000.0));
    assert!(!skip(json!({"t": "arm", "d": 35000.0}), 35000.0));
    assert!(!skip(json!({"t": "arm", "d": 700.0}), 35000.0)); // arrival check stays comparable
    assert!(!skip(json!({"t": "st", "v": 1.0}), 35000.0));
    assert!(!skip(json!({"t": "away", "v": true}), 35000.0));
}
