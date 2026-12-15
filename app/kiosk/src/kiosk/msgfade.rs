//! `liteMessageFade` (parity ledger F24) — the hidden owner-set message-fade property.
//!
//! 1.5.26 rules, quoted:
//!   * `settings-runtime.js:18` — the default is `liteMessageFade:"opacity"`.
//!   * `messages-fit.js:312-317` `liteMessageFadeMode(raw)`:
//!     `const value=typeof raw==="string"?raw:(typeof SETTINGS!=="undefined"&&SETTINGS?SETTINGS.liteMessageFade:"")`
//!     then `String(value||"").toLowerCase()`, returning `"color"` / `"color-stepped"` only when
//!     the lowercased value is exactly one of those, else `"opacity"`. So an unknown name, an empty
//!     string, a number or a missing key all resolve to `opacity` (and `settings-runtime.js:287`
//!     only adopts a value `typeof === "string"`).
//!   * `settings-runtime.js:371` sets the attribute once at module load (before settings arrive →
//!     `opacity`), and `settings-runtime.js:288` re-sets it on every `applySettings()` — a live
//!     change is therefore visible to the NEXT `compSetVisible` call, i.e. the next rotation.
//!   * `lite-dashboard.css:72-76` — both colour rules are gated on `html.profile-lite`, and
//!     `profile-lite` is the class `dashboardLiteProfile()` applies for
//!     `["lite","zero2","low","low-power"]` (`config-runtime.js:6-11`). On any other profile the
//!     attribute is inert: the fade stays the base `opacity` transition.
//!
//! Resolution order mirrors that exactly: profile gate first (the CSS selector), then the name.
use crate::anim::message::{FadeConfig, FadeMode};
use crate::data::model::Settings;

/// `dashboardLiteProfile()` (config-runtime.js:8-11) — the ONE tier predicate lives in
/// [`crate::tier::is_lite`] (OT1); this name is kept for the modules that already import it.
pub use crate::tier::is_lite as profile_is_lite;

/// `liteMessageFadeMode(raw)` (messages-fit.js:312-317) for one already-read raw value.
pub fn mode_from_raw(raw: Option<&str>) -> FadeMode {
    match raw.map(str::to_lowercase).as_deref() {
        Some("color") => FadeMode::Color,
        Some("color-stepped") => FadeMode::ColorStepped,
        _ => FadeMode::Opacity,
    }
}

/// The mode the settings payload selects: the setting is only read on a lite profile (the CSS
/// gate), and only as a string (settings-runtime.js:287).
pub fn mode(settings: &Settings) -> FadeMode {
    // D53: the message lane is lite on every device, so the `html.profile-lite` CSS gate holds.
    if !crate::tier::messages_lite() {
        return FadeMode::Opacity;
    }
    mode_from_raw(settings.raw.get("liteMessageFade").and_then(|v| v.as_str()))
}

/// The fade configuration for the rotation starting now, exactly as `frame_msg::rotate` builds it
/// (settings are re-read on EVERY rotation, so a live settings save applies at the next swap —
/// `applySettings` → attribute, then `compSetVisible` reads `liteMessageFadeMode()` per call).
pub fn fade_config(settings: &Settings) -> FadeConfig {
    FadeConfig {
        fade_ms: FadeConfig::clamp_fade_ms(settings.compliment_fade_ms as f64),
        lite: crate::tier::messages_lite(),
        mode: mode(settings),
    }
}
