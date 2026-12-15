//! F22f — the System page's TERMINAL ACCESS and RECENT ACTIONS cards.
//!
//! * `#ctrlterminal{display:flex;flex-direction:column;gap:12px}` (`control-status-maintenance.css:96`)
//!   with `.terminaltop` (padding 13/15, radius 14, `terminallabel` mono 12/`.12em` uppercase,
//!   `terminalstate` 22px/800/1.08 + 2, `terminalstamp` mono 12 right — `:97-104`), the
//!   `.ctrlgrid.terminalgrid` of six tiles, `.terminalproblems` rows (`:108-109`), the hint and the
//!   repair hint (`ctrl-mini repairhint`), then `div.ctrlrow.actiongrid.terminalactions`
//!   (`renderTerminalStatusCard`/`renderCtrlTerminal`, `control-terminal-profile.js:71-116`).
//! * `#ctrlhistory{display:flex;flex-direction:column;gap:10px}` (`:116`) holdings
//!   `div.actionhistory{gap:8px}` (`:117`) of `div.actionitem.<cls>` rows (`:118-131`) and the
//!   `div.ctrlrow.compact.historyactions` row (`renderCtrlActionHistory`, `control-cache.js:25-49`).
use crate::data::system_api::{Action, Terminal};

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_sys_ui::{action_row, mini, tile_grid, Btn};
use super::control_overview::wrap_text;
use super::keys::seg;

fn glyph_of(p: &mut Painter, size: f64, weight: u32) -> f64 {
    let m = p.rp.measure_cached("Hxg", "DM Mono", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// `doctorStateLevel` over `st.state` (`control-status-health.js:81-86`).
fn level(state: &str) -> &'static str {
    match state {
        "action" => "bad",
        "check" => "warn",
        "healthy" => "ok",
        _ => "unknown",
    }
}

/// `terminalStatusText` (`control-terminal-profile.js:54-60`).
fn status_text(st: &Terminal) -> String {
    if !st.enabled {
        return "Disabled by SSH administrator".into();
    }
    if st.ready && st.shortcut_ready {
        return "Ready \u{2014} button and Ctrl+Alt+T".into();
    }
    if st.ready {
        return "Button ready \u{2014} shortcut needs setup".into();
    }
    if st.label.is_empty() { "Setup needed".into() } else { st.label.clone() }
}

/// `.terminaltop.<level>` — a flex row of the label/state block and the right-aligned stamp.
fn top_card(p: &mut Painter, parent: &str, idx: usize, st: &Terminal, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let lvl = level(&st.state);
    let key = format!("{parent}>{}", seg("div", &["terminaltop", lvl], None, idx));
    let label_lh = lh_normal(p.rp, "DM Mono", 500, 12.0, 0.12 * 12.0);
    let state_lh = lh_explicit(22.0, 1.08);
    let h = 2.0 + 26.0 + label_lh + 2.0 + state_lh;
    // `#ctrl .terminaltop` is in the `consistency.css:77-88` card group, which re-sets
    // `border-color:var(--ctrl-line-soft)` (1-1-0) OVER `.terminaltop.ok{border-color:rgba(…)}`
    // (0-1-1) — the capture's border is `rgb(48, 50, 57)` on every level. The per-level BACKGROUND
    // survives (the group does not touch it).
    let (_, bg) = match lvl {
        "ok" => ("rgba(127, 214, 168, 0.34)", "rgba(127, 214, 168, 0.08)"),
        "warn" => ("rgba(255, 213, 138, 0.36)", "rgba(255, 213, 138, 0.075)"),
        "bad" => ("rgba(255, 138, 138, 0.38)", "rgba(255, 138, 138, 0.075)"),
        _ => (tok.line_soft.as_str(), "rgba(255, 255, 255, 0.04)"),
    };
    p.boxy([x, y, w, h], &style(bg, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 22.0, "800", 0.0)), &key);
    let blk = format!("{key}>{}", seg("div", &[], None, 0));
    let lk = format!("{blk}>{}", seg("div", &["terminallabel"], None, 0));
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.12 * 12.0));
    lst.font.text_transform = "uppercase".into();
    p.run([x + 16.0, y + 14.0, w - 180.0, label_lh], "Terminal access", &lst, &format!("{lk}~t0"));
    let sk = format!("{blk}>{}", seg("div", &["terminalstate"], None, 1));
    p.run([x + 16.0, y + 14.0 + label_lh + 2.0, w - 180.0, state_lh], &status_text(st), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 22.0, "800", 0.0)), &format!("{sk}~t0"));
    let tk = format!("{key}>{}", seg("div", &["terminalstamp"], None, 1));
    let stamp = if st.pin_enabled { "PIN protected" } else { "No PIN required" };
    let mut sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0));
    let sw = super::control_disp_util::run_width(p, stamp, &sst) * 0.9722;
    sst.font.text_align = "right".into();
    // `.terminaltop{align-items:center}` — the stamp is VERTICALLY CENTRED on the 71 px card.
    let sgh = glyph_of(p, 12.0, 500);
    p.run([x + w - 16.0 - sw, y + (h - sgh) / 2.0, sw, sgh], stamp, &sst, &format!("{tk}~t0"));
    y + h
}

/// `#ctrlterminal` (`control-terminal-profile.js:104-115`).
pub(crate) fn terminal_body(p: &mut Painter, st: &Terminal, host: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let mut y = top;
    let mut idx = 0usize;
    y = top_card(p, host, idx, st, bx, bw, y) + 12.0;
    idx += 1;
    let items: Vec<(String, String, &'static str)> = vec![
        ("Open button".into(), if st.ready { "Ready".into() } else { "Unavailable".into() }, if st.ready { "ok" } else { "bad" }),
        ("Ctrl+Alt+T".into(), if st.shortcut_ready { "Running".into() } else if st.xbindkeys { "Not running".into() } else { "Needs xbindkeys".into() }, if st.shortcut_ready { "ok" } else { "warn" }),
        ("xterm".into(), if st.xterm { "Installed".into() } else { "Missing".into() }, if st.xterm { "ok" } else { "bad" }),
        ("xbindkeys".into(), if st.xbindkeys { "Installed".into() } else { "Missing".into() }, if st.xbindkeys { "ok" } else { "warn" }),
        ("Display".into(), if st.display_available { "Available".into() } else { "No X display".into() }, if st.display_available { "ok" } else { "bad" }),
        ("Dashboard browser".into(), if st.browser_running { "Running".into() } else { "Not running".into() }, if st.browser_running { "ok" } else { "warn" }),
    ];
    y = tile_grid(p, host, idx, "terminalgrid", &items, bx, bw, y) + 12.0;
    idx += 1;
    if !st.problems.is_empty() {
        let pk = format!("{host}>{}", seg("div", &["terminalproblems"], None, idx));
        let lh = lh_explicit(13.0, 1.35);
        let mut py = y;
        for (i, prob) in st.problems.iter().take(5).enumerate() {
            let rk = format!("{pk}>{}", seg("div", &["terminalproblem"], None, i));
            let lines = wrap_text(p, prob, "Libre Franklin", 400, 13.0, bw - 11.0);
            p.boxy([bx, py, 3.0, lh * lines.len().max(1) as f64], &style("#ffd58a", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{rk}::before"));
            let mut ly = py;
            for line in &lines {
                p.run([bx + 11.0, ly, bw - 11.0, lh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{rk}~t0"));
                ly += lh;
            }
            py = ly + 6.0;
        }
        y = py - 6.0 + 12.0;
        idx += 1;
    }
    let hint = if st.hint.is_empty() { "Type exit or close the terminal to return to the fullscreen dashboard." } else { st.hint.as_str() };
    y = mini(p, host, idx, "", hint, bx, bw, y) + 12.0;
    idx += 1;
    if !st.xterm || !st.xbindkeys {
        let r = if st.repair_hint.is_empty() { "sudo apt-get install -y xterm xbindkeys" } else { st.repair_hint.as_str() };
        y = mini(p, host, idx, "repairhint", &format!("Repair hint: {r}"), bx, bw, y) + 12.0;
        idx += 1;
    }
    // `caction(..., st.ready ? "primary" : "", …)` → `cbtn actionbtn primary`.
    let open_cls: Vec<&'static str> = if st.ready { vec!["actionbtn", "primary"] } else { vec!["actionbtn"] };
    let acts = [
        Btn::new("sys:term-open", "Open terminal", "Open a local maintenance shell over the dashboard.").classes(&open_cls),
        Btn::new("sys:term-refresh", "Refresh terminal status", "Re-check xterm, xbindkeys, display, and shortcut readiness."),
    ];
    action_row(p, host, idx, "terminalactions", &acts, bx, bw, y, 64.0) - top
}

/// `actionStateClass` / `actionLabel` (`control-cache.js:10-24`).
fn state_class(state: &str) -> &'static str {
    match state {
        "success" => "ok",
        "failed" | "error" => "bad",
        "running" | "check" | "rolledback" => "warn",
        _ => "unknown",
    }
}

fn action_label(state: &str) -> &'static str {
    match state {
        "success" => "Done",
        "failed" | "error" => "Failed",
        "rolledback" => "Rolled back",
        "running" => "In progress",
        "check" => "Check soon",
        "unknown" => "Outcome unknown",
        _ => "Logged",
    }
}

/// One `div.actionitem.<cls>` row.
fn action_row_item(p: &mut Painter, parent: &str, idx: usize, a: &Action, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let cls = state_class(&a.state);
    let key = format!("{parent}>{}", seg("div", &["actionitem", cls], None, idx));
    let title_lh = lh_explicit(15.0, 1.2);
    let detail_lh = lh_explicit(13.0, 1.32);
    let title = if !a.label.is_empty() { a.label.clone() } else if !a.kind.is_empty() { a.kind.clone() } else { "Action".into() };
    // Meta column: the badge (mono 11 + 3/8 padding + 1 border) over the stamp (mono 12), gap 4.
    // MEASURED (`controlsyshist`): the badge box is 22 px (glyph +4 from its top) and the meta
    // column is `22 + 4 + 16 = 42`, which is what makes a one-line row 64 = 11 + 42 + 11.
    let badge_lh = 13.0;
    let badge_h = 22.0;
    let stamp_lh = 16.0;
    let meta_h = badge_h + 4.0 + stamp_lh;
    let when = match a.at {
        Some(t) => super::control_sys_update::fmt_dt(t * 1000),
        None => "unknown time".into(),
    };
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 11.0, "500", 0.0));
    lst.font.text_transform = "uppercase".into();
    let badge_w = super::control_sys_ui::hinted(p, action_label(&a.state), "DM Mono", 500, 11.0, 0.0) + 16.0 + 2.0;
    // A right-aligned 12 px mono run: WebKit's pen is 0.9722 of the shaped width (`doctorstamp`).
    let stamp_w = super::control_disp_util::run_width(p, &when, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0))) * 0.9722;
    let meta_w = badge_w.max(stamp_w);
    let main_w = w - 24.0 - 12.0 - meta_w;
    let dl = if a.detail.is_empty() { 0 } else { wrap_text(p, &a.detail, "Libre Franklin", 400, 13.0, main_w).len().max(1) };
    let main_h = title_lh + if dl > 0 { 2.0 + dl as f64 * detail_lh } else { 0.0 };
    let h = (11.0 + main_h.max(meta_h) + 11.0).max(64.0);
    // `.actionitem` is in the `consistency.css:77-88` card group: `border-color:var(--ctrl-line-soft)`
    // (1-1-0) wins over `.actionitem.ok/.warn/.bad`'s tinted borders, and the group's
    // `--ctrl-radius-md` (14) replaces this page's 12. Only the per-state FILL survives.
    let (_, bg) = match cls {
        "ok" => ("rgba(127, 214, 168, 0.24)", "rgba(255, 255, 255, 0.04)"),
        "warn" => ("rgba(255, 213, 138, 0.30)", "rgba(255, 213, 138, 0.05)"),
        "bad" => ("rgba(255, 138, 138, 0.34)", "rgba(255, 138, 138, 0.055)"),
        _ => (tok.line_soft.as_str(), "rgba(255, 255, 255, 0.04)"),
    };
    p.boxy([x, y, w, h], &style(bg, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &key);
    let mk = format!("{key}>{}", seg("div", &["actionmain"], None, 0));
    let tk = format!("{mk}>{}", seg("div", &["actiontitle"], None, 0));
    p.run([x + 13.0, y + 11.0, main_w, title_lh], &title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &format!("{tk}~t0"));
    if dl > 0 {
        let dk = format!("{mk}>{}", seg("div", &["actiondetail"], None, 1));
        for (i, line) in wrap_text(p, &a.detail, "Libre Franklin", 400, 13.0, main_w).iter().enumerate() {
            p.run([x + 13.0, y + 11.0 + title_lh + 2.0 + i as f64 * detail_lh, main_w, detail_lh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        }
    }
    let ek = format!("{key}>{}", seg("div", &["actionmeta"], None, 1));
    let mx = x + w - 13.0 - meta_w;
    let bk = format!("{ek}>{}", seg("span", &["actionbadge", cls], None, 0));
    // `.actionbadge{border-radius:999px;border:1px solid rgba(255,255,255,.12)}` and the per-tone
    // `.ok/.warn/.bad{border-color;color}` overrides (`control-status-maintenance.css:126-129`):
    // the badge is NOT a card, so no `#ctrl` group rule touches it and the tones survive.
    let (badge_bc, badge_ink) = match cls {
        "ok" => ("rgba(127, 214, 168, 0.38)", "rgb(158, 227, 185)"),
        "warn" => ("rgba(255, 213, 138, 0.42)", "rgb(255, 213, 138)"),
        "bad" => ("rgba(255, 138, 138, 0.42)", "rgb(255, 170, 170)"),
        _ => ("rgba(255, 255, 255, 0.12)", tok.fg.as_str()),
    };
    p.boxy([mx + meta_w - badge_w, y + 11.0, badge_w, badge_h], &style("transparent", "", 1.0, badge_bc, 999.0, "", tok.fg.as_str(), font("DM Mono", 11.0, "500", 0.0)), &bk);
    // `.actionbadge{padding:3px 8px;border:1px}` → the label's box is inset 9 px and its GLYPH sits
    // 4 px below the badge's top (`controlsyshist`: 713 - 709).
    // `padding:3px 8px` + `border:1px` → the label starts 9 px in (left-aligned, not centred).
    p.run([mx + meta_w - badge_w + 9.0, y + 11.0 + 4.0, badge_w - 18.0, badge_lh], action_label(&a.state), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", badge_ink, font("DM Mono", 11.0, "500", 0.0)), &format!("{bk}~t0"));
    let wk = format!("{ek}>{}", seg("span", &[], None, 1));
    let mut wst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0));
    wst.font.text_align = "right".into();
    p.run([mx + meta_w - stamp_w, y + 11.0 + badge_h + 4.0, stamp_w, stamp_lh], &when, &wst, &format!("{wk}~t0"));
    y + h
}

/// `#ctrlhistory` (`control-cache.js:32-48`).
pub(crate) fn history_body(p: &mut Painter, entries: &[Action], host: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let mut y = top;
    let mut idx = 0usize;
    if entries.is_empty() {
        y = super::control_disp_ui::state_card(p, host, idx, "empty", "No recent actions yet", "Updates, backups, restores, health checks, terminal opens, and similar maintenance actions will appear here.", bx, bw, y) + 10.0;
        idx += 1;
    } else {
        let lk = format!("{host}>{}", seg("div", &["actionhistory"], None, idx));
        let list_top = y;
        let mut ly = y;
        for (i, a) in entries.iter().take(12).enumerate() {
            ly = action_row_item(p, &lk, i, a, bx, bw, ly) + 8.0;
        }
        // `.actionhistory` is itself emitted as a box by the reference (its rows cover it; the fill
        // comes from the lite tier's `contain:layout paint` box), so the same rect is painted here.
        p.boxy([bx, list_top, bw, (ly - 8.0 - list_top).max(0.0)], &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &lk);
        y = ly - 8.0 + 10.0 + 2.0; // `#ctrlhistory`'s 10 px gap + `.historyactions{margin-top:2px}`
        idx += 1;
    }
    // `div.ctrlrow.compact.historyactions` — one plain `cbtn` (`Refresh history`).
    let rk = format!("{host}>{}", seg("div", &["ctrlrow", "compact", "historyactions"], None, idx));
    let ck = format!("{rk}>{}", seg("button", &["cbtn"], None, 0));
    let label = "Refresh history";
    // `#ctrl .ctrlrow.compact .cbtn:not(.actionbtn){min-height:48px;padding:7px 12px;
    // font-size:15px;font-weight:800}` (`consistency.css:117-123`) over `#ctrl .cbtn{min-height:48}`.
    let lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0));
    let tw = super::control_sys_ui::hinted(p, label, "Libre Franklin", 800, 15.0, 0.0);
    let bwid = tw + 26.0;
    let bh = 48.0;
    p.boxy([bx, y, bwid, bh], &style("rgba(255, 255, 255, 0.07)", "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &ck);
    let lgh = {
        let m = p.rp.measure_cached("Hxg", "Libre Franklin", 800, 15.0, 0.0);
        (m.ascent + m.descent) as f64
    };
    p.centred(bx + 13.0, bwid - 26.0, y + (bh - lgh) / 2.0, label, &lst, &format!("{ck}~t0"), lgh);
    p.hit([bx, y, bwid, bh], "sys:history-refresh");
    y + bh - top
}
