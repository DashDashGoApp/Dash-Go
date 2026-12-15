//! F22j — the Security / PIN card body (`#ctrlsecurity`, `renderCtrlSecurity`,
//! `control-location-lock.js:245-282`).
//!
//! Paint order and CSS, quoted: `ctrlStateCard(enabled?"good":"info", "PIN protection: On|Off", …)`
//! then, when a timeout label exists, `ctrlStateCard("info","Unlock duration",st.timeoutLabel)`;
//! then `div.ctrlrow.compact` with `Change PIN` / `Remove PIN`(`danger`) / `Lock now`
//! (`.ctrlrow{display:flex;flex-wrap:wrap;gap:12px}` `control-overlay.css:47`,
//! `.ctrlrow.compact .cbtn{min-height:48;padding:7px 12px;font-size:15px}` `consistency.css:117-122`);
//! then `actionGroup("Lock timing","How long an unlock session remains valid.","displaygroup
//! displaycompact locktiming")` whose grid is renamed `locktiming-body`
//! (`#ctrlsecurity .locktiming-body{display:flex;flex-direction:column;gap:12px}`,
//! `.locktiming-cluster{gap:7px}`, `.locktiming-label{12px;850;.075em;uppercase;dimmer}`,
//! `.locktiming-grid{gap:8px}`, `-short` 3 tracks / `-long` 4 tracks — `display-location.css:131-141`).
//!
//! FX90 — the buttons are NOT the ones `display-location.css:138-141` describes. That block
//! (`.locktiming-grid .cbtn.actionbtn{min-height:64px;padding:9px 10px}`, `.bt{15px;1.12}`,
//! `.bd{12px;1.2}`) is (0,3,0) and loses to `layout.css:186-192`'s
//! `#ctrl .ctrlpage .cbtn.actionbtn` / `.bt{16px;1.15}` / `.bd{13px;1.3}` at (1,3,0) — layout.css
//! is also LAST in the bundle. Both captures agree: `.bt` glyph +12 from the frame, `.bd` glyph
//! +41, one-line buttons 70 px. So the options are painted by `control_disp_ui::act_button` with
//! `act_h`, the same widget the Display cards use, and `.locktiming-label`'s line box is the
//! measured 15 px.
//!
//! `#ctrlsecurity` sets no flex/gap of its own, so the card's blocks stack FLUSH (only the action
//! group's own 12 px padding separates it) — exactly what the capture shows.
use serde_json::Value;

use super::control::Painter;
use super::control_disp_ui;
use super::control_overview::wrap_text;
use super::control_set_ui::state_card;
use super::keys::seg;
use super::control::{fr_tracks, font, style};

/// `.locktiming-label`'s line box at its 12 px size — MEASURED on both captures (the label glyph
/// top to the grid's top edge is 22 = 15 + the cluster's 7 px gap; the shaped `lh_explicit(12,1.35)`
/// the port used to apply reads 16 and pushed the whole grid 1 px down at every tier).
const LABEL_LH: f64 = 15.0;

/// One `{value,label,seconds}` timing option (`/api/lock/status` `options[]`).
fn options(d: &Value) -> Vec<Value> {
    d.get("options").and_then(|o| o.as_array()).cloned().unwrap_or_default()
}

fn seconds(o: &Value) -> Option<f64> {
    o.get("seconds").and_then(|s| s.as_f64())
}

/// `lockTimingChoice`'s `.bt` / `.bd` (`control-location-lock.js:262-267`).
fn choice_text(o: &Value, current: &str) -> (String, String) {
    let value = o.get("value").and_then(|v| v.as_str()).unwrap_or("");
    let selected = value == current;
    let label = o.get("label").and_then(|l| l.as_str()).unwrap_or("");
    let bt = format!("{}{}", if selected { "\u{2713} " } else { "" }, label);
    let bd = match (seconds(o), o.get("seconds")) {
        (Some(s), _) if s > 0.0 => format!("{} seconds", s as i64),
        (Some(_), _) => "Requires PIN every open".to_string(),
        (None, _) => "Valid until reboot".to_string(),
    };
    (bt, bd)
}

/// The card body; returns its height.
pub(crate) fn body(p: &mut Painter, d: Option<&Value>, armed: Option<&str>, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let Some(d) = d else { return 0.0 };
    let mut yy = y;
    let unavailable = d.get("available").and_then(|a| a.as_bool()) == Some(false);
    if unavailable {
        let msg = d.get("error").and_then(|e| e.as_str()).unwrap_or("The local PIN configuration cannot be read. Use the documented local recovery flag, then restart the dashboard control server.");
        return state_card(p, parent, 0, "warn", "PIN protection unavailable", msg, x, w, yy) - y;
    }
    let enabled = d.get("enabled").and_then(|e| e.as_bool()) == Some(true);
    let (kind, title, detail) = if enabled {
        ("good", "PIN protection: On",
         "Persistent chalkboard storage and Dashboard Control settings require an unlocked session. Locked users get a temporary scratch board only.")
    } else {
        ("info", "PIN protection: Off",
         "No PIN is configured. Dashboard Control and the saved chalkboard are available without unlocking.")
    };
    yy = state_card(p, parent, 0, kind, title, detail, x, w, yy);
    let label = d.get("timeoutLabel").and_then(|l| l.as_str()).unwrap_or("");
    if enabled && !label.is_empty() {
        yy = state_card(p, parent, 1, "info", "Unlock duration", label, x, w, yy);
    }
    // `div.ctrlrow.compact`
    let row = format!("{parent}>{}", seg("div", &["ctrlrow", "compact"], None, 2));
    let mut bx = x;
    let mut i = 0usize;
    if !enabled {
        let bw = super::control_set_ui::row_btn_w(w, 1, 12.0);
        super::control_set_ui::pill(p, &row, i, "set:sec:set-pin", "Set PIN", &["on"], bx, yy, bw, 48.0);
    } else {
        let bw = super::control_set_ui::row_btn_w(w, 3, 12.0);
        for (tag, label, extra) in [
            ("set:sec:change-pin", "Change PIN", &[][..]),
            ("set:sec:remove-pin", "Remove PIN", &["danger"][..]),
            ("set:sec:lock-now", "Lock now", &[][..]),
        ] {
            super::control_set_ui::pill(p, &row, i, tag, label, extra, bx, yy, bw, 48.0);
            bx += bw + 12.0;
            i += 1;
        }
    }
    yy += 48.0;
    let opts = options(d);
    if !enabled || opts.is_empty() {
        return yy - y;
    }
    // `actionGroup(…, "displaygroup displaycompact locktiming")`; `grid` is renamed to
    // `locktiming-body`. The group frame: 1 border + 12 padding around head + 8 + grid + 12 + 1.
    let gk = format!("{parent}>{}", seg("div", &["actiongroup", "displaygroup", "displaycompact", "locktiming"], None, 3));
    let x2 = x + 13.0;
    let w2 = w - 26.0;
    let head_title = "Lock timing";
    let head_detail = "How long an unlock session remains valid.";
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    let tw = super::control_disp_util::run_width(p, &head_title.to_uppercase(), &tst) * 0.948;
    let dw = w2 - tw - 12.0;
    let dl = wrap_text(p, head_detail, "Libre Franklin", 400, 13.0, dw * 0.973).len().max(1) as f64;
    let head_h = (17.0f64).max(17.0 * dl);
    let label_lh = LABEL_LH;
    let cur = d.get("timeout").and_then(|t| t.as_str()).unwrap_or("");
    let short: Vec<Value> = opts.iter().filter(|o| seconds(o).is_some_and(|s| s <= 300.0)).cloned().collect();
    let long: Vec<Value> = opts.iter().filter(|o| !short.contains(o)).cloned().collect();
    // FX83: `#ctrlsecurity .locktiming-grid-short{repeat(3,…)}` / `-long{repeat(4,…)}`
    // (`display-location.css:135-136`), re-declared to `repeat(2,…)` at <=1100 and `1fr` at <=760
    // (`:140-141`). MEASURED at 1024x600: both clusters report TWO 395 px tracks of a 798 px grid
    // (gap 8), i.e. exactly `(798 - 8) / 2`.
    let lock_cols = |base: usize| {
        use crate::scene_build::control_tier;
        if control_tier::narrow(p.vw()) {
            1
        } else if control_tier::compact(p.vw()) {
            2
        } else {
            base
        }
    };
    // FX96 item 6: ONE rhythm for both clusters — `repeat(4,minmax(0,1fr))` on each grid, so
    // `Short unlocks` (3 options) and `Longer unlocks` (4) share column edges and identical options
    // stop being 34 % wider in one cluster than the other (`-short` was 3 x 382.66, `-long`
    // 4 x 285). Seven options therefore lay out 4 + 3, and the <=1100 (2) / <=760 (1) tiers are the
    // rules the 1024 captures already prove.
    let mut clusters: Vec<(&str, usize, &str, &[Value])> = Vec::new();
    if !short.is_empty() {
        clusters.push(("Short unlocks", lock_cols(4), "short", &short));
    }
    if !long.is_empty() {
        clusters.push(("Longer unlocks", lock_cols(4), "long", &long));
    }
    // One option's `caction`, with the metrics the FROZEN CASCADE actually gives it: `#ctrl .ctrlpage
    // .cbtn.actionbtn` (`layout.css:186-192`, (1,3,0)) beats `#ctrlsecurity .locktiming-grid
    // .cbtn.actionbtn` (`display-location.css:138`, (0,3,0)) on padding AND on both font sizes, so
    // the buttons here are the SAME 16px/13px, 12px-padded action buttons the Display cards paint —
    // MEASURED on both captures: `.bt` glyph at +12 from the frame, `.bd` glyph at +41, a one-line
    // button 70 px (never the 64 the losing rule's `min-height` would give it).
    let act_of = |o: &Value| -> control_disp_ui::Act {
        let value = o.get("value").and_then(|v| v.as_str()).unwrap_or("");
        let (bt, bd) = choice_text(o, cur);
        control_disp_ui::Act::new(&format!("set:sec:timing:{value}"), &bt, &bd).on(value == cur)
    };
    // Heights: the `.locktiming-cluster` gap is 7 (label -> grid) and the `.locktiming-grid` gap 8;
    // the BODY is a `flex-direction:column;gap:12px` column, so the 12 px is paid between clusters,
    // never once per cluster.
    let mut grid_h = 0.0f64;
    for (ci, (_, cols, _, items)) in clusters.iter().enumerate() {
        if ci > 0 {
            grid_h += 12.0;
        }
        let tracks = fr_tracks(w2 - 8.0 * (*cols - 1) as f64, *cols);
        let rows = items.len().div_ceil(*cols).max(1);
        let mut hs = vec![64.0f64; rows];
        for (i, o) in items.iter().enumerate() {
            hs[i / cols] = hs[i / cols].max(control_disp_ui::act_h(p, &act_of(o), tracks[i % cols]));
        }
        grid_h += label_lh + 7.0 + hs.iter().sum::<f64>() + 8.0 * (rows - 1) as f64;
    }
    let body_h = grid_h;
    let h = 1.0 + 12.0 + head_h + 8.0 + body_h + 12.0 + 1.0;
    p.boxy([x, yy, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &gk);
    let hk = format!("{gk}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    p.run([x2, yy + 13.0, tw.max(1.0), 17.0], head_title, &tst, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    for (i, line) in wrap_text(p, head_detail, "Libre Franklin", 400, 13.0, dw * 0.973).iter().enumerate() {
        p.run([x2 + tw + 12.0, yy + 13.0 + i as f64 * 17.0, dw, 17.0], line,
            &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
    }
    let bk = format!("{gk}>{}", seg("div", &["locktiming-body"], None, 1));
    let mut cy = yy + 13.0 + head_h + 8.0;
    for (ci, (label, cols, kind, items)) in clusters.iter().enumerate() {
        let ck = format!("{bk}>{}", seg("section", &["locktiming-cluster"], None, ci));
        let lk = format!("{ck}>{}", seg("div", &["locktiming-label"], None, 0));
        let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
        lst.font.text_transform = "uppercase".into();
        p.run([x2, cy, w2, label_lh], label, &lst, &format!("{lk}~t0"));
        let gy = cy + label_lh + 7.0;
        let gk2 = format!("{ck}>{}", seg("div", &["locktiming-grid", &format!("locktiming-grid-{kind}")], None, 1));
        let tracks = fr_tracks(w2 - 8.0 * (*cols - 1) as f64, *cols);
        let rows = items.len().div_ceil(*cols).max(1);
        let mut hs = vec![64.0f64; rows];
        for (i, o) in items.iter().enumerate() {
            hs[i / cols] = hs[i / cols].max(control_disp_ui::act_h(p, &act_of(o), tracks[i % cols]));
        }
        let mut ry = gy;
        for (r, rh) in hs.iter().enumerate() {
            for (c, tw2) in tracks.iter().enumerate() {
                let i = r * cols + c;
                let Some(o) = items.get(i) else { continue };
                let bx = x2 + tracks[..c].iter().sum::<f64>() + 8.0 * c as f64;
                control_disp_ui::act_button(p, &gk2, i, &act_of(o), [bx, ry, *tw2, *rh]);
                let _ = armed;
            }
            ry += rh + 8.0;
        }
        cy = gy + hs.iter().sum::<f64>() + 8.0 * (rows - 1) as f64 + 12.0;
    }
    yy + h - y
}
