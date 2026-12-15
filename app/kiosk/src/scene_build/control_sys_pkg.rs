//! F22f — the System page's SYSTEM UPDATE card (`renderCtrlSystemUpdate`,
//! `control-system-actions.js:37-89`), and the shared POWER & updates action group
//! (`renderCtrlPowerActions`, `:122-136`).
//!
//! `#ctrlsystemupdate` is an ordinary block host, so its children follow document flow with their
//! own margins: `.maintnotice` (no margin), `.ctrlgrid.maintenancegrid.systemupdategrid`
//! (`gap:12`, `layout.css:129`), an optional `.ctrlstate.warn` and `.ctrlmini`
//! (`margin:8px 0 10px`), then `div.ctrlrow.actiongrid.systemupdateactions`.
use crate::data::system_api::SysUpdate;

use super::control::{font, fr_tracks, style, ControlSpec, Painter};
use super::control_sys_ui::{action_row, button, mini, notice, tile_grid, Btn};
use super::keys::seg;

/// `fmtBytes` at 0 shows `0 B`; the Log tile passes `st.logSize||0`.
fn last_run(st: &SysUpdate) -> String {
    if st.last != 0 { super::control_sys_update::fmt_dt(st.last * 1000) } else { "never".into() }
}

/// The card's body: `#ctrlsystemupdate` then (when open) the output console as the BODY's own second
/// child (`div#ctrlsystemupdatelogwrap[1]`).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, st: &SysUpdate, host: &str, bx: f64, bw: f64, body_box: (f64, f64), top: f64) -> f64 {
    let mut y = top;
    let mut idx = 0usize;
    let level = st.level();
    let title = if st.running { "System update running".to_string() } else if st.label.is_empty() { "System update".into() } else { st.label.clone() };
    let detail = if st.detail.is_empty() { "Runs apt-get update, then apt-get -y upgrade with installer-granted sudo permission.".to_string() } else { st.detail.clone() };
    y = notice(p, host, idx, level, &title, &detail, bx, bw, y);
    idx += 1;

    let state_label = if st.running { "Running".to_string() } else if st.label.is_empty() { "Never run".into() } else { st.label.clone() };
    let items: Vec<(String, String, &'static str)> = vec![
        ("State".into(), state_label, level),
        ("Last run".into(), last_run(st), if st.state == "failed" { "bad" } else { "unknown" }),
        ("Helper".into(), if st.script_present { "installed".into() } else { "missing".into() }, if st.script_present { "ok" } else { "bad" }),
        ("sudo".into(), if st.sudo_present { "installed".into() } else { "missing".into() }, if st.sudo_present { "ok" } else { "bad" }),
        ("apt-get".into(), if st.apt_get_present { "installed".into() } else { "missing".into() }, if st.apt_get_present { "ok" } else { "bad" }),
        ("Reboot".into(), if st.reboot_recommended { "recommended".into() } else { "not needed".into() }, if st.reboot_recommended { "warn" } else { "ok" }),
        ("Log".into(), if st.log_exists { crate::data::display_api::fmt_bytes(st.log_size as f64) } else { "none".into() }, if st.log_exists { "ok" } else { "unknown" }),
    ];
    // MEASURED (`controlsyspkg`): the card host's children sit 12 px apart — the notice is 65 and the
    // grid starts at +77 (470 -> 547). `#ctrlsystemupdate` carries no CSS gap, so the rhythm is
    // reproduced here and re-verified by the gate.
    y = tile_grid(p, host, idx, "maintenancegrid systemupdategrid", &items, bx, bw, y + 12.0);
    idx += 1;
    if !st.problems.is_empty() {
        y = super::control_disp_ui::state_card(p, host, idx, "warn", "Setup needed", &st.problems.join(" \u{b7} "), bx, bw, y);
        idx += 1;
    }
    let hint = if st.hint.is_empty() { "This updates the operating system packages only; dashboard app updates stay in Update / Restore / Backup." } else { st.hint.as_str() };
    y = mini(p, host, idx, "", hint, bx, bw, y + 12.0) + 12.0;
    idx += 1;

    let desc = if st.running { "A package update is already running." } else { "Run apt-get update, then apt-get -y upgrade." };
    // `confirmBtn(...)` then `classList.add("actionbtn")`, and `primary` when `st.ready`.
    let mut run_cls: Vec<&'static str> = vec!["danger", "actionbtn"];
    if st.ready && !st.running {
        run_cls.push("primary");
    }
    // `dashConfirmTap`'s armed state for THIS card's confirm buttons (`tap.js:224`, 5 s window).
    let armed = |t: &str| spec.system.is_some_and(|s| s.armed == Some(t));
    let mut run = Btn::new("sys:pkg-run", "Run system update", desc).classes(&run_cls);
    // `confirmBtn("Run system update", st.running?"Already running":"Tap again to run apt update
    // && apt upgrade", …)` (`control-system-actions.js:74`) — the armed label is the ONLY prompt
    // telling the owner a second press starts apt; without it the first press looks inert.
    if armed("sys:pkg-run") {
        run = run.armed_prompt(if st.running { "Already running" } else { "Tap again to run apt update && apt upgrade" }, "Tap once more to confirm.");
    }
    let mut acts = vec![run];
    acts.push(Btn::new("sys:pkg-log", "View system update log", "Show apt output from the latest package update."));
    acts.push(Btn::new("sys:pkg-refresh", "Refresh status", "Re-check update progress, log size, and reboot recommendation."));
    if st.reboot_recommended {
        // A bare `confirmBtn` — a TEXT button (`cbtn danger`), not an `.actionbtn`.
        let mut reboot = Btn::text("sys:pkg-reboot", "Reboot device").classes(&["danger"]);
        if armed("sys:pkg-reboot") {
            reboot = reboot.armed_prompt("Tap again to reboot", "");
        }
        acts.push(reboot);
    }
    y = action_row(p, host, idx, "systemupdateactions", &acts, bx, bw, y, 64.0);

    if let Some(log) = spec.system.and_then(|s| s.pkg_log) {
        y = super::control_sys_console::console(p, host, "ctrlsystemupdatelog", 1, "System update log", log, body_box.0, body_box.1, y + 14.0, spec.vp.1);
    }
    y - top
}

/// `#ctrlpoweractions` (`layout.css:239`) — one `.actiongroup.actiongroup-danger` holding the three
/// confirm-armed power actions as a `ctrl-grid-count-3` grid (`control-ui.js:196-203`,
/// `control-system-actions.js:126-135`, `layout.css:245-253`).
///
/// MEASURED (`controlsyspower`): the grid is the group's FIRST child (`div.actiongroup-grid
/// .ctrl-balanced-grid.ctrl-grid-count-3[0]`), the buttons are 380x70 (`padding:12` + one `.bd` line
/// + `--ctrl-action-min` 64 — the LATER `#ctrl .ctrlpage .cbtn.actionbtn{min-height:64}` at
/// `layout.css:188` out-ranks the danger-group's 76 at `:133`) and the group is `96` = 1+12+70+12+1.
pub(crate) fn power_body(p: &mut Painter, armed: Option<&str>, host: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{host}>{}", seg("div", &["actiongroup", "actiongroup-danger"], None, 0));
    let x2 = bx + 1.0 + 12.0;
    let w2 = bw - 2.0 - 24.0;
    let tracks = fr_tracks(w2 - 24.0, 3);
    // `confirmAction(label, desc, armedLabel, …)` (`control-system-actions.js:127-133`): the armed
    // label is the middle argument, so the first press must relabel the button.
    let specs: [(&str, &str, &str, &str); 3] = [
        ("sys:power-update", "System update", "Install available operating-system packages.", "Tap again to run"),
        ("sys:power-reboot", "Reboot device", "Restart this device safely.", "Tap again to reboot"),
        ("sys:power-off", "Shut down", "Power off safely. Use power to start again.", "Tap again to shut down"),
    ];
    let acts: Vec<Btn> = specs
        .iter()
        .map(|(tag, bt, bd, armed_bt)| {
            let b = Btn::new(tag, bt, bd).classes(&["danger", "actionbtn", "requiresconfirm"]);
            if armed == Some(*tag) {
                b.armed_prompt(armed_bt, "Tap once more to confirm.")
            } else {
                b
            }
        })
        .collect();
    let mut row_h = 64.0f64;
    for (i, a) in acts.iter().enumerate() {
        row_h = row_h.max(super::control_sys_ui::btn_h(p, a, tracks[i], 64.0));
    }
    let h = 1.0 + 12.0 + row_h + 12.0 + 1.0;
    p.boxy([bx, top, bw, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid", "ctrl-balanced-grid", "ctrl-grid-count-3"], None, 0));
    for (i, a) in acts.iter().enumerate() {
        let gx = x2 + tracks[..i].iter().sum::<f64>() + 12.0 * i as f64;
        button(p, &gk, i, a, [gx, top + 13.0, tracks[i], row_h]);
    }
    top + h
}
