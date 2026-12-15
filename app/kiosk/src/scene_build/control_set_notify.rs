//! FX66-2 (split) — the People row's `peopleNotificationCard` (`control-people.js:148-185`), moved out
//! of `control_set_people.rs` for the 400-line guard. Its CSS and measured chain are quoted there:
//! `.people-notifications{padding:11px;border:1px;radius 12;background:var(--card)}` (`people.css:38`),
//! `.people-editor-title` 18/850, `.people-editor-note` 14/1.4 dim, and the three notif toggles as
//! `peopleButton` + ` · On/Off` pills. Nothing here changed in FX66; the split is a pure move.
use serde_json::Value;

use super::control::{font, lh_explicit, style, Painter};
use super::keys::seg;

const NOTE_ROUTE: &str = "No private delivery route is configured. Local inboxes still work normally. Set a route through Installer > Notifications (Apprise-Go).";
const NOTE_SUPPORT: &str = "Route setup supports apprise(s) through a full Apprise API server, gotify(s), ifttt, json(s), ntfy(s), form(s), and xml(s). Discord, email, Telegram, Slack, and Pushover require the Apprise API route.";
/// `peopleNotificationCard`'s delivery-disabled note (`control-people.js:161`).
const NOTE_OFF: &str = "A private route is configured, but external Dash-Go delivery is disabled in Installer > Notifications (Apprise-Go).";
/// The ready branch's own note (`:176`).
const NOTE_READY: &str = "Private messages notify only this person. Previews may appear on outside provider history or lock screens.";
/// The 24 px slot the BASE frame keeps under the notes of a branch with no delivery route (measured:
/// the two-note box is 112 px on the base witness, 88.2 without it).
const NOTE_SLOT: f64 = 24.0;

/// The notification card's branch + copy, from one person's `notifications` object:
/// `(ready, notes, status)`. `ready = routeConfigured && deliveryEnabled` (`:152`).
pub(crate) fn notif_parts(person: &Value) -> (bool, Vec<&'static str>, Option<String>) {
    let n = person.get("notifications");
    let flag = |k: &str| n.and_then(|n| n.get(k)).and_then(|b| b.as_bool()).unwrap_or(false);
    let ready = flag("routeConfigured") && flag("deliveryEnabled");
    let notes: Vec<&'static str> = if !flag("routeConfigured") {
        vec![NOTE_ROUTE, NOTE_SUPPORT]
    } else if !flag("deliveryEnabled") {
        vec![NOTE_OFF]
    } else {
        vec![NOTE_READY]
    };
    let last = n.and_then(|n| n.get("lastState")).and_then(|v| v.as_str()).filter(|s| !s.is_empty()).map(str::to_string);
    let last_at = n.and_then(|n| n.get("lastAt")).and_then(|v| v.as_i64()).filter(|v| *v > 0);
    let status = if !ready {
        None
    } else if let Some(l) = last {
        // `"Last delivery: "+String(state).replace(/-/g," ")+(lastAt?" · "+new Date(Number(lastAt)*1000).toLocaleString():"")`
        Some(format!("Last delivery: {}{}", l.replace('-', " "), last_at.map(|t| format!(" · {}", super::control_sys_update::fmt_dt(t * 1000))).unwrap_or_default()))
    } else {
        Some("Delivery route ready. No message has been sent yet.".into())
    };
    (ready, notes, status)
}

/// The card's HEIGHT for `w` — the row needs it before painting (the toggles grow the block).
/// MEASURED (base witness `controlsetpeople_1920x1080_base`): the two-notes box is 112 px —
/// `2 + 22 + 22 + 9 + 2 x 19.6 - 4` (88.2) plus one 24 px slot under the notes that the lite tier's
/// `contain:layout paint` frame compacted away.
pub(crate) fn notif_height(p: &mut Painter, person: &Value, w: f64) -> f64 {
    let (ready, notes, status) = notif_parts(person);
    let iw = w - 24.0;
    let mut h = 2.0 + 22.0 + lh_explicit(18.0, 1.22) + 9.0 + notes.len() as f64 * lh_explicit(14.0, 1.4) - 4.0;
    if !ready {
        h += NOTE_SLOT;
    }
    if ready {
        h += 9.0 + 48.0;
    }
    if let Some(s) = status {
        let lines = crate::scene_build::control_overview::wrap_text(p, &s, "Libre Franklin", 400, 15.0, iw).len().max(1);
        h += 9.0 + lines as f64 * lh_explicit(15.0, 1.35);
    }
    h
}

/// `peopleNotificationCard` (`control-people.js:148-185`): the same card paints three branches —
/// no route (`:153-159`, two notes), a route with delivery DISABLED (`:160-163`, one note), and the
/// READY branch (`:164-184`: a note, the three per-person toggles and the last-delivery status).
///
/// The toggles are `peopleNotificationButton`: `label + " · On"/" · Off"` on a `cbtn` with `.on`
/// when set (`:144-146`), and `previews.disabled = !current.privateMessages` (`:173`) — a disabled
/// button cannot be clicked, so it paints dim with NO hit.
pub(crate) fn notifications(p: &mut Painter, person: &Value, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let nk = format!("{parent}>{}", seg("section", &["people-notifications"], None, 0));
    let (ready, notes, status) = notif_parts(person);
    let iw = w - 24.0;
    let h = notif_height(p, person, w);
    let note_step = 24.0; // MEASURED: the two notes' glyph tops sit 24 px apart (176 / 200)
    let actions_h = 48.0;
    p.boxy([x, y, w, h], &style("rgba(255, 255, 255, 0.045)", "", 1.0, tok.line.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &nk);
    let tk = format!("{nk}>{}", seg("div", &["people-editor-title"], None, 0));
    super::control_set_ui::run_at(p, x + 12.0, y + 12.0, iw, "External notifications",
        &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &format!("{tk}~t0"));
    let mut yy = y + 39.0;
    for (i, note) in notes.iter().enumerate() {
        let k = format!("{nk}>{}", seg("div", &["people-editor-note"], None, i + 1));
        super::control_set_ui::run_at(p, x + 12.0, yy, iw, note,
            &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{k}~t0"));
        yy += note_step;
    }
    if ready {
        let id = person.get("id").and_then(|i| i.as_str()).unwrap_or("");
        let row = format!("{nk}>{}", seg("div", &["ctrlrow", "compact", "people-notification-actions"], None, 1));
        let n = person.get("notifications");
        let flag = |k: &str| n.and_then(|n| n.get(k)).and_then(|b| b.as_bool()).unwrap_or(false);
        let flags = [("urgentHousehold", "Urgent household alerts", flag("urgentHousehold")),
            ("privateMessages", "Private messages", flag("privateMessages")),
            ("privatePreviews", "Private message previews", flag("privatePreviews"))];
        let mut bx = x + 12.0;
        for (i, (key, label, on)) in flags.iter().enumerate() {
            let text = format!("{label} · {}", if *on { "On" } else { "Off" });
            let bw = super::control_set_ui::pill_w(p, &text, 15.0, 800);
            // `previews.disabled = !current.privateMessages` (`:173`).
            let disabled = *key == "privatePreviews" && !flag("privateMessages");
            if disabled {
                super::control_set_ui::pill_off(p, &row, i, &text, bx, yy + 9.0, bw, 48.0);
            } else {
                let tag = format!("set:people:notif:{id}:{key}");
                super::control_set_ui::pill(p, &row, i, &tag, &text, if *on { &["on"] } else { &[] }, bx, yy + 9.0, bw, 48.0);
            }
            bx += bw + 12.0;
        }
        yy += 9.0 + actions_h;
    }
    if let Some(s) = status {
        let k = format!("{nk}>{}", seg("div", &["people-notification-status"], None, 2));
        for (i, line) in crate::scene_build::control_overview::wrap_text(p, &s, "Libre Franklin", 400, 15.0, iw).iter().enumerate() {
            p.run([x + 12.0, yy + 9.0 + i as f64 * lh_explicit(15.0, 1.35), iw, lh_explicit(15.0, 1.35)], line,
                &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", "rgb(138, 138, 147)", font("Libre Franklin", 15.0, "400", 0.0)), &format!("{k}~t0"));
        }
    }
    let _ = tok.line_soft.as_str();
    y + h
}
