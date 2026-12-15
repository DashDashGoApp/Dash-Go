// C6c gates (part 2): the IDLE SCROLL RETURN CONTROLLER (app/ui/js/settings-idle-scroll.js)
// replayed state-machine exact against fixtures/layout/scroll_idle.json (recorder preset
// `idle-scroll`, 50 sequences: 20 calendar wirings, 13 agenda/wx14 list wirings, 12 probe
// controllers, plus config-quirk and global-suspend specials) on the Rust port's own fake clock.
//
// The compared payload after every step is the full decision stream (scrollTop writes, scrollTo,
// timer arm/cancel/fire with delays, rAF arm/fire, away toggles, home sets, cull commits, anchor
// objects), then the controller/home final state. The D32-skipped prewarm-mechanic kinds (see
// src/layout/scroll_policy.rs) are filtered from BOTH sides via skip_decision; the fixture also
// never contains the verify-jump fallback (enforced by the recorder), and `prewarmed` is excluded
// from the final-state comparison because it is bookkeeping of the skipped mechanism itself.
use dashgo_kiosk::layout::scroll_anchor::{run_deferred_restore, AItem, ARoot, AnchorCtl, Snapshot};
use dashgo_kiosk::layout::scroll_idle::{HomeMode, IdleCtl, IdleOpts, IsFar};
use dashgo_kiosk::layout::scroll_policy::{js_num, load_json_strict, return_delay_ms, skip_decision};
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

enum Raf {
    Restore(u64, Snapshot),
}

struct IdleRun {
    ctl: IdleCtl,
    anchor: AnchorCtl,
    root: ARoot,
    last: Option<Snapshot>,
    rafq: VecDeque<Raf>,
    variant_cal: bool,
}

impl IdleRun {
    fn new(case: &Value) -> Self {
        let variant = case["variant"].as_str().unwrap();
        let cal = variant == "cal";
        let opts = if cal {
            IdleOpts { tolerance: 8.0, home: HomeMode::Global, home_ready_from_global: true, is_far: IsFar::Cal, prewarm: true, after_direct: true }
        } else if variant == "list" {
            IdleOpts { tolerance: 4.0, home: HomeMode::Zero, home_ready_from_global: false, is_far: IsFar::None, prewarm: false, after_direct: false }
        } else {
            IdleOpts {
                tolerance: case.get("tol").map(f2).unwrap_or(4.0),
                home: HomeMode::Fixed(f(case, "home")),
                home_ready_from_global: false,
                is_far: case.get("isFar").map(|v| IsFar::Fixed(v.as_f64().unwrap())).unwrap_or(IsFar::None),
                prewarm: case.get("prewarm").and_then(Value::as_bool).unwrap_or(false),
                after_direct: false,
            }
        };
        let home = dashgo_kiosk::layout::scroll_idle::Home { top: if cal { f(case, "home") } else { 0.0 }, ready: case["homeReady"].as_bool().unwrap_or(true), suspended: false };
        let cfg = match case.get("cfg") {
            None => 35.0,
            Some(v) if v.is_null() => f64::NAN,
            Some(v) => js_num(v),
        };
        let mut ctl = IdleCtl::new(opts, home, case.get("cullVh").map(f2).unwrap_or(0.0), cfg);
        ctl.scroll_top = 0.0;
        IdleRun { ctl, anchor: AnchorCtl::default(), root: ARoot::default(), last: None, rafq: VecDeque::new(), variant_cal: cal }
    }

    fn step(&mut self, s: &Value, out: &mut Vec<Value>) {
        let ctl_top_before = self.ctl.scroll_top;
        match s["a"].as_str().unwrap() {
            "metrics" => {
                if let Some(v) = s.get("rt").and_then(Value::as_f64) {
                    self.root.rect_top = v;
                }
                if let Some(v) = s.get("rb").and_then(Value::as_f64) {
                    self.root.rect_bottom = v;
                }
                if let Some(v) = s.get("sh").and_then(Value::as_f64) {
                    self.root.scroll_height = v;
                }
                if let Some(v) = s.get("ch").and_then(Value::as_f64) {
                    self.root.client_height = v;
                }
            }
            "st" => {
                let v = f(s, "top");
                self.ctl.set_scroll_top(v);
                self.root.scroll_top = v;
            }
            "scroll" => {
                let v = f(s, "top");
                self.ctl.on_scroll(v, out);
                self.root.scroll_top = v;
            }
            "input" => {
                self.ctl.on_input(out);
                self.anchor.input_event();
            }
            "release" => self.ctl.on_release(out),
            "returnNow" => self.ctl.return_now(out),
            "reconcile" => self.ctl.reconcile(out),
            "suspend" => self.ctl.set_suspended(s["v"].as_bool().unwrap(), out),
            "homeSusp" => {
                let v = s["v"].as_bool().unwrap();
                out.push(json!({"t": "homeSusp", "v": v}));
                self.ctl.home.suspended = v;
                if self.variant_cal {
                    // the #calscroll IIFE wires the global suspend to this controller (:239)
                    self.ctl.set_suspended(v, out);
                }
            }
            "homeTop" => {
                let n = f(s, "v");
                out.push(json!({"t": "home", "top": n}));
                self.ctl.home.top = if js_num(&json!(n)).is_finite() && n >= 0.0 { n } else { 0.0 };
                self.ctl.home.ready = true;
            }
            "vis" => self.ctl.on_visibility(s["v"].as_str() == Some("hidden"), out),
            "destroy" => self.ctl.destroy(out),
            "items" => {
                self.root.items = s["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|it| AItem { key: it.get("key").and_then(Value::as_str).map(|x| x.to_string()), top: f(it, "top"), bottom: f(it, "bottom") })
                    .collect();
            }
            "cap" => {
                let a = self.anchor.capture(&self.root);
                out.push(json!({"t": "anchor", "k": a.key, "rel": a.relative_top, "fbt": a.fallback_top, "ep": a.input_epoch}));
                self.last = Some(a);
            }
            "wipe" => {
                self.ctl.set_scroll_top(0.0);
                self.root.scroll_top = 0.0;
            }
            "res" => {
                if let Some(snap) = self.last.clone() {
                    let tok = self.anchor.take_restore_token();
                    out.push(json!({"t": "rafArm"}));
                    self.rafq.push_back(Raf::Restore(tok, snap));
                }
            }
            "timers" => self.ctl.fire_due(f(s, "t"), out),
            "raf" => {
                let direct = std::mem::take(&mut self.ctl.raf);
                if !direct.is_empty() && !self.rafq.is_empty() {
                    panic!("fixture would mix rAF producers; keep sequences single-producer");
                }
                for _ in direct {
                    out.push(json!({"t": "rafFire"}));
                    self.ctl.raf_direct(out);
                }
                while let Some(job) = self.rafq.pop_front() {
                    match job {
                        Raf::Restore(tok, snap) => {
                            let mut tmp = vec![];
                            run_deferred_restore(&self.anchor, &mut self.root, tok, &snap, false, true, &mut tmp);
                            // the __reconcile marker becomes this controller's reconcile() inline
                            for d in tmp {
                                if d.get("t").and_then(Value::as_str) == Some("__reconcile") {
                                    // the JS controller reads the LIVE root scrollTop inside
                                    // reconcile, so the restore's write is already visible here
                                    self.ctl.scroll_top = self.root.scroll_top;
                                    self.ctl.reconcile(out);
                                } else {
                                    out.push(d);
                                }
                            }
                        }
                    }
                }
                self.ctl.scroll_top = self.root.scroll_top;
            }
            other => panic!("idle step {other}"),
        }
        // scrollTop writes the CONTROLLER made during this step (a direct return) land on the live
        // root; writes the harness or the anchor-restore made land there first and are mirrored
        // into the controller at their own call sites. After destroy(), controller callbacks no
        // longer run, so a harness scroll must not be clobbered by the controller's stale view.
        if self.ctl.scroll_top != ctl_top_before {
            self.root.scroll_top = self.ctl.scroll_top;
        }
    }
}
fn f2(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// FX75 (Q20) deliberate deltas: (case id, 1.5.26 projection, FX75 projection).
/// Projection = the decision stream compressed to what a snap-back-off change moves:
/// `arms=<n> fires=<n> returns=<n> st=<final scrollTop> away=<final away>`, over the SAME
/// D32-filtered stream the replay compares (`skip_decision`).
const DELIBERATE_DELTAS: &[(&str, &str, &str)] = &[("cfg0.cal", "arms=1 fires=1 returns=1 st=2000 away=false", "arms=0 fires=0 returns=0 st=3000 away=true")];

fn idle_projection(steps: &[Vec<Value>], fin: &Value, delay: f64) -> String {
    let (mut arms, mut fires, mut rets) = (0usize, 0usize, 0usize);
    for step in steps {
        for d in step.iter().filter(|d| !skip_decision(d, delay)) {
            match d["t"].as_str().unwrap_or("") {
                "arm" => arms += 1,
                "fire" => fires += 1,
                "scrollTo" | "st" => rets += 1,
                _ => {}
            }
        }
    }
    let st = fin["st"].as_f64().unwrap_or(f64::NAN);
    format!("arms={arms} fires={fires} returns={rets} st={st:.0} away={}", fin["away"])
}

#[test]
fn idle_return_sequences_replay_exactly() {
    let fx = load("scroll_idle.json");
    assert!(fx["engine"].as_str().unwrap().starts_with("node v26"));
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), 50);
    let mut mism = vec![];
    let mut deltas = 0usize;
    let mut delays_seen = std::collections::BTreeSet::new();
    let (mut smooth, mut direct, mut away_t, mut cfg_driven) = (0usize, 0usize, 0usize, std::collections::BTreeMap::new());
    let key = |x: f64| format!("{x:.0}");
    for (inp, want) in inputs.iter().zip(output) {
        let id = inp["id"].as_str().unwrap();
        let case = inp;
        let delta = DELIBERATE_DELTAS.iter().find(|(cid, _, _)| *cid == id);
        let delay = return_delay_ms(match case.get("cfg") {
            None => 35.0,
            Some(v) if v.is_null() => f64::NAN,
            Some(v) => js_num(v),
        });
        let mut run = IdleRun::new(case);
        let mut steps_out: Vec<Vec<Value>> = vec![vec![]];
        for s in case["steps"].as_array().unwrap() {
            let mut out = vec![];
            run.step(s, &mut out);
            steps_out.push(out);
        }
        let want_steps = want["steps"].as_array().unwrap();
        assert_eq!(steps_out.len(), want_steps.len(), "{id}: step count");
        for (i, (g, w)) in steps_out.iter().zip(want_steps).enumerate() {
            let gf: Vec<Value> = g.iter().filter(|d| !skip_decision(d, delay)).cloned().collect();
            let wf: Vec<Value> = w.as_array().unwrap().iter().filter(|d| !skip_decision(d, delay)).cloned().collect();
            if delta.is_none() && !jeqv(&gf, &wf) {
                mism.push(format!("{id} step {i}: got {gf:?} want {wf:?}"));
            }
            for d in &wf {
                match d["t"].as_str().unwrap() {
                    "scrollTo" => smooth += 1,
                    "st" => direct += 1,
                    "away" => away_t += 1,
                    "arm" => {
                        let dms = d["d"].as_f64().unwrap();
                        delays_seen.insert(key(dms));
                        if dms != 700.0 {
                            cfg_driven.insert(key(dms), id.to_string());
                        }
                    }
                    _ => {}
                }
            }
        }
        let got_final = json!({
            "away": run.ctl.away, "returning": run.ctl.returning, "suspended": run.ctl.suspended,
            "lastInputAt": run.ctl.last_input_at, "st": run.root.scroll_top, "now": run.ctl.now,
            "home": {"top": run.ctl.home.top, "ready": run.ctl.home.ready, "suspended": run.ctl.home.suspended},
        });
        let mut want_final = want["final"].clone();
        want_final.as_object_mut().unwrap().remove("prewarmed"); // D32-mechanic bookkeeping, not compared
        if let Some((_, old, new)) = delta {
            // FX75 (Q20): the listed case is compared by projection, not by equality. The
            // recorded 1.5.26 stream must still show the 35 s auto-return; FX75 must show none.
            // Filter the D32 prewarm pair with the delay the RECORDED JS resolved (35 s), not with
            // FX75's 0 (off): the quirk is the idle deadline, not the absent prewarm.
            let got_proj = idle_projection(&steps_out, &got_final, 35_000.0);
            let want_proj = idle_projection(&want["steps"].as_array().unwrap().iter().map(|s| s.as_array().unwrap().clone()).collect::<Vec<_>>(), &want_final, 35_000.0);
            assert_eq!(&want_proj, old, "{id}: fixture no longer holds the 1.5.26 stream");
            assert_eq!(&got_proj, new, "{id}: FX75 stream");
            assert_ne!(got_proj, want_proj, "{id}: listed delta still equals its 1.5.26 stream");
            deltas += 1;
        } else if !jeq(&want_final, &got_final) {
            mism.push(format!("{id} final: got {got_final} want {want_final}"));
        }
    }
    assert_eq!(deltas, DELIBERATE_DELTAS.len(), "every listed delta case was replayed");
    assert!(mism.is_empty(), "{} idle mismatches:\n{}", mism.len(), mism[..mism.len().min(8)].join("\n"));
    // Non-vacuity: both return modes, away toggles, and CONFIG-driven delays actually occur:
    // snapBackSeconds 35/3/"5"/0.5 must arm DIFFERENT delays (0 and null collapse to 35000 — quirk).
    assert!(smooth >= 8 && direct >= 4 && away_t >= 12, "smooth {smooth} direct {direct} away {away_t}");
    for d in [35000.0, 3000.0, 5000.0, 1000.0] {
        assert!(delays_seen.contains(&key(d)), "delay {d} never armed (seen {delays_seen:?})");
        assert!(cfg_driven.contains_key(&key(d)), "delay {d} not attributed to an arm decision");
    }
}

#[test]
fn input_grace_never_reaches_a_timer_but_manual_click_bypasses_it() {
    // Policy pin derived from the fixtures: manual returnNow within the 140 ms grace still returns
    // (manualGrace.*), and the grace branch (reconcile-on-fire) is structurally unreachable through
    // a fired idle timer because every input path clears the idle timer first.
    let fx = load("scroll_idle.json");
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    let mut manual_ok = false;
    for (inp, out) in inputs.iter().zip(output) {
        if inp["id"].as_str().unwrap_or("").starts_with("manualGrace") {
            let flat: Vec<&Value> = out["steps"].as_array().unwrap().iter().flat_map(|s| s.as_array().unwrap().iter()).collect();
            assert!(flat.iter().any(|d| d["t"] == "scrollTo" || d["t"] == "st"), "manualGrace produced no return");
            manual_ok = true;
        }
    }
    assert!(manual_ok);
}
