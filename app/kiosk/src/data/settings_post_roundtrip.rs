//! FX66-4 — the settings SAVE's round trip: `wx:monitor` patches `weatherAlerts`, a key the
//! `postSettings` literal never carried, so the toggle used to leave as nothing at all
//! (`control-display-weather.js:44`). These gates pin the wire body: the fixed 35 keep their bytes,
//! the patched unmodelled key rides AFTER them, and a save can never lose a key it did not touch.
use serde_json::{json, Map, Value};

use super::{body, Settings};

fn settings(raw: Value) -> Settings {
    Settings { raw, ..Settings::default() }
}

/// `wx:monitor` patches `weatherAlerts` as a whole object. It must ride the body AFTER the fixed 35
/// (whose bytes and order do not move), or the toggle never reaches the server and never persists.
#[test]
fn an_unmodelled_patch_key_is_appended_after_the_fixed_35() {
    let mut patch = Map::new();
    patch.insert("weatherAlerts".into(), json!({"enabled": false, "refreshMinutes": 5}));
    let doc = settings(json!({"weatherAlerts": {"enabled": true, "refreshMinutes": 5, "minSeverity": "moderate"}}));
    let b = body(&patch, &doc);
    let base = body(&Map::new(), &doc);
    assert!(b.starts_with(&base[..base.len() - 1]), "the fixed 35 keep their bytes:\n{b}\n{base}");
    assert!(b.ends_with(r#","weatherAlerts":{"enabled":false,"refreshMinutes":5}}"#), "{b}");
    let parsed: Value = serde_json::from_str(&b).expect("the body is JSON");
    assert_eq!(parsed.as_object().expect("an object").len(), 36, "the 35 plus the one patched key:\n{b}");
    // A MODELLED key is written once, from the model's own gate — never appended twice.
    let mut patch = Map::new();
    patch.insert("clock24".into(), json!(false));
    let b = body(&patch, &settings(json!({})));
    assert_eq!(b.matches(r#""clock24""#).count(), 1, "{b}");
}

/// The ROUND TRIP: patching `weatherAlerts.enabled` through the body and merging the body into the
/// stored document — exactly `settings[k]=v`, `http_routes_post.go:132-136` — flips the flag and keeps
/// every sibling key, including one the kiosk neither models nor patches.
#[test]
fn the_settings_round_trip_keeps_keys_the_kiosk_does_not_model() {
    let stored = json!({
        "weatherAlerts": {"enabled": true, "refreshMinutes": 5, "minSeverity": "moderate"},
        "radarProvider": "auto",
        "theme": "basic"
    });
    let mut alerts = stored["weatherAlerts"].clone();
    alerts["enabled"] = json!(false);
    let mut patch = Map::new();
    patch.insert("weatherAlerts".into(), alerts);
    let sent: Value = serde_json::from_str(&body(&patch, &settings(stored.clone()))).expect("the body is JSON");
    let mut merged = stored.clone();
    if let (Some(m), Some(s)) = (merged.as_object_mut(), sent.as_object()) {
        for (k, v) in s {
            m.insert(k.clone(), v.clone());
        }
    }
    assert_eq!(merged["weatherAlerts"]["enabled"], json!(false));
    assert_eq!(merged["weatherAlerts"]["minSeverity"], json!("moderate"), "an unmodelled sibling survives");
    assert_eq!(merged["radarProvider"], json!("auto"), "a key the kiosk never patches is never dropped");
    assert_eq!(merged["theme"], json!("basic"));
}

/// The second unmodelled pair (`wx:standard|expanded` patch `showUV`/`showAQI`,
/// `control-display-weather.js:49`) rides the same way, so the legacy detail flags persist too.
#[test]
fn the_detail_mode_flags_are_forwarded_too() {
    let mut patch = Map::new();
    patch.insert("weatherDetailMode".into(), json!("standard"));
    patch.insert("showUV".into(), json!(false));
    patch.insert("showAQI".into(), json!(false));
    let b = body(&patch, &settings(json!({})));
    assert!(b.contains(r#""weatherDetailMode":"standard""#), "{b}");
    assert!(b.ends_with(r#","showAQI":false,"showUV":false}"#), "{b}");
}
