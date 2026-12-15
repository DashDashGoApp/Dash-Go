// F24 `liteMessageFade`: the hidden owner mode is resolved 1:1 from 1.5.26 and the rotation's fade
// configuration is built from it. Rules quoted from the frozen source:
//   * `settings-runtime.js:18` default `liteMessageFade:"opacity"`
//   * `messages-fit.js:312-317` `liteMessageFadeMode(raw)` — lowercase, only "color" /
//     "color-stepped" accepted, everything else (unknown/empty/number/missing) → opacity
//   * `settings-runtime.js:287-288` adopt only a string, re-set on every applySettings (live)
//   * `lite-dashboard.css:72-76` both colour rules live under `html.profile-lite`, i.e.
//     config-runtime.js:6-11 `["lite","zero2","low","low-power"]`; other profiles are inert
use std::path::PathBuf;

use dashgo_kiosk::anim::{AnimDriver, Easing, FadeMode, Jump, ManualClock, MessageFade, Prop, Tween};
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::kiosk::msgfade;
use dashgo_kiosk::render::Scene;
use serde_json::{json, Value};

fn root() -> PathBuf { PathBuf::from(std::env::var("DASHGO_KIOSK_ROOT").unwrap_or(env!("CARGO_MANIFEST_DIR").into())) }
fn load(s: &str) -> Value { serde_json::from_slice(&std::fs::read(root().join("fixtures").join(format!("{s}.json"))).unwrap()).unwrap() }

/// The #comptext analogue in the fixture (same rule as tests/message.rs).
fn msg_raw(dl: &Value) -> usize {
    dl["items"].as_array().unwrap().iter().enumerate()
        .filter(|(_, it)| it["k"] == "t" && it["fs"].as_f64().unwrap_or(0.0) >= 40.0
            && it["g"].as_array().is_some_and(|g| !g.is_empty()
                && g.iter().all(|r| (560.0..=1010.0).contains(&r[2].as_f64().unwrap()))))
        .max_by(|(_, a), (_, b)| a["fs"].as_f64().unwrap().partial_cmp(&b["fs"].as_f64().unwrap()).unwrap())
        .unwrap().0
}
fn scene_idx(sc: &Scene, dl: &Value, raw: usize) -> usize {
    let one = Scene::from_json(&json!({"items": [&dl["items"][raw]]}));
    let h = one.items[0].hash;
    sc.items.iter().position(|it| it.hash == h).expect("item present in the parsed scene")
}
fn swap_variant(dl: &Value, idx: usize) -> Value {
    let mut n = dl.clone();
    let items = n["items"].as_array_mut().unwrap();
    for g in items[idx]["g"].as_array_mut().unwrap() { g[0] = Value::String("Q".to_string()); }
    items[idx]["s"] = Value::String("Q".repeat(items[idx]["g"].as_array().unwrap().len()));
    n
}
/// One settings payload per case; `Settings::from_value` keeps the merged object in `raw`, which is
/// where the hidden knob is read from.
fn settings(knobs: Value) -> Settings {
    let mut base = json!({ "timezone": "America/Chicago", "profile": "lite",
        "complimentFadeMs": 750, "complimentSeconds": 18, "showSeconds": false });
    if let (Value::Object(dst), Value::Object(src)) = (&mut base, &knobs) {
        for (k, v) in src { dst.insert(k.clone(), v.clone()); }
    }
    Settings::from_value(&base)
}

/// The tweens one `MessageFade::begin` adds for the fixture's message item.
fn begin(cfg: dashgo_kiosk::anim::FadeConfig) -> Vec<Tween> {
    let dl = load("main");
    let base = Scene::from_json(&dl);
    let raw = msg_raw(&dl);
    let idx = scene_idx(&base, &dl, raw);
    let next = Scene::from_json(&swap_variant(&dl, raw));
    let clk = ManualClock::new(100_000);
    let mut drv = AnimDriver::new(16, clk.time_fn());
    MessageFade::new(cfg, vec![idx], vec![next.items[idx].clone()]).begin(&mut drv, &base, 100_000);
    drv.tweens().to_vec()
}

#[test]
fn each_lite_mode_selects_the_property_and_steps_the_web_declares() {
    // default: opacity, lite steps (D28 pacing) — the byte-identical default path
    let def = settings(json!({}));
    let c = msgfade::fade_config(&def);
    assert_eq!(c.mode, FadeMode::Opacity);
    assert!(c.lite);
    assert_eq!(c.leg_easing(), Easing::Steps(23, Jump::End));
    assert!(matches!(begin(c)[0].prop, Prop::Opacity { .. }));

    // "color": text colour → transparent, ease-in-out (lite-dashboard.css:72-73)
    let color = msgfade::fade_config(&settings(json!({ "liteMessageFade": "color" })));
    assert_eq!(color.mode, FadeMode::Color);
    assert_eq!(color.leg_easing(), Easing::EaseInOut);
    let t = begin(color);
    assert!(matches!(t[0].prop, Prop::Color { to, .. } if to == [0.0, 0.0, 0.0, 0.0]), "color mode fades colour to transparent");
    assert!(matches!(t[1].prop, Prop::Color { .. }) && t[1].delay_ms == color.fade_ms, "in leg is a delayed colour tween");

    // "color-stepped": steps(6, jump-none) (lite-dashboard.css:74-76)
    let stepped = msgfade::fade_config(&settings(json!({ "liteMessageFade": "color-stepped" })));
    assert_eq!(stepped.mode, FadeMode::ColorStepped);
    assert_eq!(stepped.leg_easing(), Easing::Steps(6, Jump::None));
    assert!(matches!(begin(stepped)[0].prop, Prop::Color { .. }));
}

/// D53 (OT5-1): the message lane is the ONE surface that stays Lite on every device, so the
/// `liteMessageFade` modes are live for EVERY profile name — `html.profile-lite` is the class the
/// lane's fade still declares, whatever the config carries. (Before the flip these modes were
/// inert on any base name.)
#[test]
fn every_profile_name_carries_the_lane_mode_because_the_lane_is_lite() {
    for p in ["lite", "zero2", "low", "low-power", "Lite", "ZERO2", "balanced", "full", "default", "enhanced", ""] {
        let s = settings(json!({ "profile": p, "liteMessageFade": "color-stepped" }));
        let c = msgfade::fade_config(&s);
        assert!(c.lite, "{p}: the lane resolves the lite fade (D53)");
        assert_eq!(c.mode, FadeMode::ColorStepped, "{p}: the setting is live on the lane");
        assert_eq!(c.leg_easing(), Easing::Steps(6, Jump::None), "{p}: steps(6, jump-none)");
        assert!(matches!(begin(c)[0].prop, Prop::Color { .. }), "{p}: colour fade");
    }
    // the setting absent is the shipped `opacity` default, on every name
    for p in ["lite", "balanced", ""] {
        let c = msgfade::fade_config(&settings(json!({ "profile": p })));
        assert_eq!(c.mode, FadeMode::Opacity, "{p}");
        assert!(matches!(begin(c)[0].prop, Prop::Opacity { .. }), "{p}");
    }
}

#[test]
fn unknown_empty_or_non_string_values_resolve_to_opacity() {
    for raw in [json!("Opacity"), json!("colour"), json!("color-stepped "), json!(""), json!(3), json!(null)] {
        let s = settings(json!({ "liteMessageFade": raw.clone() }));
        assert_eq!(msgfade::mode(&s), FadeMode::Opacity, "{raw} → opacity");
    }
    assert_eq!(msgfade::mode(&settings(json!({ "liteMessageFade": "COLOR" }))), FadeMode::Color, "cases fold");
}

#[test]
fn a_live_settings_change_applies_at_the_next_rotation() {
    // The rotation builds its config from the CURRENT settings each time (settings-runtime.js:288
    // re-sets data-litefade on applySettings; compSetVisible re-reads it per call), so the second
    // rotation after a save uses the new mode without a restart.
    let a = msgfade::fade_config(&settings(json!({ "liteMessageFade": "opacity" })));
    let b = msgfade::fade_config(&settings(json!({ "liteMessageFade": "color" })));
    assert_eq!(a.mode, FadeMode::Opacity);
    assert_eq!(b.mode, FadeMode::Color);
    assert!(matches!(begin(a)[0].prop, Prop::Opacity { .. }));
    assert!(matches!(begin(b)[0].prop, Prop::Color { .. }), "next rotation picks up the saved mode");
    // and the resolution carries no hidden state: it is a pure function of the payload
    assert_eq!(msgfade::fade_config(&settings(json!({ "liteMessageFade": "opacity" }))).mode, FadeMode::Opacity);
}
