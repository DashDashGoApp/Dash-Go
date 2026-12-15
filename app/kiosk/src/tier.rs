//! OT1 — the ONE performance-tier predicate.
//!
//! 1.5.26 decides "lite or base" in exactly one place: `dashboardLiteProfile()` /
//! `DASH_LITE_PROFILE_NAMES = {lite, zero2, low, low-power}` (`config-runtime.js:6-11`), reached
//! through the thin wrappers (`ctrlLiteProfile`, `liteVisualProfile`, `complimentLiteProfile`,
//! `dashboardFitLiteProfile`, `dtLiteDayPopupProfile`, …). The class it writes is `html.profile-lite`
//! on the document and `body.ctrl-lite` on the console, and nearly every tier-gated CSS rule and
//! every owner key in the port hangs off those two strings.
//!
//! The port used to carry the list in several modules AND compare `profile == "lite"` literally at
//! the owner-key sites, so a config naming an alias (`zero2`, `low`, `low-power`, or a capitalised
//! `Lite`) painted one tier and named another. This module is the single source: every tier decision
//! in the kiosk calls [`is_lite`], and every builder takes its owner-key roots from [`root_class`] /
//! [`body_class`]. Deleting the lite tier in phase B is therefore one function body here.
//!
//! Semantics are the JS's exactly: `String(profile || "balanced").toLowerCase()`, so the empty name
//! is BASE, an unknown name is BASE, and the match is case-insensitive (no trimming — the JS does
//! not trim either).

/// `DASH_LITE_PROFILE_NAMES` (`config-runtime.js:6`) — the profile names that carry
/// `html.profile-lite` / `body.ctrl-lite`.
pub const LITE_NAMES: [&str; 4] = ["lite", "zero2", "low", "low-power"];

/// `dashboardLiteProfile(profile)` (`config-runtime.js:7-11`): the lowered name is in the lite set.
/// `Null`-equivalent (empty / unknown) is base. Kept for code that must recognise a legacy NAME
/// (migration, diagnostics) — it no longer decides how the kiosk paints.
pub fn names_lite(profile: &str) -> bool {
    !profile.is_empty() && LITE_NAMES.iter().any(|n| profile.eq_ignore_ascii_case(n))
}

/// D52 (owner, 2026-12-01): ONE performance tier. The native kiosk paints and behaves as the
/// Balanced (base) tier on every device whatever profile name a config still carries; the web
/// fallback keeps its own hardware-derived Lite (server side). Every tier decision in the kiosk
/// reaches this function, so the whole kiosk is base.
pub fn is_lite(_profile: &str) -> bool {
    false
}

/// D53 (owner, 2026-12-01): the rotating-message lane keeps the LITE behaviour on every device —
/// the lite fit/size, the lite fade (incl. the `liteMessageFade` colour modes) and the lite
/// clock-safe rotation delay — because that lane is the known-good, device-tested one.
pub fn messages_lite() -> bool {
    true
}

/// The two owner-key roots for a RESOLVED tier (`lite` = [`is_lite`]'s answer) — the pair every
/// builder spells in its keys. One definition, so phase B changes the strings in one place.
pub fn roots(lite: bool) -> (&'static str, &'static str) {
    if lite { ("html.profile-lite[0]", "body.ctrl-lite[0]") } else { ("html[0]", "body[0]") }
}

/// The `html` root of every owner key: `html.profile-lite[0]` on the lite tier, `html[0]` on base
/// (`config-runtime.js` writes the class on `<html>`; the capture's owner key carries it).
pub fn root_class(profile: &str) -> &'static str {
    roots(is_lite(profile)).0
}

/// The `body` root of the console's owner keys: `body.ctrl-lite[0]` on the lite tier, `body[0]` on
/// base (`openCtrl` toggles it with `ctrlLiteProfile()`, `control-lifecycle.js:43`).
pub fn body_class(profile: &str) -> &'static str {
    roots(is_lite(profile)).1
}
