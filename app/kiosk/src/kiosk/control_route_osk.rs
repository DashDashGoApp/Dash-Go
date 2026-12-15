//! FX67 — the console's LIVE `#osk` panel: ONE `position:fixed` keyboard over whichever surface
//! opened it, appended after the console's own items and joined into the hit table.
//!
//! 1.5.26 has a single `#osk` element for the whole dashboard (`shared-osk.js:1-30`, the CSS
//! `#osk{position:fixed;left:0;right:0;bottom:0;z-index:10020}`, `messages-osk.css:34-50`), and
//! every field that takes typed text calls the same `showOSKFor(input)` to open it. The console has
//! four such owners now:
//!
//! * the Settings page's `oskInput` fields (`control-content-osk.js:97-98` → `control_osk`);
//! * the Household Schedules rule editor (`hscEditRule`, `control-household-schedules.js` →
//!   `hsc_edit`);
//! * the Messages page's fields (FX67-1 → `control_content_osk`).
//!
//! [`append_keyboards`] appends the open one (at most one surface is open at a time: a page switch
//! closes the surface's editor), so a cap press is the same `tap_control` → hit →
//! `osk:key:<token>` route a button takes, and a press that lands on a cap is never the
//! outside-panel dismiss (the panel reaches past the console panel's bottom edge).
//!
//! Split out of `control_route.rs` for the 400-line guard (FX67).
use crate::kiosk::apps::control::Control;
use crate::render::Replay;
use crate::scene_build::hit::Hit;

/// Append the live `#osk` panel's items and its hit table (`build_osk_panel`). The panel's own
/// background is a hit BEFORE the caps, so `hit_at`'s last-match-wins keeps the keys on top.
pub(crate) fn append_osk(built: &mut crate::scene_build::control::ControlBuild, vp: (f64, f64), tree: &serde_json::Value, theme: &str, rp: &mut Replay) {
    let (items, geom) = crate::scene_build::osk::build_osk_panel_themed(vp.0, vp.1, tree, "html[0]>body[0]", theme, rp);
    built.items.extend(items);
    built.hits.push(Hit::new(crate::scene_build::osk::panel_rect(&geom), "osk:panel".into()));
    for row in &geom.rows {
        for k in &row.keys {
            if let Some(tok) = crate::kiosk::osk_live::token_of(k) {
                built.hits.push(Hit::new(crate::scene_build::osk::key_rect(k), format!("osk:key:{tok}")));
            }
        }
    }
}

/// The keyboard of whichever console surface has a field focused, appended over the console's
/// items. `None` when no surface's keyboard is up (the common case: every committed capture).
pub(crate) fn append_keyboards(
    built: &mut crate::scene_build::control::ControlBuild,
    vp: (f64, f64),
    c: &Control,
    theme: &str,
    rp: &mut Replay,
) {
    // F22m: the Settings page's live keyboard.
    if let Some(st) = c.settingspage.as_ref()
        && st.osk.is_open() {
            return append_osk(built, vp, &st.osk.tree(), theme, rp);
        }
    // F22n: the Household Schedules editor's keyboard is the same `#osk` panel.
    if let Some(e) = c.hsc_edit.as_ref()
        && e.is_open() {
            return append_osk(built, vp, &e.tree(), theme, rp);
        }
    // FX67-1: the Messages page's fields (`oskInput` + `showOSKFor`).
    if let Some(m) = c.content.as_ref()
        && m.osk.is_open() {
            append_osk(built, vp, &m.osk.tree(), theme, rp);
        }
}

/// The hit tag of the field the open keyboard is editing (`None` = no keyboard, or its field is
/// not on the page any more). Read by `Session::centre_osk_field`.
pub(crate) fn focused_tag(c: &Control) -> Option<String> {
    if let Some(st) = c.settingspage.as_ref()
        && st.osk.is_open() {
            return st.osk.target.as_ref().map(|t| t.hit_tag());
        }
    if let Some(e) = c.hsc_edit.as_ref()
        && e.is_open() {
            return e.field.map(|f| f.hit_tag().to_string());
        }
    if let Some(m) = c.content.as_ref()
        && m.osk.is_open() {
            return m.osk.target.map(|t| t.hit_tag());
        }
    None
}
