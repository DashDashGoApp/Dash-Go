//! OT5-1 — ONE performance tier: D52 says the native kiosk paints the Balanced (base) tier on every
//! device whatever profile name a config still carries, and D53 keeps the rotating-message lane on
//! its Lite behaviour (fit/size, fade incl. the `liteMessageFade` colour modes, clock-safe delay).
//!
//! 1.5.26 decides "lite or base" in exactly one place (`dashboardLiteProfile()`,
//! `config-runtime.js:6-11`) and every owner key in the port hangs off the class it writes. Phase B
//! replaced [`dashgo_kiosk::tier::is_lite`] with a constant `false`; this gate is the proof that no
//! surface can reach the Lite look any more, that a legacy profile NAME is still recognised, and
//! that the one ruled exception (the message lane) is reached through its own predicate rather than
//! through a profile name.
//!
//! Needs `DASHGO_KIOSK_FONTS` (the dashboard build measures text); the pure-predicate halves run
//! without it.
use std::path::PathBuf;

use dashgo_kiosk::data::DashboardData;
use dashgo_kiosk::data::geomtype::GeomType;
use dashgo_kiosk::kiosk::msgfade;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::{DashScene, build_dashboard, data_from_payload};
use dashgo_kiosk::time::tz::Zone;
use dashgo_kiosk::visual::styles::StyleTable;
use serde_json::Value;

fn fix(rel: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/visual").join(rel)
}

fn json(p: &PathBuf) -> Value {
    serde_json::from_slice(&std::fs::read(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

/// Every name a settings document can carry: the canonical three, the three legal aliases (one
/// upper-cased, one mixed), the empty string and an unknown one.
const CASES: [&str; 9] = ["lite", "Lite", "zero2", "LOW", "low-power", "balanced", "", "enhanced", "custom"];

/// `DASH_LITE_PROFILE_NAMES` (`config-runtime.js:6`) — the list a legacy NAME is still recognised
/// against, even though no name selects a tier any more.
const LEGACY_LITE_NAMES: [&str; 4] = ["lite", "zero2", "low", "low-power"];

struct Env {
    z: Zone,
    payload: Value,
    data: DashboardData,
    table: StyleTable,
    rp: Replay,
}

impl Env {
    fn new() -> Env {
        let fdir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS (the dashboard build measures text)");
        let payload = json(&fix("payload/dash.json"));
        Env {
            z: Zone::load_named("America/Chicago"),
            data: data_from_payload(&payload),
            table: StyleTable::load(&fix("styles_1920x1080.json")).expect("style table"),
            rp: Replay::new(load_faces(&fdir)),
            payload,
        }
    }

    /// The `#app` owner key the dashboard actually paints under, for `profile`.
    fn app_owner(&mut self, profile: &str) -> String {
        let geom = GeomType::from_settings(&self.data.settings);
        let chrome = dashgo_kiosk::kiosk::grid::chrome_for(&self.table, &mut self.rp, 1920.0, 1080.0, &geom);
        let seam = DashScene::from_payload(&self.payload);
        let clock = seam.clock(true);
        let data = self.data.clone();
        let build = build_dashboard(&data, &seam, (1920.0, 1080.0), profile, &clock, &self.z, &chrome, &self.table, &mut self.rp);
        build.scene.items.iter()
            .filter_map(|i| i.owner.as_deref())
            .find(|o| o.ends_with(">div#app[4]"))
            .unwrap_or_else(|| panic!("{profile:?}: the dashboard paints no #app box"))
            .to_string()
    }

    /// The message-fade tier the same config resolves (D53's exception).
    fn fade_lite(&self, profile: &str) -> bool {
        let mut s = self.data.settings.clone();
        s.profile = profile.to_string();
        msgfade::fade_config(&s).lite
    }
}

/// D52: `is_lite` is `false` for EVERY name, so no builder can reach a Lite branch, and the two
/// owner-key roots are the Balanced pair for every name.
#[test]
fn one_tier_every_name_paints_balanced() {
    for name in CASES {
        assert!(!dashgo_kiosk::tier::is_lite(name), "tier::is_lite({name:?}) must be base (D52)");
        assert!(!dashgo_kiosk::kiosk::msgfade::profile_is_lite(name), "msgfade::profile_is_lite({name:?})");
        assert_eq!(dashgo_kiosk::tier::root_class(name), "html[0]", "tier::root_class({name:?})");
        assert_eq!(dashgo_kiosk::tier::body_class(name), "body[0]", "tier::body_class({name:?})");
        assert_eq!(dashgo_kiosk::tier::roots(false), ("html[0]", "body[0]"));
    }
}

/// D52 keeps the NAME list for migration/diagnostics: `names_lite` still answers 1.5.26's table
/// (case-insensitively) even though nothing selects a tier with it.
#[test]
fn legacy_profile_names_are_still_recognised() {
    for n in LEGACY_LITE_NAMES {
        assert!(dashgo_kiosk::tier::names_lite(n), "names_lite({n:?})");
        assert!(dashgo_kiosk::tier::names_lite(&n.to_uppercase()), "names_lite({:?})", n.to_uppercase());
    }
    for n in ["balanced", "enhanced", "custom", ""] {
        assert!(!dashgo_kiosk::tier::names_lite(n), "names_lite({n:?}) must be base");
    }
}

/// D53: the rotating message lane is the ONE ruled exception. Every profile — including a config
/// that still says `lite` — resolves the Lite lane, so its fit, its fade and its rotation delay are
/// the device-tested ones.
#[test]
fn the_message_lane_is_lite_on_every_profile() {
    assert!(dashgo_kiosk::tier::messages_lite(), "messages_lite() (D53)");
    let env = Env::new();
    for name in CASES {
        assert!(env.fade_lite(name), "{name:?}: the message fade must stay Lite (D53)");
    }
}

/// The dashboard build itself: every profile paints the same Balanced `#app` owner key, rooted at
/// `html[0]>body[0]`, with no `profile-lite`/`ctrl-lite` token anywhere in it.
#[test]
fn the_dashboard_paints_the_balanced_root_for_every_name() {
    let mut env = Env::new();
    let mut first_owner: Option<String> = None;
    for name in CASES {
        let owner = env.app_owner(name);
        assert!(owner.starts_with("html[0]>body[0]"), "{name:?}: dashboard root key {owner:?}");
        assert!(!owner.contains("profile-lite") && !owner.contains("ctrl-lite"), "{name:?}: {owner:?}");
        match &first_owner {
            None => first_owner = Some(owner),
            Some(first) => assert_eq!(first, &owner, "{name:?}: the document class still follows the name"),
        }
    }
}
