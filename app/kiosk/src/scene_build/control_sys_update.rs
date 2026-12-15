//! F22f — the System page's UPDATE / RESTORE / BACKUP card (`ctrlBuildUpdateCard`,
//! `control-updates.js:212-281`, plus `ctrlBuildBackupRestoreSection`, `control-backups.js:54-92`).
//!
//! `#ctrlupdate{display:flex;flex-direction:column;gap:12px}` (`control-status-maintenance.css:29`),
//! so its children are the metric grid, the (hidden) progress detail, the action row, the backup
//! sub-card and the catalogue note, 12 px apart.
//!
//! The backup disclosure is CLOSED by default and, exactly like every other `details` in 1.5.26, its
//! body is still LAID OUT (WebKit lays the content out and the card's `overflow:hidden` clips it —
//! the same rule `control_overview::more_card` reproduces for `details.ctrlstatus-more`). Measured on
//! `controlsyslog`: `details.ctrlbackupcard[0]` is 50 px tall while its `div.backupcardbody` sits at
//! +59 and its two 72 px rows run from y=826.38 — so the rows are painted, clipped and hit-INERT.
use crate::data::system_api::{self, UpdateModel};

use super::control::{font, lh_explicit, style, ControlSpec, Painter};
use super::control_overview::wrap_text;
use super::control_sys_ui::{action_row, mini, subhead, tile_grid, Btn};
use super::keys::seg;

fn dash(s: &str) -> String {
    if s.is_empty() { "\u{2014}".into() } else { s.to_string() }
}

/// `fmtDateTime(ms)` (`control-status-health.js:61-65`): `FMT.popDay` + `FMT.time` at the kiosk's
/// 24-hour clock, i.e. `Mon, Nov 25 08:23`.
pub(crate) fn fmt_dt(ms: i64) -> String {
    const DOW: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let z = crate::time::tz::Zone::load_default();
    let l = z.local(ms);
    let dow = crate::time::civil::weekday_of_epoch_day(crate::time::civil::days_from_civil(l.year, l.month as i64, l.day as i64)) as usize;
    format!("{}, {} {} {:02}:{:02}", DOW[dow], MON[l.month as usize - 1], l.day, l.hour, l.min)
}

/// `updateJobPresentation` (`control-updates.js:82-86`).
fn job_label(m: &UpdateModel) -> (String, &'static str) {
    let st = m.progress.state.as_str();
    let label = if !m.progress.label.is_empty() {
        m.progress.label.clone()
    } else if !st.is_empty() {
        st.to_string()
    } else {
        "never".into()
    };
    (label, system_api::update_state_class(st))
}

/// `ctrlUpdateDetailText` (`:126-132`).
fn detail_text(m: &UpdateModel) -> String {
    let mut bits: Vec<String> = Vec::new();
    if !m.progress.detail.is_empty() {
        bits.push(m.progress.detail.clone());
    }
    if !m.progress.source.is_empty() {
        let src = if m.progress.source == "ssh" { "SSH / terminal" } else { m.progress.source.as_str() };
        bits.push(format!("source: {src}"));
    }
    if !m.progress.backup.is_empty() {
        bits.push(format!("backup: {}", m.progress.backup));
    }
    bits.join(" \u{b7} ")
}

/// The TRACK tile's painted rect: `tile_grid`'s own column count, tracks and row heights recomputed
/// for `items[2]` (`Track`) so the gesture's hit target IS the tile the paint produced.
fn track_tile(p: &mut Painter, items: &[(String, String, &'static str)], x: f64, w: f64, y: f64) -> Option<super::Rect> {
    let i = 2usize;
    if items.len() <= i {
        return None;
    }
    let cols = (((w + 12.0) / 232.0).floor() as usize).clamp(1, items.len());
    let tracks = super::control::fr_tracks(w - 12.0 * (cols - 1) as f64, cols);
    let rows = items.len().div_ceil(cols).max(1);
    let mut hs = vec![0.0f64; rows];
    for (k, it) in items.iter().enumerate() {
        hs[k / cols] = hs[k / cols].max(super::control_sys_ui::tile_h(p, &it.0, &it.1, tracks[k % cols]));
    }
    let ty = y + hs[..i / cols].iter().sum::<f64>() + 12.0 * (i / cols) as f64;
    let tx = x + tracks[..i % cols].iter().sum::<f64>() + 12.0 * (i % cols) as f64;
    Some([tx, ty, tracks[i % cols], hs[i / cols]])
}

/// The card's body: `#ctrlupdate`'s flex column, then (when open) the output console as the BODY's
/// own second child (`div#ctrlupdatelogwrap[1]`, `ctrlShowOutputConsole`).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, body_key: &str, bx: f64, bw: f64, body_box: (f64, f64), top: f64) -> f64 {
    let Some(m) = spec.system.and_then(|s| s.update) else { return 0.0 };
    let root = format!("{body_key}>{}", seg("div", &[], Some("ctrlupdate"), 0));
    let mut y = top;
    let mut idx = 0usize;

    let (cat_label, cat_state) = system_api::catalog_label(&m.av);
    let (act_label, act_state) = system_api::action_label(&m.pre, m.progress.active);
    let (job_label, job_state) = job_label(m);
    let track = if !m.av.track.is_empty() { m.av.track.clone() } else if !m.log_track.is_empty() { m.log_track.clone() } else { "\u{2014}".into() };
    let checked = match m.av.fetched_at {
        Some(t) => (fmt_dt(t * 1000), "quiet"),
        None => ("not yet".to_string(), "unknown"),
    };
    let items: Vec<(String, String, &'static str)> = vec![
        ("Installed".into(), dash(&m.installed), "quiet"),
        ("Update check".into(), cat_label, cat_state),
        ("Track".into(), track, if m.av.ok { "quiet" } else { "unknown" }),
        ("Update action".into(), act_label, act_state),
        ("Job".into(), job_label, job_state),
        ("Last check".into(), checked.0, checked.1),
    ];
    let grid_top = y;
    y = tile_grid(p, &root, idx, "updategrid", &items, bx, bw, y) + 12.0;
    // F22k: `ctrlUpdateBindTrackToggle(tile,wrap)` binds the SIX-tap gesture to the TRACK TILE
    // (`control-updates.js:57-60`) — the grid's third item — not to the card. The hit is the box
    // `tile_grid` painted (same tracks/row heights), and `Painter::hit` drops it while the card is
    // closed/inert, exactly as a `data-lazy` body that never opened has no listeners.
    if let Some(t) = track_tile(p, &items, bx, bw, grid_top) {
        p.hit(t, "sys:track");
    }
    idx += 1;

    // `div.ctrlmini.update-detail` — created hidden (`control-updates.js:228-230`) and shown only
    // when it has text. It stays the SECOND child either way, so the index is reserved here.
    let detail = detail_text(m);
    if !detail.is_empty() {
        y = update_detail(p, &root, idx, &detail, bx, bw, y) + 12.0;
    }
    idx += 1;
    if !m.pre.problems.is_empty() {
        let suffix = if m.av.ok { " Catalog checks remain available." } else { "" };
        let text = format!("Update installation setup: {}{suffix}", m.pre.problems.join(" \u{b7} "));
        y = update_detail(p, &root, idx, &text, bx, bw, y) + 12.0;
        idx += 1;
    }

    // `div.ctrlrow.actiongrid`: Check for updates, the Update dashboard action, View update log.
    let can_start = m.pre.can_start;
    let no_update = m.av.ok && !m.av.update_available;
    let desc = if can_start {
        format!("Create a verified safety backup, install {}, then restart the dashboard.", if m.av.available_version.is_empty() { "the newer release".into() } else { m.av.available_version.clone() })
    } else if no_update {
        if m.av.no_downgrade {
            "The installed Dash-Go version is newer than this selected release. Downgrades are blocked.".to_string()
        } else {
            "No newer release is available. Checking for updates remains available; no backup, download, restart, or kiosk recycle will start.".to_string()
        }
    } else {
        "The selected GitHub Release can still be checked. Update installation stays disabled until the setup issue above is corrected.".to_string()
    };
    // `confirmBtn("Update dashboard", …)` then `classList.add("actionbtn")` → `cbtn danger actionbtn`,
    // and the armed label (`control-updates.js:248`) is what tells the owner a second press starts it.
    let mut run = Btn::new("sys:update-run", "Update dashboard", &desc).classes(&["danger", "actionbtn"]);
    if spec.system.is_some_and(|s| s.armed == Some("sys:update-run")) {
        let label = if can_start {
            "Tap again to start the dedicated updater"
        } else if no_update {
            "No update needed"
        } else {
            "Update setup needed"
        };
        run = run.armed_prompt(label, "Tap once more to confirm.");
    }
    let acts = [
        Btn::new("sys:update-check", "Check for updates", "Fetch the selected track catalog now. This does not install anything."),
        run,
        Btn::new("sys:update-log", "View update log", "Show updater evidence. Job state above is authoritative."),
    ];
    y = action_row(p, &root, idx, "", &acts, bx, bw, y, 64.0) + 12.0;
    idx += 1;

    y = backups(p, &root, idx, m, spec.system.and_then(|s| s.armed), bx, bw, y) + 12.0;
    idx += 1;
    let block = y - 201.0; // the backup block's top (the measured rhythm above is anchored to it)
    y = mini(p, &root, idx, "", "Catalog checks are read-only. Updates run in a dedicated system service; the release is staged and verified before commit, and a verified backup is required before each update.", bx, bw, block + 201.0);

    // `ctrlShowOutputConsole("ctrlupdatelog", …)` — the wrap is the card BODY's 2nd child, `margin
    // :14px 0 4px` (`console-shell-tabs.css:3-13`).
    if let Some(log) = spec.system.and_then(|s| s.update_log) {
        y = super::control_sys_console::console(p, body_key, "ctrlupdatelog", 1, "Update log", log, body_box.0, body_box.1, block + 251.0, spec.vp.1);
    }
    y - top
}

/// `div.ctrlmini.update-detail{margin:8px 0 10px}` + `border-left:3px solid` + `padding-left:10px`.
fn update_detail(p: &mut Painter, parent: &str, idx: usize, text: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["ctrlmini", "update-detail"], None, idx));
    let lh = lh_explicit(14.0, 1.35);
    p.boxy([x, y + 8.0, 3.0, lh], &style("rgba(255, 255, 255, 0.12)", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{key}::before"));
    let tw = w - 13.0;
    let mut ly = y + 8.0;
    for line in wrap_text(p, text, "Libre Franklin", 400, 14.0, tw) {
        p.run([x + 13.0, ly, tw, lh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{key}~t0"));
        ly += lh;
    }
    ly + 10.0
}

/// `div.ctrlbackuprestore` (`control-status-maintenance.css:178-184`, `control-backups.js:54-92`):
/// a 10 px flex column whose first child's own `margin-top:2px` starts the subhead 2 px in.
fn backups(p: &mut Painter, parent: &str, idx: usize, m: &UpdateModel, armed: Option<&str>, bx: f64, bw: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["ctrlbackuprestore"], None, idx));
    let mut ci = 0usize;
    // MEASURED rhythm of `div.ctrlbackuprestore[3]` (`controlsysupdate`, block top 628.38):
    // subhead glyph +5, summary glyph +31, actions top +59, disclosure top +139, note glyph +209.
    let _ = subhead(p, &key, ci, "Backup & Restore", bx, bw, y + 2.0);
    ci += 1;
    // `.backupsummary{margin:0}` — the shared `.ctrlmini` margins are cancelled for this row.
    let slh = lh_explicit(14.0, 1.35);
    let sk = format!("{key}>{}", seg("div", &["ctrlmini", "backupsummary"], None, ci));
    let mut cy = y + 31.0;
    for line in wrap_text(p, &m.summary(), "Libre Franklin", 400, 14.0, bw) {
        p.run([bx, cy, bw, slh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{sk}~t0"));
        cy += slh;
    }
    ci += 1;
    cy = y + 59.0;
    let mut acts = vec![Btn::new("sys:backup-create", "Create backup", "Save current settings and calendar links locally.").classes(&["actionbtn", "backupcreatebtn"])];
    if m.prune_available {
        let mut prune = Btn::new("sys:backup-prune", "Clean old backups", &format!("Keep the newest {}; remove older local archives.", m.keep)).classes(&["danger", "actionbtn", "backupprunebtn"]);
        // `confirmBtn("Clean old backups","Confirm cleanup",…)` (`control-backups.js:74`).
        if armed == Some("sys:backup-prune") {
            prune = prune.armed_prompt("Confirm cleanup", "Tap once more to confirm.");
        }
        acts.push(prune);
    }
    let _ = action_row(p, &key, ci, "backuprestoreactions", &acts, bx, bw, cy, 64.0);
    // The disclosure is its parent's FIRST `details` child (`details.ctrlbackupcard[0]`).
    backup_card(p, &key, 0, m, bx, bw, y + 139.0)
}

/// `details.ctrlbackupcard` (`control-status-maintenance.css:134-151`): the 50 px summary frame, then
/// its body LAID OUT below it, clipped to the frame and hit-inert while the disclosure is closed.
fn backup_card(p: &mut Painter, parent: &str, idx: usize, m: &UpdateModel, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("details", &["ctrlbackupcard"], None, idx));
    // MEASURED: `padding:13px 15px` + a 22 px line box + the 2 px border = 50.
    let sum_h = 50.0;
    let total = if m.total_size > 0 { format!(" \u{b7} {}", crate::data::display_api::fmt_bytes(m.total_size as f64)) } else { String::new() };
    p.boxy([x, y, w, sum_h], &style("rgba(255, 255, 255, 0.035)", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0)), &key);
    // `renderBackupRows` writes the summary as `<summary><span>Local backups</span>
    // <span class="backupcount">N · size</span></summary>` (`control-status-health.js:229`).
    let sk = format!("{key}>{}", seg("summary", &[], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "800", 0.0));
    tst.font.text_transform = "uppercase".into();
    let tgh = glyph(p, 13.0, 800);
    let title_k = format!("{sk}>{}", seg("span", &[], None, 0));
    p.run([x + 16.0, y + 17.0, w - 110.0, tgh], "Local backups", &tst, &format!("{title_k}~t0"));
    let ck = format!("{sk}>{}", seg("span", &["backupcount"], None, 1));
    let cgh = glyph(p, 12.0, 500);
    let cst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0));
    let count = format!("{}{total}", m.count);
    // MEASURED (`controlsysupdate`): the count's first glyph is at x=1441.02, i.e. a 12 px mono run
    // of 79.2 px pinned against the summary's 15 px padding + the `summary:after` disclosure glyph.
    let cw = super::control_disp_util::run_width(p, &count, &cst) * 1.10;
    p.run([x + w - 36.0 - cw, y + 17.0, cw, cgh], &count, &cst, &format!("{ck}~t0"));
    p.hit([x, y, w, sum_h], "sys:backups");
    // A closed `details` lays its body out; the frame's `overflow:hidden` clips it and it is inert.
    p.b.push_clip([x, y, w, sum_h]);
    let was = p.inert;
    p.inert = true;
    let body_key = format!("{key}>{}", seg("div", &["backupcardbody"], None, 0));
    let bx = x + 1.0 + 10.0;
    let bw = w - 2.0 - 20.0;
    let mut by = y + sum_h + 9.0;
    if m.backups.is_empty() {
        by = super::control_disp_ui::state_card(p, &body_key, 0, "empty", "No local backups yet", "Create a backup before major changes. Updates and restores will also create safety backups automatically.", bx, bw, by) + 8.0;
    } else {
        let lk = format!("{body_key}>{}", seg("div", &["backuplist"], None, 0));
        for (i, b) in m.backups.iter().enumerate() {
            backup_row(p, &lk, i, b, bx, bw, by);
            by += 72.0 + 8.0;
        }
        by -= 8.0; // the list's trailing 8 px gap is not part of its box
        // `div.ctrlmini` — `margin:8px 0 10px`, no left inset: MEASURED glyphs at (376, 994.38)
        // = the list's bottom 978.38 + the body's 8 px gap + the mini's own 8 px margin.
        let mk = format!("{body_key}>{}", seg("div", &["ctrlmini"], None, 1));
        let lh = lh_explicit(14.0, 1.35);
        let text = format!("Scroll this card to review backups. Retention keeps the newest {} backups by default.", m.keep);
        let mut my = by + 16.0; // +8 body gap +8 the mini's own margin-top
        for line in wrap_text(p, &text, "Libre Franklin", 400, 14.0, bw) {
            p.run([bx, my, bw, lh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{mk}~t0"));
            my += lh;
        }
    }
    p.inert = was;
    p.b.pop_clip();
    y + sum_h
}

fn glyph(p: &mut Painter, size: f64, weight: u32) -> f64 {
    let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// One `div.backupitem` (`control-status-maintenance.css:143-150`): a `minmax(0,1fr) auto` grid with
/// the title/reason/meta column and the two confirm buttons (`backupbtn restore|delete`).
fn backup_row(p: &mut Painter, parent: &str, idx: usize, b: &system_api::Backup, x: f64, w: f64, y: f64) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["backupitem"], None, idx));
    // `#ctrl :is(…,.backupitem,…){border-radius:var(--ctrl-radius-md)}` (`layout.css:175-177`, 14)
    // out-specifies `.backupitem{border-radius:12px}` (`control-status-maintenance.css:143`).
    p.boxy([x, y, w, 72.0], &style("rgba(255, 255, 255, 0.035)", "", 1.0, "rgba(255, 255, 255, 0.08)", 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "800", 0.0)), &key);
    // The action column is intrinsic: `padding:8px 11px` + the 13px label, gap 8, 10 px inset.
    let l14 = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    let rw = super::control_sys_ui::hinted(p, "Restore", "Libre Franklin", 400, 13.0, 0.0) + 24.0;
    let dw = super::control_sys_ui::hinted(p, "Delete", "Libre Franklin", 400, 13.0, 0.0) + 24.0;
    // FX96 item 5: the pair shares one width (`flex:1 1 0` in the row's auto column), so the
    // destructive button stops being 8 px narrower than its sibling (73.0 / 64.7 before).
    let (rw, dw) = (rw.max(dw), rw.max(dw));
    let ax = x + w - 11.0 - dw;
    let rx = ax - 8.0 - rw;
    let main_w = rx - 12.0 - (x + 13.0);
    let mk = format!("{key}>{}", seg("div", &["backupmain"], None, 0));
    let kind = match b.kind.as_str() {
        "pre-update" => "Pre-update".to_string(),
        "pre-restore" => "Pre-restore".to_string(),
        "manual" => "Manual".to_string(),
        other if other.is_empty() => "Backup".into(),
        other => other.replace('-', " "),
    };
    let meta = format!("{} \u{b7} {} \u{b7} {} \u{b7} {}", kind, if b.version.is_empty() { "\u{2014}" } else { b.version.as_str() }, fmt_dt(b.created_ms), crate::data::display_api::fmt_bytes(b.size));
    let tk = format!("{mk}>{}", seg("div", &["backuptitle"], None, 0));
    let t_gh = glyph(p, 14.0, 800);
    p.run([x + 13.0, y + 10.0, main_w, t_gh], &b.name, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "800", 0.0)), &format!("{tk}~t0"));
    let rk = format!("{mk}>{}", seg("div", &["backupreason"], None, 1));
    let r_gh = glyph(p, 12.0, 400);
    p.run([x + 13.0, y + 29.0, main_w, r_gh], &b.reason, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{rk}~t0"));
    let ek = format!("{mk}>{}", seg("div", &["backupmeta"], None, 2));
    let e_gh = glyph(p, 11.0, 500);
    p.run([x + 13.0, y + 47.0, main_w, e_gh], &meta, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 11.0, "500", 0.0)), &format!("{ek}~t0"));
    let ak = format!("{key}>{}", seg("div", &["backupactions"], None, 1));
    let mut ay = y + 12.0;
    for (i, (cls, label, tag)) in [("restore", "Restore", "sys:backup-restore"), ("delete", "Delete", "sys:backup-delete")].iter().enumerate() {
        let bw = if *cls == "restore" { rw } else { dw };
        let bx = if *cls == "restore" { rx } else { ax };
        if i == 0 {
            ay = y + 12.0;
        }
        let bk = format!("{ak}>{}", seg("button", &["cbtn", "danger", "backupbtn", cls], None, i));
        p.boxy([bx, ay, bw, 48.0], &style("rgba(96, 84, 74, 0.18)", "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &bk);
        let lgh = glyph(p, 13.0, 400);
        p.centred(bx, bw, ay + (48.0 - lgh) / 2.0, label, &l14, &format!("{bk}~t0"), lgh);
        p.hit([bx, ay, bw, 48.0], &format!("{tag}:{}", b.name));
    }
}
