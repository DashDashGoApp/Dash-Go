//! F22f — the System page's DIAGNOSTICS card (`renderCtrlDiagnostics`,
//! `control-calendars-logs.js:124-163`, plus `renderDoctorSummaryCard`,
//! `control-status-health.js:95-109`).
//!
//! `#ctrldiag` is a 12 px flex column (`control/consistency.css` flexifier for the card hosts, the
//! same shape as `#ctrlhealth{display:flex;flex-direction:column;gap:12px}`,
//! `control-status-maintenance.css:41`), so the `.ctrlmini` note (`margin:8px 0 10px`), the
//! `.doctorcard` (`margin:10px 0`) and `div.ctrlcardrow.ctrlcardrow-doctor` stack with a 12 px gap
//! ADDED to their own margins. MEASURED (`controlsysdiag`): note glyph 820, doctor card 870, the
//! action row 1036 (card bottom 1014 + its 10 px margin + the 12 px gap).
//!
//! The doctor card's own chain, pinned from the same capture: label glyph +14, state glyph +31,
//! meta glyph +63, issues top +90, each issue row 17 px with a 6 px gap, borders 2 and padding 13.
use crate::data::control_api::DoctorModel;

use super::control::{font, lh_explicit, style, ControlSpec, Painter};
use super::control_overview::wrap_text;
use super::control_sys_ui::{group, mini, Btn};
use super::keys::seg;

/// `doctorStateLevel` (`control-status-health.js:81-86`).
fn level(exists: bool, fails: i64) -> &'static str {
    if !exists {
        return "unknown";
    }
    if fails > 0 {
        return "bad";
    }
    "ok"
}

/// `doctorStatusDetail` (`:87-94`).
fn meta(d: &DoctorModel) -> String {
    if !d.exists {
        return "not checked yet".into();
    }
    let mut bits: Vec<String> = Vec::new();
    if d.fix_count != 0 {
        bits.push(format!("{} fixed", d.fix_count));
    }
    bits.push(format!("{} fail", d.fail_count));
    bits.push(format!("{} warn", d.warn_count));
    bits.join(" \u{b7} ")
}

fn glyph(p: &mut Painter, size: f64, weight: u32) -> f64 {
    let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight, size as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// `div.doctorcard.<level>` — head (label/state + right stamp), meta, then the issue rows.
fn doctor_card(p: &mut Painter, parent: &str, idx: usize, d: Option<&DoctorModel>, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let empty = DoctorModel::default();
    let d = d.unwrap_or(&empty);
    let lvl = level(d.exists && d.fail_count == 0, d.fail_count);
    let key = format!("{parent}>{}", seg("div", &["doctorcard", lvl], None, idx));
    let issue_lh = lh_explicit(13.0, 1.35);
    let iw = w - 30.0 - 11.0;
    let mut rows: Vec<(String, &'static str, Vec<String>)> = Vec::new();
    let mut issues_h = 0.0;
    for (section, message, lv) in d.issues.iter().take(5) {
        let text = format!("{}: {message}", if section.is_empty() { "Check" } else { section.as_str() });
        let lines = wrap_text(p, &text, "Libre Franklin", 400, 13.0, iw);
        issues_h += lines.len().max(1) as f64 * issue_lh;
        rows.push((text, if lv == "fail" { "bad" } else { "warn" }, lines));
    }
    if !rows.is_empty() {
        issues_h += 6.0 * (rows.len() - 1) as f64;
    }
    // MEASURED chain: label +14, state +31, meta +63, issues +90 (`controlsysdiag`).
    // MEASURED: the issues' top is +90 from the card's border-box top, then the rows, then the
    // 13 px padding and the 1 px border (`controlsysdiag`: 144 = 90 + 40 + 14).
    let h = if rows.is_empty() { 63.0 + 16.0 + 14.0 } else { 90.0 + issues_h + 14.0 };
    // `.doctorcard` is a themed card (`theme-weather.css:29`): `--ctrl-fill` inside the
    // `--ctrl-line-soft` ring; the capture's `.doctorcard.ok` records exactly that pair.
    let (bc, bg) = match lvl {
        "bad" => (tok.state_bad_border.as_str(), tok.state_bad_bg.as_str()),
        "warn" => (tok.state_warn_border.as_str(), tok.state_warn_bg.as_str()),
        _ => (tok.line_soft.as_str(), tok.fill.as_str()),
    };
    p.boxy([x, y, w, h], &style(bg, "", 1.0, bc, 14.0, "", tok.fg.as_str(), font("Libre Franklin", 20.0, "800", 0.0)), &key);
    let hk = format!("{key}>{}", seg("div", &["doctorhead"], None, 0));
    let blk = format!("{hk}>{}", seg("div", &[], None, 0));
    let lk = format!("{blk}>{}", seg("div", &["doctorlabel"], None, 0));
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
    lst.font.text_transform = "uppercase".into();
    let lgh = glyph(p, 12.0, 700);
    p.run([x + 16.0, y + 14.0, w - 200.0, lgh], "Full health check", &lst, &format!("{lk}~t0"));
    let sk = format!("{blk}>{}", seg("div", &["doctorstate"], None, 1));
    let label = if d.label.is_empty() { "Not checked yet" } else { d.label.as_str() };
    let sgh = glyph(p, 20.0, 800);
    p.run([x + 16.0, y + 31.0, w - 200.0, sgh], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 20.0, "800", 0.0)), &format!("{sk}~t0"));
    let tk = format!("{hk}>{}", seg("div", &["doctorstamp"], None, 1));
    let stamp = match d.checked_at.filter(|t| *t > 0) {
        Some(t) => super::control_sys_update::fmt_dt(t),
        None => "Not run yet".into(),
    };
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0));
    let sw = super::control_disp_util::run_width(p, &stamp, &tst) * 0.9722;
    tst.font.text_align = "right".into();
    let cgh = glyph(p, 12.0, 500);
    p.run([x + w - 16.0 - sw, y + 14.0, sw, cgh], &stamp, &tst, &format!("{tk}~t0"));
    let mk = format!("{key}>{}", seg("div", &["doctormeta"], None, 1));
    let mgh = glyph(p, 13.0, 500);
    p.run([x + 16.0, y + 63.0, w - 32.0, mgh], &meta(d), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &format!("{mk}~t0"));
    if !rows.is_empty() {
        let ik = format!("{key}>{}", seg("div", &["doctorissues"], None, 2));
        let mut iy = y + 90.0;
        for (i, (_text, cls, lines)) in rows.iter().enumerate() {
            let rk = format!("{ik}>{}", seg("div", &["doctorissue", cls], None, i));
            let bh = lines.len().max(1) as f64 * issue_lh;
            let color = if *cls == "bad" { "#ff8a8a" } else { "#ffd58a" };
            // `.doctorissue{border-left:3px solid}` makes the element itself a painted box.
            let mut ist = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
            ist.border_width = [0.0, 0.0, 0.0, 3.0];
            ist.border_style = ["none".into(), "none".into(), "none".into(), "solid".into()];
            ist.border_color = [tok.line.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string(), color.to_string()];
            p.boxy([x + 16.0, iy, w - 32.0, bh], &ist, &rk);
            for (li, line) in lines.iter().enumerate() {
                p.run([x + 27.0, iy + li as f64 * issue_lh, iw, issue_lh], line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{rk}~t0"));
            }
            iy += bh + 6.0;
        }
    }
    y + h
}

/// `#ctrldiag` (`control-calendars-logs.js:126-162`).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, host: &str, bx: f64, bw: f64, top: f64) -> f64 {
    // The flex column's gap is 12; the note's own margins are `8px 0 10px`.
    let note_bottom = mini(p, host, 0, "", "Doctor results are saved into the diagnostics bundle with cache status, settings, and recent logs.", bx, bw, top);
    // `.doctorcard{margin:10px 0}` → 10 + the 12 px gap before it.
    let card_top = note_bottom + 12.0 + 10.0;
    let card_bottom = doctor_card(p, host, 1, spec.doctor, bx, bw, card_top);
    let row_top = card_bottom + 10.0 + 12.0;
    let row_key = format!("{host}>{}", seg("div", &["ctrlcardrow", "ctrlcardrow-doctor"], None, 2));
    let two = spec.vp.0 >= 1280.0;
    let (w1, w2, gx2) = if two { ((bw - 12.0) / 2.0, (bw - 12.0) / 2.0, bx + (bw - 12.0) / 2.0 + 12.0) } else { (bw, bw, bx) };
    // `confirmAction` then `classList.remove("danger","requiresconfirm")` + `add("doctor-safe-repair")`;
    // its armed label is `Tap again to apply` (`control-calendars-logs.js:139`).
    let mut repair_btn = Btn::new("sys:diag-repair", "Run safe repairs", "Back up invalid settings, then apply only safe reversible repairs.").classes(&["actionbtn", "doctor-safe-repair"]);
    if spec.system.is_some_and(|s| s.armed == Some("sys:diag-repair")) {
        repair_btn = repair_btn.armed_prompt("Tap again to apply", "Tap once more to confirm.");
    }
    let repair = [
        Btn::new("sys:diag-check", "Run health check", "Inspect the dashboard now."),
        Btn::new("sys:diag-plan", "Review repair plan", "Explain possible repairs without changing anything."),
        repair_btn,
    ];
    let support = [
        Btn::new("sys:diag-memory", "Memory snapshot", "Show memory and process state."),
        Btn::new("sys:diag-export", "Export diagnostics", "Create a private support bundle for SSH collection."),
    ];
    // MEASURED stretch: at >=1280 both groups resolve to 252 and their single grid row to 201.
    // MEASURED: at >=1280 both groups resolve to 252 px (the taller column's stretch pass).
    let stretch = if two { Some(252.0) } else { None };
    // `layout.css:216-226` (LAST in the bundle) re-declares every `.actiongroup-grid` to
    // `auto-fit,minmax(min(100%,220px),1fr)`, which out-specifies the repair group's
    // `repeat(3,…)` (`information-architecture.css:27`): MEASURED, the grid resolves to TWO columns
    // (captions at 391 and 678.5, i.e. 275.5 px tracks), row 1 is 86 tall (a two-line `.bd`) and the
    // second row's caption sits at y=1201 (button top 1189 = 1091 + 86 + 12).
    let h1 = group(p, &row_key, 0, "doctor-actiongroup-repair", "Inspect & repair", "Run a check, review its repair plan, or apply only safe reversible repairs.", &repair, bx, w1, row_top, 2, 76.0, stretch, Some(86.0), 0.0);
    let h2 = group(p, &row_key, 1, "doctor-actiongroup-support", "Diagnostics bundle", "Collect local evidence only when it is useful.", &support, gx2, w2, row_top, 2, 76.0, stretch, None, 0.0);
    let mut bottom = if two { h1.max(h2) } else { h1 + 12.0 + h2 };
    if let Some(log) = spec.system.and_then(|s| s.mem_log) {
        bottom = super::control_sys_console::console(p, host, "ctrlmemory", 3, "Memory snapshot", log, bx, bw, bottom + 14.0, spec.vp.1) - 4.0;
    }
    bottom - top
}
