// D3 gate 2/2: the tap port's ACCEPTANCE CONSTANTS, boundary sensitivity and corpus
// non-vacuity. The exact 202-stream replay against the real 1.5.26 tap.js lives in
// tests/input_tap.rs (both share tests/tap_common/mod.rs).
//
// DELIBERATE_DELTAS — owner ruling D37 Q1 (Dash-Go_2.0.0_Plan.md), T4 inventory Q-T4-1.
// The plan text says a tap is 10 px / 300 ms. The LIVE 1.5.26 primitive is moveTol 24 px
// (app/ui/js/tap.js:54), holdMax 1200 ms (tap.js:65) and gap 500 ms (tap.js:51), and the
// owner ruled the native port copy the live values ("a native 300 ms hold cap would fail
// taps 1.5.26 accepts"). This is a deliberate difference from the plan text, not an
// oversight; it is the only behavioural delta in this chunk. The values, their Math.max
// floors (4 px / 250 ms / 160 ms) and the `Number(x)||default` coercion all live in the
// ONE constant block at the top of src/input/tap.rs, so they stay tunable in one place.
// tap_constants_pin_the_ruling fails if anyone reverts to the plan text.
//
// SKIPPED WEBKIT-ONLY WORKAROUNDS (plan D32 — nothing that exists only to work around
// WebKit was carried over, and no delay was added anywhere in the port; the recogniser is
// pure clock-driven logic with nothing to time):
//  * no inter-event padding and no "settle" wait before register — tap.js has none;
//  * the 700 ms duplicate-CLICK window (tap.js:139) is ported as STATE for recogniser
//    parity only and is dead natively: the D4 pump drops XIPointerEmulated upstream
//    (src/input/xevents.rs::decode_pointer) and there is no DOM click, so none ever arrives;
//  * the `requestIdleCallback(run,{timeout:1500})` / `setTimeout(run,250)` prune
//    coalescing (tap.js:39-40) and the MutationObserver + visibilitychange lifecycle
//    (tap.js:10-46) are not ported at all — detached DOM nodes are a WebKit concept;
//  * the `setTimeout(throw,0)` around onTaps (tap.js:107): natively a panicking callback
//    unwinds to the frame loop instead of being re-thrown on a later tick;
//  * `dashConfirmTap`'s 3000 ms armed timer (tap.js:241) and `bindSingleDoubleTap`'s
//    `setTimeout(wait+40)` deferred single (tap.js:268) are app-layer timers (D6/D8).
//
// MUTATION EVIDENCE (each mutation applied, `cargo test --test input_tap` run, then
// reverted): MOVE_TOL_PX 24 -> 25 FAILED the replay gate — MV-0-25 began emitting
// `any|1|100|125|pointer|1000120` + a fire where the golden log is empty — and
// tap_constants_pin_the_ruling failed on (25.0, 1200.0, 500.0) != (24.0, 1200.0, 500.0).
// GAP_MS 500 -> 501 FAILED it too — GP-501 grew a phantom `any|2` (and would fire the
// binding's callback) where the golden reports count 1. HOLD_MAX_MS 1200 -> 1199 FAILED it
// a third time — HD-1200 (release exactly at the cap) lost its tap and fire. All three
// were reverted before commit and the suite re-run green afterwards.
// `tap_mutations_would_fail` names the fixture pair behind every constant below.
use dashgo_kiosk::input::tap::{
    gap_opts, hold_max_opts, max_taps_opts, move_tol_opts, CancelReason, CLICK_SUPPRESS_MS, Device, GAP_FLOOR_MS,
    GAP_MS, Gesture, HOLD_MAX_FLOOR_MS, HOLD_MAX_MS, MOVE_TOL_FLOOR_PX, MOVE_TOL_PX, SCROLL_EPS_PX, Source,
    TapCtx, TapOptions, TRIPLE_GAP_MS,
};
#[allow(dead_code)]
mod tap_common;
use tap_common::{canon_golden, canon_rust, fixture, reason, REASONS};

/// D37 Q1: the acceptance constants are the live 1.5.26 values, not the plan text's
/// 10 px / 300 ms, and the coercion floors are the JS ones.
#[test]
fn tap_constants_pin_the_ruling() {
    assert_eq!((MOVE_TOL_PX, HOLD_MAX_MS, GAP_MS), (24.0, 1200.0, 500.0));
    assert_eq!((MOVE_TOL_FLOOR_PX, HOLD_MAX_FLOOR_MS, GAP_FLOOR_MS), (4.0, 250.0, 160.0));
    assert_eq!((TRIPLE_GAP_MS, CLICK_SUPPRESS_MS, SCROLL_EPS_PX), (650.0, 700.0, 2.0));
    assert_eq!(gap_opts(None), 500.0); // `Math.max(160, Number(opts.gap)||500)`
    assert_eq!(gap_opts(Some(-50.0)), 160.0);
    assert_eq!(gap_opts(Some(1000.0)), 1000.0);
    assert_eq!(move_tol_opts(Some(f64::NAN)), 24.0);
    assert_eq!(move_tol_opts(Some(0.0)), 24.0);
    assert_eq!(move_tol_opts(Some(-10.0)), 4.0);
    assert_eq!(hold_max_opts(Some(100.0)), 250.0);
    assert_eq!(hold_max_opts(Some(2000.0)), 2000.0);
    assert_eq!(max_taps_opts(Some(2.7)), 2.7); // tap.js compares count >= need: no truncation
    assert_eq!(max_taps_opts(Some(-3.0)), 1.0);
    assert_eq!(TapOptions::bind_tap(None, None, None, None).max_taps, 1.0); // bindTap forces 1
    assert_eq!(TapOptions::bind_triple(Some(0.0)).gap, 650.0); // `gap: gap || 650`
    assert_eq!(TapOptions::bind_triple(None).gap, 650.0);
    assert_eq!(TapOptions::bind_triple(None).max_taps, 3.0);
}

/// Boundary sensitivity: every row is one acceptance constant with the fixture pair that
/// separates it — i.e. the pair a mutation of that constant flips (see the header).
#[test]
fn tap_mutations_would_fail() {
    let cases = fixture()["cases"].as_array().unwrap().clone();
    let log = |id: &str| -> Vec<String> {
        let c = cases.iter().find(|c| c["id"].as_str() == Some(id)).unwrap_or_else(|| panic!("missing fixture case {id}"));
        canon_golden(&c["log"])
    };
    let has = |id: &str, c: &str| log(id).iter().any(|r| r.starts_with(&format!("{c}|")));
    let count2 = |id: &str| log(id).iter().any(|r| r.starts_with("any|2|"));
    // moveTol 24 px (24 -> 25 lets MV-0-25 through; 24 -> 23 drops MV-0-24)
    assert!(has("MV-24-0", "taps") && !has("MV-0-25", "taps"), "moveTol 24 px boundary");
    assert!(has("MV-0-24", "taps") && !has("MV-7-24", "taps"), "moveTol on the diagonal");
    assert!(has("MVF-1-3", "taps") && !has("MVF-1-5", "taps"), "moveTol floor 4 px");
    assert!(has("MVF-0-23", "taps") && !has("MVF-0-25", "taps"), "moveTol 0 -> 24 default");
    // holdMax 1200 ms (1200 -> 1201 drops HD-1201's cancel; -> 1199 drops HD-1200's tap)
    assert!(has("HD-1200", "taps") && !has("HD-1201", "taps"), "holdMax 1200 ms boundary");
    assert!(has("HDF-100-250", "taps") && !has("HDF-100-260", "taps"), "holdMax floor 250 ms");
    // gap 500 ms and its 160 ms floor, read off the onAnyTap count
    assert!(count2("GP-500") && !count2("GP-501"), "gap 500 ms boundary");
    assert!(count2("GPF--50-160") && !count2("GPF--50-161"), "gap floor 160 ms");
    assert!(count2("GPF-0-499") && !count2("GPF-0-501"), "gap 0 -> 500 default");
    assert!(count2("GPF-x-499") && !count2("GP-501"), "gap garbage -> 500 default");
    // opts.gap moves the window BOTH ways: 160 ms rejects what the 500 default accepts
    // (161 ms), and 1000 ms accepts what the default rejects (900 ms).
    assert!(count2("GP-160") && !count2("GPF-160-161"), "opts.gap narrows the window below the default");
    assert!(count2("GPF-1000-900") && !count2("GP-1000"), "opts.gap widens the window past the default");
    // cluster radius: element diagonal, the moveTol floor under it, opts.clusterTol
    assert!(count2("CL-100-100") && !count2("CL-100-101"), "cluster radius = element diagonal");
    assert!(count2("CL-0-24") && !count2("CL-0-25"), "cluster radius floor");
    assert!(count2("CL-OVR-300") && !count2("CL-OVR-301"), "opts.clusterTol override");
    assert!(count2("CL-MOVE-FLOOR"), "cluster radius follows a raised moveTol");
    // triple gap 650 ms, maxTaps without truncation, ghost window 700 ms, scroll 2 px
    assert!(has("TR-650-650", "taps") && !has("TR-651-651", "taps"), "triple gap 650 ms");
    assert!(has("MX-2.7-3", "taps") && !has("MX-2.7-2", "taps"), "maxTaps 2.7 needs 3");
    assert!(has("P-GH-699", "ghost") && !has("P-GH-700", "ghost"), "ghost window 700 ms");
    assert!(has("SC-2", "taps") && !has("SC-3", "taps"), "scroll cancel 2 px");
    // second finger: e.touches[0] is the press origin (Move cancel vs tap)
    assert!(has("MT-SECOND-BEGINS", "taps") && !has("MT-SECOND-ENDS", "taps"), "touches[0] press origin");
}

/// Non-vacuity: both sides of every gate, five tap sources, ten cancel reasons, and the
/// corpus is not one degenerate shape repeated.
#[test]
fn tap_corpus_is_not_vacuous() {
    let cases = fixture()["cases"].as_array().unwrap().clone();
    let distinct: std::collections::HashSet<String> = cases.iter().map(|c| canon_golden(&c["log"]).join(" ")).collect();
    assert!(cases.len() >= 150 && distinct.len() >= 100, "{} cases but only {} distinct logs", cases.len(), distinct.len());
    let sources: std::collections::HashSet<String> = cases.iter().flat_map(|c| c["log"].as_array().unwrap().iter()
        .filter_map(|r| r.get("source").and_then(|v| v.as_str()).map(|s| s.to_string()))).collect();
    for s in ["pointer", "mouse", "touch", "pen", "click"] {
        assert!(sources.contains(s), "no tap registered with source {s}: {sources:?}");
    }
    assert!(cases.iter().any(|c| c["mode"].as_str() == Some("touch")), "no touch-family binding case");
    assert!(cases.iter().any(|c| c["steps"].as_array().unwrap().iter().any(|s| s["k"] == "nots")), "empty touches guard not exercised");
    assert!(cases.iter().any(|c| c["steps"].as_array().unwrap().iter().any(|s| s["k"] == "notte")), "empty changedTouches guard not exercised");
    assert!(cases.iter().any(|c| c["steps"].as_array().unwrap().iter().any(|s| s["ign"] == "throws")), "throwing opts.ignore not exercised");
    assert!(cases.iter().any(|c| c["bind"]["opts"]["preventDefault"].as_bool().unwrap_or(false)), "no preventDefault binding");
    // Quirk D-GAP1: with maxTaps 1 the commit resets count AND lastAt, so a bindTap never
    // reports a double. A port that "improved" this would fail GP1-100.
    let never2 = |id: &str| {
        let c = cases.iter().find(|c| c["id"].as_str() == Some(id)).unwrap();
        !canon_golden(&c["log"]).iter().any(|r| r.starts_with("any|2|"))
    };
    assert!(never2("GP1-100") && never2("GP1-1000"), "maxTaps 1 must never report count 2");
    let gp500 = cases.iter().find(|c| c["id"].as_str() == Some("GP-500")).unwrap();
    assert!(canon_golden(&gp500["log"]).iter().any(|r| r.starts_with("any|2|")), "the multi-tap binding must report count 2");
}

/// Every Gesture variant is either golden-backed or rule-backed; this pins the projection
/// itself so a new variant cannot silently drop out of the comparison.
#[test]
fn tap_projection_is_total() {
    let g = vec![
        Gesture::PressStart { x: 1.0, y: 2.0, t_ms: 3 },
        Gesture::PressEnd { x: 1.0, y: 2.0, t_ms: 4, committed: true },
        Gesture::Prevented { t_ms: 4 },
        Gesture::Tap { count: 2, x: 1.0, y: 2.0, source: Source::Click, t_ms: 5 },
        Gesture::Fired { count: 2, x: 1.0, y: 2.0, source: Source::Click, t_ms: 5 },
        Gesture::GhostClick { x: 1.0, y: 2.0, t_ms: 6 },
        Gesture::Cancelled { reason: CancelReason::Hold, t_ms: 7 },
    ];
    assert_eq!(canon_rust(&g), vec![
        tap_common::rec("pd", "-", "-", "-", "-", "4"),
        tap_common::rec("any", "2", "1", "2", "click", "5"),
        tap_common::rec("taps", "-", "-", "-", "-", "5"),
        tap_common::rec("ghost", "-", "1", "2", "-", "6"),
    ]);
    for (name, r) in REASONS { assert_eq!(reason(r), name); }
    assert_eq!(Source::Pointer.as_str(), "pointer");
    assert_eq!(TapCtx::LIVE.device, None::<Device>);
}
