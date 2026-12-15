//! F15 — the Family Board's INBOX surface (`renderInbox` `:154-165`, `renderInboxPrompt`,
//! `renderDirectComposer`, `privateRow`) plus the delete-confirm layer (`renderConfirm`).
//!
//! Colours, radii and the 48 px control row are the same tokens `family_form.rs` cites; the
//! private row adds `.fb-private-row{border-left:3px solid var(--line)}` (`:21`) and the confirm
//! layer is `.fb-confirm{position:absolute;inset:0;background:rgba(0,0,0,.55)}` over a
//! `min(460px,100%)` card.
use crate::data::family_api as api;
use crate::kiosk::apps::family::{js_text, js_truthy, Draft, FamilyApp, InboxState};
use crate::render::Replay;
use serde_json::Value;

use super::chorewheel_kit::{font, run, style};
use super::family_form::title;
use super::family::{action, action_sized, button_w, note_line, wrap, Cursor, FamilyBody, ACTION_H, BADGE_H, GAP, NOTE_LH, PAD};
use super::hit::Hit;
use super::{keys::seg, Builder, Rect};

const FIELD_H: f64 = 52.0;
const CHOICE_H: f64 = 42.0;

/// `renderInbox` (`:154-165`): prompt → composer → directory → the three panes.
pub fn inbox_view(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, _bottom: f64, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    if let Some((person, pin)) = app.prompt.as_ref() {
        inbox_prompt(b, out, cur, person, pin, key, rp);
        return;
    }
    let Some(person) = app.inbox.as_ref() else {
        directory(b, out, cur, app, key, rp);
        return;
    };
    let name = person.person.get("name").map(js_text).unwrap_or_default();
    // Header card: title + the Inbox / Archive / Sent switcher + Lock inbox.
    let h: f64 = PAD + 22.0 + GAP + CHOICE_H + GAP + 2.0 * NOTE_LH + PAD;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card"], None, 0));
    b.push_box(r, &st, &ckey);
    title(b, out, [r[0] + PAD, r[1] + PAD, r[2] - 2.0 * PAD, 22.0], &format!("{name}\u{2019}s private inbox"), &ckey, rp);
    let mut y = r[1] + PAD + 22.0 + GAP;
    let mode = if person.mode.is_empty() { "inbox" } else { person.mode.as_str() };
    let arch = if person.archive.is_empty() { "Archive".to_string() } else { format!("Archive ({})", person.archive.len()) };
    let mut x = r[0] + PAD;
    for (id, label) in [("inbox", "Inbox".to_string()), ("archive", arch), ("sent", "Sent".to_string())] {
        let on = mode == id;
        let bw = button_w(&label, rp);
        let br = [x, y, bw, CHOICE_H];
        let (border, color) = if on { (C.accent, C.accent) } else { (C.line, C.fg) };
        let bst = style(C.card, 1.0, border, 14.0, color, font("Libre Franklin", 15.0, "800"));
        let bkey = format!("{ckey}>{}", seg("button", &["fb-choice-button"], None, 0));
        b.push_box(br, &bst, &bkey);
        run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &bst, br, CHOICE_H, &label, true);
        out.hits.push(Hit::new(br, format!("inbox:mode:{id}")));
        x += bw + 8.0;
    }
    let lock_w = action(b, out, [x, y], "Lock inbox", "inbox:lock", "", &ckey, 0, rp);
    let _ = lock_w;
    y += CHOICE_H + GAP;
    for line in wrap("Archive belongs only to this inbox. Deleting an archived private message does not erase the sender\u{2019}s Sent history.", r[2] - 2.0 * PAD, rp).into_iter().take(2) {
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &line, &ckey, rp);
        y += NOTE_LH;
    }
    if app.draft.is_some() {
        composer(b, out, cur, app, key, rp);
        return;
    }
    let pane = mode;
    if pane == "inbox" {
        let at = [cur.x, cur.y];
        action(b, out, at, "New private message", "compose", "primary", key, 0, rp);
        cur.y += ACTION_H + GAP;
    }
    let rows: &[Value] = match pane { "sent" => &person.sent, "archive" => &person.archive, _ => &person.inbox };
    if rows.is_empty() {
        let msg = match pane {
            "sent" => "No private messages sent from this inbox.",
            "archive" => "No archived private messages. Archive a received message to keep it out of this inbox without deleting it.",
            _ => "No private messages in this inbox.",
        };
        let r = cur.row(60.0);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["fb-empty"], None, 0)));
        let mut yy = r[1] + 18.0;
        for line in wrap(msg, r[2] - 2.0 * PAD, rp) {
            note_line(b, out, [r[0] + PAD, yy, r[2] - 2.0 * PAD, NOTE_LH], &line, key, rp);
            yy += NOTE_LH;
        }
    } else {
        for (i, note) in rows.iter().enumerate() {
            private_row(b, out, cur, note, pane, person, key, i, rp);
        }
    }
    if let Some((_, msg)) = app.inbox_confirm.as_ref() {
        let r = cur.row(2.0 * PAD + 2.0 * NOTE_LH + ACTION_H + GAP);
        let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let ckey = format!("{key}>{}", seg("div", &["fb-confirm"], None, 0));
        b.push_box(r, &st, &ckey);
        let mut y = r[1] + PAD;
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], msg, &ckey, rp);
        y += NOTE_LH;
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], "This removes the message from this recipient inbox only and cannot be undone.", &ckey, rp);
        y += NOTE_LH + GAP;
        action(b, out, [r[0] + PAD, y], "Delete from inbox", "inboxdelete", "danger", &ckey, 0, rp);
        let w = button_w("Delete from inbox", rp);
        action(b, out, [r[0] + PAD + w + 8.0, y], "Keep archived message", "inboxcancel", "", &ckey, 0, rp);
    }
}

fn inbox_prompt(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, person: &Value, pin: &str, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let name = person.get("name").map(js_text).unwrap_or_default();
    let h: f64 = PAD + 22.0 + GAP + 2.0 * NOTE_LH + GAP + NOTE_LH + 6.0 + FIELD_H + GAP + ACTION_H + PAD;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card", "fb-inbox-pin"], None, 0));
    b.push_box(r, &st, &ckey);
    title(b, out, [r[0] + PAD, r[1] + PAD, r[2] - 2.0 * PAD, 22.0], &format!("Unlock {name}\u{2019}s inbox"), &ckey, rp);
    let mut y = r[1] + PAD + 22.0 + GAP;
    for line in wrap("This unlocks only this person\u{2019}s private inbox for a short session.", r[2] - 2.0 * PAD, rp) {
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &line, &ckey, rp);
        y += NOTE_LH;
    }
    y += GAP;
    let lst = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{ckey}>label~t0"), &lst, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], NOTE_LH, "Personal inbox PIN", false);
    y += NOTE_LH + 6.0;
    let input = [r[0] + PAD, y, (r[2] - 2.0 * PAD).min(560.0), FIELD_H];
    let ist = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    b.push_box(input, &ist, &format!("{ckey}>{}", seg("input", &[], None, 0)));
    let dots: String = std::iter::repeat('\u{2022}').take(pin.chars().count()).collect();
    run(b, rp, &mut out.runs, &format!("{ckey}>pin~t0"), &ist, [input[0] + 13.0, y, input[2] - 26.0, 20.0], 20.0, if dots.is_empty() { "PIN" } else { &dots }, false);
    out.fields.push(input);
    y += FIELD_H + GAP;
    let w = action(b, out, [r[0] + PAD, y], "Unlock", "unlocknow:", "primary", &ckey, 0, rp);
    action(b, out, [r[0] + PAD + w + 8.0, y], "Cancel", "inboxcancel", "", &ckey, 0, rp);
}

fn directory(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    for line in wrap("Choose an inbox. Private message details and unread state stay hidden until that person opens their inbox.", cur.w, rp) {
        let r = cur.row(NOTE_LH);
        note_line(b, out, r, &line, key, rp);
    }
    if app.board.inboxes.is_empty() {
        let r = cur.row(60.0);
        let st = style("transparent", 1.0, C.line, 16.0, C.dim, font("Libre Franklin", 14.0, "400"));
        b.push_box(r, &st, &format!("{key}>{}", seg("div", &["fb-empty"], None, 0)));
        note_line(b, out, [r[0] + PAD, r[1] + 18.0, r[2] - 2.0 * PAD, NOTE_LH], "Add active household people in Dashboard Control before using private inboxes.", key, rp);
        return;
    }
    for person in &app.board.inboxes {
        let id = person.get("id").map(js_text).unwrap_or_default();
        let name = person.get("name").map(js_text).unwrap_or_default();
        let protected = person.get("protected").map(js_truthy).unwrap_or(false);
        let label_w = button_w(if protected { "Unlock inbox" } else { "Open inbox" }, rp);
        // `.fb-inbox-card{grid-template-columns:1fr}` + `.fb-action{width:100%}` below 760 px.
        let card = super::family_narrow::inbox_card(cur.vw, cur.w, label_w);
        let r = cur.row(card.h);
        let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
        let ckey = format!("{key}>{}", seg("section", &["fb-card", "fb-inbox-card"], None, 0));
        b.push_box(r, &st, &ckey);
        let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 17.0, "400"));
        run(b, rp, &mut out.runs, &format!("{ckey}>strong~t0"), &strong, [r[0] + PAD, r[1] + PAD, r[2] - 2.0 * PAD - 160.0, 23.0], 23.0, &name, false);
        let small = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        let sub = if protected { "Private inbox \u{00b7} PIN required" } else { "Private inbox" };
        run(b, rp, &mut out.runs, &format!("{ckey}>small~t0"), &small, [r[0] + PAD, r[1] + PAD + 23.0 + 5.0, r[2] - 2.0 * PAD, 17.0], 17.0, sub, false);
        let label = if protected { "Unlock inbox" } else { "Open inbox" };
        if card.stacked {
            action_sized(b, out, [r[0] + PAD, r[1] + card.act_dy], card.act_w, label, &format!("unlock:{id}"), "primary", &ckey, 0, rp);
        } else {
            action(b, out, [r[0] + r[2] - PAD - card.act_w, r[1] + (r[3] - ACTION_H) / 2.0], label, &format!("unlock:{id}"), "primary", &ckey, 0, rp);
        }
    }
}

fn private_row(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, note: &Value, pane: &str, _person: &InboxState, key: &str, idx: usize, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let id = note.get("id").map(js_text).unwrap_or_default();
    let text = note.get("text").map(js_text).unwrap_or_default();
    let urgent = note.get("priority").and_then(Value::as_str) == Some("urgent");
    let withdrawn = note.get("withdrawn").map(js_truthy).unwrap_or(false);
    let archived = pane == "archive";
    let peer = if pane == "sent" {
        note.get("recipientNameSnapshot").map(js_text).unwrap_or_else(|| "Recipient".into())
    } else {
        note.get("senderNameSnapshot").map(js_text).unwrap_or_else(|| "Sender".into())
    };
    let when = api::private_when(note.get("createdAt").and_then(Value::as_i64).unwrap_or(0), &crate::time::tz::Zone::load_default());
    let mut acts: Vec<(&str, &str)> = Vec::new();
    if pane == "sent" && !withdrawn && !note.get("recipientReadAt").map(js_truthy).unwrap_or(false) { acts.push(("Withdraw", "withdraw")); }
    if pane == "inbox" { acts.push(("Archive", "archive")); }
    if archived { acts.push(("Restore", "restore")); acts.push(("Delete", "delmsg")); }
    let widths: Vec<f64> = acts.iter().map(|(l, _)| button_w(l, rp)).collect();
    let act_w: f64 = widths.iter().sum::<f64>() + 8.0 * (acts.len().saturating_sub(1)) as f64;
    let h = (2.0 * PAD + if urgent || withdrawn || archived { BADGE_H + 5.0 } else { 0.0 } + 23.0 + 5.0 + 17.0).max(64.0);
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let mut st = st;
    st.border_width = [1.0, 1.0, 1.0, 3.0]; // `.fb-private-row{border-left:3px solid}`
    let rkey = format!("{key}>{}", seg("article", &["fb-note-row", "fb-private-row"], None, 0));
    b.push_box(r, &st, &rkey);
    let mut y = r[1] + PAD;
    let mut x = r[0] + PAD;
    if urgent { let w = badge(b, out, [x, y], "Urgent", true, &rkey, rp); x += w; }
    if withdrawn { let w = badge(b, out, [x, y], "Withdrawn", false, &rkey, rp); x += w; }
    if archived { badge(b, out, [x, y], "Archived", false, &rkey, rp); }
    if urgent || withdrawn || archived { y += BADGE_H + 5.0; }
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 17.0, "400"));
    let main_w = r[2] - 2.0 * PAD - 24.0 - act_w;
    run(b, rp, &mut out.runs, &format!("{rkey}>strong[{idx}]~t0"), &strong, [r[0] + PAD, y, main_w, 23.0], 23.0, &text, false);
    let small = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
    let meta = format!("{}{peer} \u{00b7} {when}", if pane == "sent" { "To " } else { "From " });
    run(b, rp, &mut out.runs, &format!("{rkey}>small[{idx}]~t0"), &small, [r[0] + PAD, y + 28.0, main_w, 17.0], 17.0, &meta, false);
    let mut x = r[0] + r[2] - PAD - act_w;
    for (i, (label, what)) in acts.iter().enumerate() {
        let kind = if *what == "withdraw" || *what == "delmsg" { "danger" } else { "" };
        action(b, out, [x, r[1] + (h - ACTION_H) / 2.0], label, &format!("msg:{what}:{id}"), kind, &rkey, 0, rp);
        x += widths[i] + 8.0;
    }
}

fn badge(b: &mut Builder, out: &mut FamilyBody, at: [f64; 2], label: &str, urgent: bool, key: &str, rp: &mut Replay) -> f64 {
    let cl = out.colors.clone();
    let C = cl.strs();
    let m = rp.measure_cached(label, "Libre Franklin", 800, 12.0, 0.0);
    let w = (m.width as f64 + 16.0 + 2.0).max(22.0);
    let r = [at[0], at[1], w, BADGE_H];
    let (border, color) = if urgent { (C.today, C.today) } else { (C.line, C.dim) };
    let st = style("rgba(0, 0, 0, 0)", 1.0, border, 999.0, color, font("Libre Franklin", 12.0, "800"));
    let bkey = format!("{key}>{}", seg("span", &["fb-badge"], None, 0));
    b.push_box(r, &st, &bkey);
    run(b, rp, &mut out.runs, &format!("{bkey}~t0"), &st, r, BADGE_H, label, true);
    w + 6.0
}

/// `renderConfirm` (`:166`): the scrim over the whole body and a centred 460 px card.
pub fn confirm_view(b: &mut Builder, out: &mut FamilyBody, body: Rect, app: &FamilyApp, msg: &str, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let _ = app;
    let dim = style("rgba(0, 0, 0, 0.55)", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400"));
    b.push_box(body, &dim, &format!("{key}>{}", seg("div", &["fb-confirm"], None, 0)));
    let w = body[2].min(460.0);
    let h = 2.0 * PAD + 2.0 * NOTE_LH + ACTION_H + GAP;
    let r = [body[0] + (body[2] - w) / 2.0, body[1] + (body[3] - h) / 2.0, w, h];
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card"], None, 0));
    b.push_box(r, &st, &ckey);
    let strong = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 17.0, "400"));
    run(b, rp, &mut out.runs, &format!("{ckey}>strong~t0"), &strong, [r[0] + PAD, r[1] + PAD, w - 2.0 * PAD, 23.0], 23.0, msg, false);
    note_line(b, out, [r[0] + PAD, r[1] + PAD + 23.0, w - 2.0 * PAD, NOTE_LH], "This cannot be undone.", &ckey, rp);
    let y = r[1] + r[3] - PAD - ACTION_H;
    let bw = action(b, out, [r[0] + PAD, y], "Delete Family Note", "confirm:delete", "danger", &ckey, 0, rp);
    action(b, out, [r[0] + PAD + bw + 8.0, y], "Keep Family Note", "confirm:keep", "", &ckey, 0, rp);
}

/// The composer (`renderDirectComposer`, `:159`).
fn composer(b: &mut Builder, out: &mut FamilyBody, cur: &mut Cursor, app: &FamilyApp, key: &str, rp: &mut Replay) {
    let cl = out.colors.clone();
    let C = cl.strs();
    let Some(draft) = app.draft.as_ref() else { return };
    let person = app.inbox.as_ref().map(|i| i.person.clone()).unwrap_or(Value::Null);
    let name = person.get("name").map(js_text).unwrap_or_default();
    let h: f64 = PAD + 22.0 + GAP + 2.0 * NOTE_LH + GAP + CHOICE_H + GAP + FIELD_H + GAP + CHOICE_H + GAP + ACTION_H + PAD;
    let r = cur.row(h);
    let st = style(C.card, 1.0, C.line, 16.0, C.fg, font("Libre Franklin", 16.0, "400"));
    let ckey = format!("{key}>{}", seg("section", &["fb-card", "fb-form"], None, 0));
    b.push_box(r, &st, &ckey);
    title(b, out, [r[0] + PAD, r[1] + PAD, r[2] - 2.0 * PAD, 22.0], "New private message", &ckey, rp);
    let mut y = r[1] + PAD + 22.0 + GAP;
    for line in wrap(&format!("From {name}. Private messages never create a dashboard alert, including urgent messages."), r[2] - 2.0 * PAD, rp).into_iter().take(2) {
        note_line(b, out, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], &line, &ckey, rp);
        y += NOTE_LH;
    }
    y += GAP;
    let others: Vec<(&str, &str)> = app.board.inboxes.iter().filter_map(|p| {
        let id = p.get("id").and_then(Value::as_str)?;
        if Some(id) == person.get("id").and_then(Value::as_str) { return None }
        Some((id, p.get("name").and_then(Value::as_str).unwrap_or("")))
    }).collect();
    y = super::family_form::choice_row(b, out, [r[0] + PAD, y], r[2] - 2.0 * PAD, "To", &others, &draft.recipient, "recipient", &ckey, rp) + GAP;
    let lst = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(b, rp, &mut out.runs, &format!("{ckey}>label~t0"), &lst, [r[0] + PAD, y, r[2] - 2.0 * PAD, NOTE_LH], NOTE_LH, "Message", false);
    y += NOTE_LH + 6.0;
    let input = [r[0] + PAD, y, r[2] - 2.0 * PAD, FIELD_H];
    let ist = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 17.0, "700"));
    b.push_box(input, &ist, &format!("{ckey}>{}", seg("input", &[], None, 0)));
    run(b, rp, &mut out.runs, &format!("{ckey}>msg~t0"), &ist, [input[0] + 13.0, y, input[2] - 26.0, 20.0], 20.0, &draft.text, false);
    out.fields.push(input);
    y += FIELD_H + GAP;
    y = super::family_form::choice_row(b, out, [r[0] + PAD, y], r[2] - 2.0 * PAD, "Priority", &[("normal", "Normal"), ("urgent", "Urgent")], &draft.priority, "dprio", &ckey, rp) + GAP;
    let w = action(b, out, [r[0] + PAD, y], "Send private message", "send", "primary", &ckey, 0, rp);
    action(b, out, [r[0] + PAD + w + 8.0, y], "Cancel", "cancelcompose", "", &ckey, 0, rp);
}

/// The draft's recipient/text/priority, exposed so a tap can update it without a second type.
pub fn draft_set(d: &mut Draft, tag: &str) -> bool {
    if let Some(id) = tag.strip_prefix("recipient:") { d.recipient = id.to_string(); return true }
    if let Some(p) = tag.strip_prefix("dprio:") { d.priority = p.to_string(); return true }
    false
}
