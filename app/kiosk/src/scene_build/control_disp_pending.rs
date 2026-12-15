//! FX63-1 — the Display card's PRE-ANSWER body: what 1.5.26 has in a `data-lazy` card between the
//! press that opens it and the answer to its read.
//!
//! FX57 moved every Display card read onto the console's request lane, so the press returns before
//! the wire is quiet. Unlike the Settings page, the six Display cards are NOT all empty in that
//! window — 1.5.26's own renderers split three ways, quoted per card:
//!
//! * **Theme** — `renderCtrlTheme` (`control-theme.js:1-6`) awaits FIRST and clears/creates inside
//!   the callback: `await cachedApi("/api/themes",t=>renderCtrlThemeData(row,t))`, and
//!   `renderCtrlThemeData` opens with `row.innerHTML=""` (`:9`). Before the answer the `#ctrltheme`
//!   host is EMPTY, so the card legitimately paints NO body at all — the port painted an intro
//!   ("Active: … · Selected: …") from an empty catalogue, which the reference never shows;
//! * **Visual style** — `renderCtrlVisualStyle` (`control-visual-style.js:10-14`) never awaits: it
//!   builds the info card and both action groups straight out of `SETTINGS.weatherIconStyle` /
//!   `SETTINGS.seasonalDecor` (falling back to `CONFIG`) — state the console holds at boot;
//! * **Dashboard display** — `renderCtrlDashboardDisplay` (`control-display-weather.js:11-25`) never
//!   awaits either: `renderCtrlDashboardTypography()` (`control-dashboard-typography.js:60`) plus
//!   the three `CONFIG`-driven actions;
//! * **Weather & alerts** — `ctrlSetLoading(wrap,"Loading weather & alerts…","Reading configured
//!   source health only after this card opens.")` (`control-display-weather.js:37`) BEFORE
//!   `await api("/api/weather")` (`:38`) → a `ctrlStateCard("loading", …)`;
//! * **Event maps & cache** — `ctrlSetLoading(wrap,"Checking event maps & cache…","Reading concise
//!   cache health and maintenance state.")` (`control-cache.js:86`) before
//!   `await api("/api/maps/status")` (`:89`). The `Interactive event maps` group is built after the
//!   await (`:91`), so the pre-answer body is JUST the loading card;
//! * **Screen controls & sleep** — `renderCtrlScreenSettings` (`control-navigation.js:49-70`) never
//!   awaits: every label renders from `SETTINGS`.
//!
//! So only cards 0, 3 and 4 differ from their real body here: card 0 paints nothing, cards 3 and 4
//! paint the loading state card. `None` means "this card's real body is already what 1.5.26 paints
//! synchronously" and the caller falls through to it.
//!
//! The state cards are `ctrlStateCard(kind,title,detail)` — the same painter every other console
//! state card uses (`control_disp_ui::state_card`), so their size is the reference's.
use super::control::{ControlSpec, Painter};
use super::control_disp_ui::state_card;

/// The card's body while its read is out, or `None` when its real body is the pre-answer body too.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, idx: usize, key: &str, bx: f64, bw: f64, top: f64) -> Option<f64> {
    match idx {
        // `row.innerHTML=""` runs INSIDE the `cachedApi` callback (`control-theme.js:1-5,9`): the
        // host is empty until the catalogue answers. An already-loaded catalogue is the real body.
        0 => spec.display.is_some_and(|m| m.themes.is_empty()).then_some(0.0),
        3 => spec.weather.is_none().then(|| {
            state_card(p, &host(key, "ctrlweatheralerts"), 0, "loading", "Loading weather & alerts\u{2026}",
                "Reading configured source health only after this card opens.", bx, bw, top) - top
        }),
        4 => spec.maps.is_none().then(|| {
            state_card(p, &host(key, "ctrlmapcache"), 0, "loading", "Checking event maps & cache\u{2026}",
                "Reading concise cache health and maintenance state.", bx, bw, top) - top
        }),
        // The other three render synchronously from `CONFIG`/`SETTINGS` (`control_display.rs`'s doc).
        _ => None,
    }
}

/// The wrap `ctrlSetLoading` replaces the children of: the card key's `div.ctrlsecbody` plus that
/// card's own `div#id` root (`control_display::body_host`, the same key the real body paints under).
fn host(key: &str, id: &str) -> String {
    super::control_display::body_host(key, id)
}
