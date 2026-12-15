//! F22i — Messages sections 7 (Jokes / Quotes / Facts → `renderCtrlFeeds`) and 8 (Feed providers &
//! API keys → `renderCtrlSources`).
//!
//! Quoted: `renderCtrlFeeds` (`control-special-feeds.js:200-246`) — the intro `ctrlStateCard`, the
//! single `Refresh now`, `div.feeditemlist` rows (`Pulled` pill, `.cm` = source · edited · weight,
//! `Edit` + confirm-armed `Del`) and the pulled-item editor. `renderCtrlSources` (`:111-198`) — the
//! intro card, `div.msgactiongrid` (`Refresh now`, `Save selection`), `div.sourcegrid.compactsourcegrid`
//! of `caction` buttons (`bt` = the label, `bd` = `sourceLine(d,st)`), then `div.sourcehealth.compact`
//! (a `Source health` state card plus the `Provider details` disclosure). The grid is four tracks
//! (`message-scroll-feed.css:284-289`) and its buttons are `min-height:58` with a one-line `.bd`
//! (`:248-255`).
//!
//! Both cards are fed by ONE `GET /api/message-sources` (`:115,204`), so the payload is cached per
//! card exactly like the JS's `api()`/`CTRL_CACHE` pair.
use serde_json::Value;

use super::control::{font, style, Painter};
use super::control_content::ContentModel;
use super::control_content_ui as ui;
use super::keys::seg;
use super::control_overview::wrap_text;

fn missing(p: &mut Painter, m: &ContentModel, sec: usize, hk: &str, what: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let (kind, title, detail) = match &m.cards[sec].err {
        Some(e) => ("bad", format!("{what} unavailable"), e.clone()),
        None => ("info", format!("Loading {what}…"), "Reading cached quotes, jokes, and facts.".to_string()),
    };
    ui::state_card(p, hk, 0, kind, &title, &detail, bx, bw, top) - top
}

/// `renderCtrlFeeds` (`:200-246`).
pub(crate) fn feeds(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(6) {
        return missing(p, m, 6, hk, "Pulled messages", bx, bw, top);
    }
    let Some(data) = m.cards[6].data.as_ref() else { return 0.0 };
    let cache = data.get("cache").cloned().unwrap_or(Value::Null);
    let mut y = top;
    // State card → action grid is ADJACENT (measured on `controlfeeds`: card 532+56 = 588 = grid top).
    y += ui::state_card(p, hk, 0, "info", "Pulled items", "Cached jokes, quotes, and facts rotate with your messages.", bx, bw, y) - y;
    match m.form.filter(|f| f.sec == 6) {
        Some(f) => {
            let fk = format!("{hk}>{}", seg("div", &["compeditor"], None, 1));
            p.boxy([bx, y, bw, 0.0], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &fk);
            let mut fy = ui::field(p, &fk, 0, "Pulled item", &f.fields[0], Some("Edits persist across feed refreshes."), "msg:focus:0", m.osk.as_ref(), bx, bw, y) + 12.0;
            let opts: Vec<(String, String, bool)> =
                crate::kiosk::apps::control_content_form::WEIGHTS.iter().map(|(l, v)| (format!("msg:weight:{v}"), l.to_string(), f.weight == *v)).collect();
            fy = ui::picker(p, &fk, 0, "msgweight", "Pulled item priority", None, &opts, 3, bx, bw, fy) + 12.0;
            let items = [(String::from("msg:feed-save|Save pulled item"), true, false), (String::from("msg:cancel|Cancel"), false, false)];
            return ui::action_grid(p, &fk, 2, false, &items, bx, bw, fy) - top;
        }
        None => {
            let act = [(String::from("msg:refresh|Refresh now"), true, false)];
            // …then the list 8 px below the 48 px action row (`controlfeeds`: 636 → 644).
            y += ui::action_grid(p, hk, 1, true, &act, bx, bw, y) - y + 8.0;
        }
    }
    let rows: Vec<&Value> = cache.get("items").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let panel_h = 2.0 + 16.0 + (rows.len().max(1) as f64) * 66.0 + (rows.len().max(1) as f64 - 1.0) * 8.0 + if rows.is_empty() { 39.0 } else { 0.0 };
    let lk = ui::list_panel(p, hk, 2, "feeditemlist", bx, bw, y, panel_h);
    let mut ry = y + 9.0;
    if rows.is_empty() {
        ry = ui::state_card(p, &lk, 0, "empty", "No pulled items yet", "Enable a source in Feed providers & API keys and tap Refresh now.", bx + 8.0, bw - 18.0, ry) + 8.0;
    }
    for (i, it) in rows.iter().enumerate() {
        let id = it.get("id").and_then(Value::as_i64).unwrap_or(0);
        let text = it.get("text").and_then(Value::as_str).unwrap_or("");
        let mut parts: Vec<String> = Vec::new();
        parts.push(it.get("source").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("source").to_string());
        if it.get("edited").and_then(Value::as_bool).unwrap_or(false) {
            parts.push("edited".into());
        }
        parts.push(crate::kiosk::apps::control_content_form::weight_label(it.get("weight").and_then(Value::as_i64).unwrap_or(1)));
        ry = ui::row(p, &lk, i, "feeditemrow", "Pulled", text, &parts.join(" · "), Some((&format!("msg:feed-edit:{id}"), "Edit")), Some((&format!("msg:feed-del:{id}"), "Delete")), ("", false), bx + 9.0, bw - 18.0, ry) + 8.0;
    }
    // The body ends at the list panel's own bottom (measured on `controlfeeds`: card 434+397 = 831,
    // i.e. the panel bottom 802 + the card's 29 px tail).
    (y + panel_h).max(ry - 8.0) - top
}

/// `renderCtrlSources` (`:111-198`).
pub(crate) fn sources(p: &mut Painter, m: &ContentModel, hk: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    if !m.has(7) {
        return missing(p, m, 7, hk, "Feed providers & API keys", bx, bw, top);
    }
    let Some(data) = m.cards[7].data.as_ref() else { return 0.0 };
    let defs: Vec<&Value> = data.get("defs").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let cache = data.get("cache").cloned().unwrap_or(Value::Null);
    let status: Vec<&Value> = cache.get("sourceStatus").and_then(Value::as_array).map(|a| a.iter().collect()).unwrap_or_default();
    let enabled: Vec<String> = data
        .get("prefs")
        .and_then(|p| p.get("enabled"))
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let mut y = top;
    // State card → action grid is ADJACENT (measured on `controlsrcs`: 666 = card 610+56).
    y += ui::state_card(p, hk, 0, "info", "Feed providers & API keys", "Choose message feed categories and optional online providers. Local text remains available when online sources are unavailable.", bx, bw, y) - y;
    let act = [(String::from("msg:refresh|Refresh now"), true, false), (String::from("msg:save-sel|Save selection"), false, false)];
    // …then the grid 8 px below the action row (`controlsrcs`: 714 → 722).
    y += ui::action_grid(p, hk, 1, false, &act, bx, bw, y) - y + 8.0;
    // `div.sourcegrid.compactsourcegrid`: four tracks, 8 px gap, 58 px buttons.
    let gk = format!("{hk}>{}", seg("div", &["sourcegrid", "compactsourcegrid"], None, 2));
    let cols = 4usize;
    let tracks = super::control::fr_tracks(bw - 8.0 * (cols - 1) as f64, cols);
    let rows = defs.len().div_ceil(cols).max(1);
    p.boxy([bx, y, bw, 0.0], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &gk);
    if defs.is_empty() {
        y = ui::state_card(p, &gk, 0, "empty", "No source definitions found", "Message source definitions did not load.", bx, bw, y) + 12.0;
    }
    for (i, d) in defs.iter().enumerate() {
        let id = d.get("id").and_then(Value::as_str).unwrap_or("");
        let label = d.get("label").and_then(Value::as_str).unwrap_or("");
        let st = status.iter().find(|s| s.get("id").and_then(Value::as_str) == Some(id)).copied();
        let on = enabled.iter().any(|e| e == id);
        let line = source_line(st);
        let ci = i % cols;
        let ri = i / cols;
        let tx = bx + tracks[..ci].iter().sum::<f64>() + 8.0 * ci as f64;
        let ty = y + ri as f64 * (70.0 + 8.0);
        // `.sourcegrid .cbtn.actionbtn` is 70 px tall (measured on `controlsrcs`: 722 → 792).
        source_button(p, &gk, i, label, &line, on, d, st, &format!("msg:src:{id}"), [tx, ty, tracks[ci], 70.0]);
    }
    y += rows as f64 * 70.0 + (rows as f64 - 1.0) * 8.0 + 10.0;
    // `div.sourcehealth.compact` (`:129,147-168`).
    let sk = format!("{hk}>{}", seg("div", &["sourcehealth", "compact"], None, 3));

    p.boxy([bx, y, bw, 0.0], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &sk);
    if !defs.is_empty() {
        let active: Vec<&Value> = defs.iter().copied().filter(|d| enabled.iter().any(|e| Some(e.as_str()) == d.get("id").and_then(Value::as_str))).collect();
        let fallback = active.iter().filter(|d| status.iter().any(|s| Some(s.get("id").and_then(Value::as_str)) == Some(d.get("id").and_then(Value::as_str)) && !s.get("ok").and_then(Value::as_bool).unwrap_or(false))).count();
        let skipped: usize = status.iter().map(|s| s.get("skipped").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0)).sum();
        let summary = if fallback > 0 {
            format!("{} categor{} using local text.", fallback, if fallback == 1 { "y is" } else { "ies are" })
        } else {
            "Enabled categories are ready.".to_string()
        };
        let summary = if skipped > 0 { format!("{summary} Optional keyed providers skipped: {skipped}.") } else { summary };
        y += ui::state_card(p, &sk, 0, if fallback > 0 { "warn" } else { "ok" }, "Source health", &summary, bx, bw, y) - y + 8.0;
        // `details.sourceproviderdetails` with its two-column provider list (`messages-osk.css:119-167`).
        let dk = format!("{sk}>{}", seg("details", &["sourceproviderdetails"], None, 0));
        // A CLOSED `<details>` still lays its content out past the card (the 1.5.26 quirk the
        // Default-messages drawer records too): the captured summary is 48 px + 2 px border and the
        // four provider rows sit below it, clipped, without extending the card.
        let dh = 50.0 + if m.providers_open { provider_list_h(defs.len(), bw) } else { 0.0 };
        p.boxy([bx, y, bw, dh], &style("rgba(255, 255, 255, 0.025)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "750", 0.0)), &dk);
        let label = if m.providers_open { "Hide provider details" } else { "Provider details" };
        let mut st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
        st.font.text_transform = "uppercase".into();
        p.run([bx + 10.0, y + 17.0, bw - 20.0, 15.0], label, &st, &format!("{dk}>summary[0]~t0"));
        p.hit([bx, y, bw, 48.0], "msg:providers");
        // FX108: a CLOSED `Provider details` lays NO rows — the capture's rows are layout-only
        // (the same quirk family as the builtins drawer); the frame's `dh` already withholds
        // their height, so skipping the paint is the whole fix.
        if m.providers_open {
            // `div.sourceproviderlist` wrapper (`control-special-feeds.js:163-171`).
            let lk = format!("{dk}>{}", seg("div", &["sourceproviderlist"], None, 0));
            p.boxy([bx, y + 48.0, bw, 0.0], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &lk);
            let cw = (bw - 22.0 - 8.0) / 2.0;
            for (i, d) in defs.iter().enumerate() {
                let id = d.get("id").and_then(Value::as_str).unwrap_or("");
                let label = d.get("label").and_then(Value::as_str).unwrap_or("");
                let st = status.iter().find(|s| s.get("id").and_then(Value::as_str) == Some(id)).copied();
                let ci = i % 2;
                let ri = i / 2;
                let tx = bx + 11.0 + ci as f64 * (cw + 8.0);
                let ty = y + 49.0 + ri as f64 * 57.0;
                let rk = format!("{lk}>{}", seg("div", &["sourceproviderrow"], None, i));
                p.boxy([tx, ty, cw, 49.0], &style("rgba(0, 0, 0, 0.10)", "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "850", 0.0)), &rk);
                p.run([tx + 9.0, ty + 8.0, cw - 18.0, 15.0], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "850", 0.0)), &format!("{rk}>span.ct[0]~t0"));
                p.run([tx + 10.0, ty + 25.5, cw - 18.0, 14.0], &source_detail(d, st), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 11.0, "400", 0.0)), &format!("{rk}>span.cm[1]~t0"));
            }
        }
        // A CLOSED details does not extend the card (its rows are clipped, like the builtins drawer).
        y += dh + if m.providers_open { 8.0 } else { 0.0 };
    }
    y - top
}

fn provider_list_h(n: usize, bw: f64) -> f64 {
    let rows = n.div_ceil(2).max(1) as f64;
    let _ = bw;
    10.0 + rows * 60.0
}

/// `sourceLine(d,st)` (`:130-134`).
fn source_line(st: Option<&Value>) -> String {
    let Some(st) = st else { return "Not refreshed yet.".into() };
    if st.get("ok").and_then(Value::as_bool).unwrap_or(false) {
        let by = st.get("servedByLabel").and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("online");
        format!("Last: {by}")
    } else {
        "Using local text".into()
    }
}

/// `sourceDetailLine(d,st)` (`:135-146`).
fn source_detail(d: &Value, st: Option<&Value>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let providers = d.get("providerLabels").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let keyed = d.get("keyEnv").and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let errs = st.and_then(|s| s.get("errors")).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let skipped = st.and_then(|s| s.get("skipped")).and_then(Value::as_array).map(|a| a.len()).unwrap_or(0);
    let nsfw = if d.get("nsfw").and_then(Value::as_bool).unwrap_or(false) { "NSFW · " } else { "" };
    let prov = if providers > 0 { format!("{providers} online fallback{}", if providers == 1 { "" } else { "s" }) } else { "local only".into() };
    parts.push(format!("{nsfw}{prov}"));
    if keyed > 0 {
        parts.push("optional API key supported".into());
    }
    if errs > 0 {
        parts.push(format!("{errs} provider issue{}", if errs == 1 { "" } else { "s" }));
    }
    if skipped > 0 {
        parts.push(format!("{skipped} keyed provider{} skipped", if skipped == 1 { "" } else { "s" }));
    }
    parts.join(" · ")
}

/// One `caction` in the source grid: `.bt` 14 px, `.bd` 11 px clamped to ONE line, `min-height:58`.
#[allow(clippy::too_many_arguments)]
fn source_button(p: &mut Painter, parent: &str, idx: usize, label: &str, line: &str, on: bool, d: &Value, st: Option<&Value>, tag: &str, r: [f64; 4]) {
    let tok = p.t.clone();
    let mut cls = vec!["cbtn", "actionbtn"];
    if on {
        cls.push("on");
    }
    if d.get("nsfw").and_then(Value::as_bool).unwrap_or(false) {
        cls.push("nsfwsource");
    }
    if st.map(|s| !s.get("ok").and_then(Value::as_bool).unwrap_or(false)).unwrap_or(false) {
        cls.push("warnsource");
    }
    let key = format!("{parent}>{}", seg("button", &cls, None, idx));
    let (bg, bc) = if on { (tok.accent_bg.as_str(), tok.accent_border.as_str()) } else { (tok.fill_quiet.as_str(), tok.line_soft.as_str()) };
    p.boxy(r, &style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &key);
    // `.cbtn.actionbtn`'s `span.bt` sits 12 px down and `.bd` 41 px down (measured on `controlsrcs`:
    // 722 → 734 / 763), both 13 px in from the border (`padding` + 1 px border).
    p.run([r[0] + 13.0, r[1] + 12.0, r[2] - 26.0, 16.0], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{key}>span.bt[0]~t0"));
    let bd = wrap_text(p, line, "Libre Franklin", 400, 11.0, r[2] - 20.0).into_iter().next().unwrap_or_default();
    p.run([r[0] + 13.0, r[1] + 41.0, r[2] - 26.0, 13.0], &bd, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 11.0, "400", 0.0)), &format!("{key}>span.bd[1]~t0"));
    p.hit(r, tag);
}
