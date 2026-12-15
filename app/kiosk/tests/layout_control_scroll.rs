// C8c #52/#53 gate: Control console scroll decisions (control-navigation.js:110-142
// focusCtrlSection/clampMessagesScroll/keepMessagesAnchor; control-content-osk.js:76-88
// restoreMessagesScroll/stableMessageAction) replayed bit-exactly against
// fixtures/layout/control_scroll.json (recorder record_control_scroll.mjs). All scrollTop
// results are IEEE-754 big-endian hex — comparison is to_bits(), NaN replays as canonical
// NaN (see the module docs for the engine-clamp + nearest seams).
use dashgo_kiosk::layout::control_scroll::*;
use serde_json::Value;
use std::collections::BTreeSet;

fn f64v(k: &Value, name: &str) -> f64 {
    match &k[name] {
        Value::String(s) if s == "NaN" => f64::NAN, // JSON-safe seam marker
        Value::Number(n) => n.as_f64().unwrap(),
        Value::Null => panic!("{name} is null"),
        v => panic!("{name} not a number: {v}"),
    }
}
fn b(k: &Value, name: &str, default: bool) -> bool {
    match k.get(name) {
        None | Some(Value::Null) => default,
        Some(v) => v.as_bool().unwrap(),
    }
}
fn hex(v: f64) -> String {
    format!("{:016x}", v.to_bits())
}
fn cmp_h(o: &Value, name: &str, got: Option<f64>, ctx: &str) {
    let want = &o[name];
    match (want, got) {
        (Value::Null, None) => {}
        (Value::String(w), Some(v)) => assert_eq!(w.as_str(), hex(v).as_str(), "{ctx}: {name}"),
        (w, g) => panic!("{ctx}: {name} shape mismatch want {w} got {g:?}"),
    }
}

#[test]
fn control_scroll_replay_and_matrix_is_covered() {
    let src = std::fs::read(format!("{}/fixtures/layout/control_scroll.json", env!("CARGO_MANIFEST_DIR"))).unwrap();
    let fx: Value = serde_json::from_slice(&src).unwrap();
    let inputs = fx["inputs"].as_array().unwrap();
    let output = fx["output"].as_array().unwrap();
    assert_eq!(inputs.len(), output.len());
    assert!(inputs.len() >= 250, "preset must carry >= 250 cases, got {}", inputs.len());

    let mut kinds: BTreeSet<String> = BTreeSet::new();
    let mut cnt = |s: &str| {
        kinds.insert(s.to_string());
    };
    let mut skip_sync = 0usize;
    let mut aborted = 0usize;
    let mut visible = 0usize;
    let mut align_top = 0usize;
    let mut align_bottom = 0usize;
    let mut zero_delta = 0usize;
    let mut clamped_up = 0usize;
    let mut clamped_down = 0usize;
    let mut auto_beh = 0usize;
    let mut smooth_beh = 0usize;
    let mut start_beh = 0usize;
    let mut neg_kept = 0usize;
    let mut nan_out = 0usize;

    for (k, o) in inputs.iter().zip(output) {
        let f = k["f"].as_str().unwrap();
        match f {
            "focus" => {
                let i = FocusIn {
                    d_exists: b(k, "dExists", true),
                    open0: b(k, "open0", true),
                    page_exists: b(k, "pageExists", true),
                    page_is_messages: k["pageId"].as_str() == Some("ctrlpage-content"),
                    shown0: b(k, "shown0", true),
                    open1: b(k, "open1", true),
                    shown1: b(k, "shown1", true),
                    token_stale: b(k, "tokenStale", false),
                    state_exists: b(k, "stateExists", true),
                    epoch_before: f64v(k, "epochBefore"),
                    epoch_now: match k.get("epochNow") {
                        Some(Value::Number(n)) => n.as_f64().unwrap(),
                        _ => f64v(k, "epochBefore"),
                    },
                    lite: b(k, "lite", false),
                    pr_top: f64v(k, "prTop"),
                    pr_bottom: f64v(k, "prTop") + f64v(k, "pageH"),
                    dr_top: f64v(k, "prTop") + f64v(k, "dTopOff"),
                    dr_bottom: f64v(k, "prTop") + f64v(k, "dTopOff") + f64v(k, "dH"),
                    scroll_top: f64v(k, "scrollTop"),
                    scroll_height: f64v(k, "scrollHeight"),
                    client_height: f64v(k, "clientHeight"),
                    siu_throws: b(k, "siuThrows", false),
                };
                let g = focus_ctrl_section(&i);
                let ctx = format!("focus dTopOff={} dH={}", k["dTopOff"], k["dH"]);
                assert_eq!(g.q, o["q"].as_u64().unwrap() as usize, "{ctx}: q");
                cmp_h(o, "beforeH", g.before, &ctx);
                cmp_h(o, "finalH", g.final_top, &ctx);
                cmp_h(o, "deltaH", g.delta, &ctx);
                cmp_h(o, "targetH", g.target, &ctx);
                let want_b = o["behavior"].as_str();
                assert_eq!(g.behavior, want_b, "{ctx}: behavior");
                assert_eq!(g.block, o["block"].as_str(), "{ctx}: block");
                assert_eq!(g.inline, o["inline"].as_str(), "{ctx}: inline");
                // outcome classification for non-vacuity
                if g.q == 0 {
                    skip_sync += 1;
                    cnt("skipSync");
                } else if g.block.is_none() {
                    let guard = i.token_stale || !i.open1 || !i.shown1 || (i.state_exists && i.epoch_now != i.epoch_before);
                    if guard {
                        aborted += 1;
                        cnt("abort");
                    } else {
                        visible += 1;
                        cnt("visible");
                    }
                } else {
                    match g.delta.unwrap() {
                        d if d < 0.0 => {
                            align_top += 1;
                            cnt("alignTop");
                        }
                        d if d > 0.0 => {
                            align_bottom += 1;
                            cnt("alignBottom");
                        }
                        _ => {
                            zero_delta += 1;
                            cnt("zeroDelta");
                        }
                    }
                    let (t, fin) = (g.target.unwrap(), g.final_top.unwrap());
                    if t < 0.0 && fin == 0.0 {
                        clamped_up += 1;
                        cnt("clampedUp");
                    }
                    if t > 300.0 && fin == 300.0 {
                        clamped_down += 1;
                        cnt("clampedDown");
                    }
                    if g.block == Some("start") {
                        start_beh += 1;
                        cnt("startFallback");
                    } else if g.behavior == Some("auto") {
                        auto_beh += 1;
                        cnt("liteAuto");
                    } else if g.behavior == Some("smooth") {
                        smooth_beh += 1;
                        cnt("balancedSmooth");
                    }
                }
                if i.scroll_top < 0.0 && g.final_top == Some(0.0) && g.q == 1 {
                    neg_kept += 1;
                    cnt("negativeClampedUp");
                }
            }
            "clamp" => {
                let page = b(k, "pageExists", true);
                if !page {
                    assert_eq!(o["q"].as_u64().unwrap(), 0, "clamp: no page -> nothing queued");
                    cnt("clampNoPage");
                    continue;
                }
                let (st, sh, ch) = (f64v(k, "scrollTop"), f64v(k, "scrollHeight"), f64v(k, "clientHeight"));
                assert_eq!(o["q"].as_u64().unwrap(), 1, "clamp: deferred queued");
                let got = clamp_messages_scroll(st, sh, ch);
                cmp_h(o, "afterH", Some(got), "clamp");
                cmp_h(o, "beforeH", Some(st), "clamp");
                cnt("clampMax0");
                if st < 0.0 && got == st {
                    neg_kept += 1;
                    cnt("clampNegKept");
                }
                if got.is_nan() {
                    nan_out += 1;
                    cnt("clampNaN");
                }
                if st > 0.0 && got == 0.0 {
                    cnt("clampForce0");
                }
            }
            "anchor" => {
                let i = AnchorIn {
                    page: !b(k, "pageMissing", false),
                    anchor: !b(k, "anchorMissing", false),
                    before_top_null: k["beforeTop"].is_null(),
                    rect_throws: b(k, "anchorRectThrows", false),
                    scroll_top: f64v(k, "scrollTop"),
                    anchor_top: match k.get("anchorTop") {
                        Some(Value::String(s)) if s == "NaN" => f64::NAN,
                        Some(Value::Number(n)) => n.as_f64().unwrap(),
                        _ => 0.0,
                    },
                    before_top: match k.get("beforeTop") {
                        Some(Value::Number(n)) => n.as_f64().unwrap(),
                        _ => 0.0,
                    },
                    scroll_height: f64v(k, "scrollHeight"),
                    client_height: f64v(k, "clientHeight"),
                };
                let g = keep_messages_anchor(&i);
                assert_eq!(g.q, o["q"].as_u64().unwrap() as usize, "anchor: q");
                assert_eq!(g.mid, o["mid"].as_u64().unwrap() as usize, "anchor: mid");
                if i.page && i.anchor && !i.before_top_null {
                    cmp_h(o, "beforeH", g.before, "anchor");
                    cmp_h(o, "a1H", g.after1, "anchor");
                    cmp_h(o, "a2H", g.after2, "anchor");
                } else {
                    assert_eq!(o["q"].as_u64().unwrap(), 0, "anchor guard: nothing queued");
                    if i.page {
                        // guard = early return, scrollTop never touched; the stub still reads it back
                        assert!(o["a1H"].is_string() && o["a2H"].is_string(), "anchor guard: read-back recorded");
                        assert_eq!(o["a1H"], o["beforeH"], "anchor guard: a1 unchanged");
                        assert_eq!(o["a2H"], o["beforeH"], "anchor guard: a2 unchanged");
                    } else {
                        for n in ["beforeH", "a1H", "a2H"] {
                            assert!(o[n].is_null(), "anchor guard: {n} must be null");
                        }
                    }
                    cnt("anchorGuard");
                }
                if i.rect_throws {
                    cnt("anchorRectThrow");
                    assert_eq!(g.after1, Some(i.scroll_top), "anchor throw: scrollTop untouched");
                }
                if g.after2.is_some_and(|v| v.is_nan()) {
                    nan_out += 1;
                    cnt("anchorNaN");
                }
            }
            "restore" => {
                if b(k, "pageMissing", false) {
                    assert_eq!(o["q"].as_u64().unwrap(), 0, "restore: no page -> nothing queued");
                    cnt("restoreNoPage");
                    continue;
                }
                let saved = match &k["saved"] {
                    Value::Null => None,
                    Value::String(s) if s == "NaN" => Some(f64::NAN),
                    Value::Number(n) => Some(n.as_f64().unwrap()),
                    v => panic!("saved: {v}"),
                };
                let (cur, sh, ch) = (f64v(k, "scrollTop"), f64v(k, "scrollHeight"), f64v(k, "clientHeight"));
                let got = restore_messages_scroll(saved, cur, sh, ch);
                assert_eq!(o["q"].as_u64().unwrap(), 1, "restore: rAF queued");
                cmp_h(o, "curH", Some(cur), "restore");
                cmp_h(o, "afterH", Some(got), "restore");
                if saved.is_none() {
                    cnt("restoreNullKeepsCurrent");
                    let max = (f64v(k, "scrollHeight") - f64v(k, "clientHeight")).max(0.0);
                    if cur > 0.0 && cur <= max {
                        assert_eq!(hex(got), hex(cur), "restore(null) inside range keeps current");
                    }
                }
                if got.is_nan() {
                    nan_out += 1;
                    cnt("restoreNaN");
                }
            }
            "stable" => {
                let i = StableIn {
                    page: !b(k, "pageMissing", false),
                    top_at_capture: f64v(k, "scrollTop"),
                    top_after_raw: f64v(k, "topAfter"),
                    scroll_height_after: f64v(k, "shAfter"),
                    client_height_after: f64v(k, "chAfter"),
                };
                let g = stable_message_action(&i);
                cmp_h(o, "capturedH", Some(g.captured), "stable");
                assert_eq!(g.q, o["q"].as_u64().unwrap() as usize, "stable: q");
                cmp_h(o, "afterH", g.after_action, "stable");
                cmp_h(o, "finalH", g.final_top, "stable");
                if k["mode"].as_str() != Some("resolve") {
                    assert_eq!(o["rejected"].as_bool().unwrap(), true, "stable: reject/throw observed");
                    cnt("stableRejectedStillRestored");
                }
                if g.final_top.is_some_and(|v| v.is_nan()) {
                    nan_out += 1;
                    cnt("stableNaN");
                }
                if !i.page {
                    cnt("stableNoPage");
                }
            }
            v => panic!("unknown fn {v}"),
        }
    }

    println!("control_scroll: {} cases; focus skip {skip_sync} abort {aborted} visible {visible} alignTop {align_top} alignBottom {align_bottom} zeroDelta {zero_delta} clampUp {clamped_up} clampDown {clamped_down} auto {auto_beh} smooth {smooth_beh} start {start_beh}; negKept {neg_kept} nanOut {nan_out}", inputs.len());
    for need in [
        "skipSync",
        "abort",
        "visible",
        "alignTop",
        "alignBottom",
        "zeroDelta",
        "clampedUp",
        "clampedDown",
        "liteAuto",
        "balancedSmooth",
        "startFallback",
        "negativeClampedUp",
        "clampMax0",
        "clampNegKept",
        "clampNaN",
        "clampForce0",
        "clampNoPage",
        "anchorGuard",
        "anchorRectThrow",
        "anchorNaN",
        "restoreNullKeepsCurrent",
        "restoreNaN",
        "restoreNoPage",
        "stableRejectedStillRestored",
        "stableNaN",
        "stableNoPage",
    ] {
        assert!(kinds.contains(need), "non-vacuity: class {need} never observed");
    }
}
