//! F22c — the Overview's CARD BODIES moved verbatim out of `control_overview.rs` for the 400-line
//! guard: the health card (`.doctorcard.compact` + its two-button action group) and the Quick actions
//! group. Every CSS citation lives with the code.
use crate::data::control_api::DoctorModel;

/// `renderCtrlHealthOverview`'s own `d.issues.slice(0,4)` (`control-status-health.js:148`).
pub(crate) const OVERVIEW_ISSUES: usize = 4;

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;
use super::Rect;

/// `.doctorcard.compact` (`renderCtrlHealthOverview`).
fn doctor_card(p: &mut Painter, parent: &str, d: &DoctorModel, stamp: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    // MEASURED: `.doctorlabel` (12px/700) sits on a 13 px line box — its glyph run starts at the card's
    // content top (506) and `.doctorstate.small` starts 16 px lower with its own 2 px margin.
    let label_lh = 13.0;
    let state_lh = lh_explicit(18.0, 1.12);
    // MEASURED: `.doctormeta` (mono 13px, `control-status-maintenance.css:86`) occupies a 19 px line
    // box — its glyph run starts 549 (state bottom 541 + `margin-top:8px`) and `.doctorpolicy` starts
    // at 573 with its own 5 px margin, so 19 is the used line height, not the face's tight normal.
    let meta_lh = 19.0;
    let policy_lh = lh_explicit(12.0, 1.3);
    let issue_lh = lh_explicit(13.0, 1.35);
    let head_h = label_lh + 2.0 + state_lh;
    // `d.issues.slice(0,4)` — the Overview health card's own slice (`control-status-health.js:148`);
    // the System Diagnostics card slices 5 (`:103`) off the same model.
    let shown = d.issues.iter().take(OVERVIEW_ISSUES).count();
    let issues_h = if shown == 0 { 0.0 } else { 10.0 + shown as f64 * issue_lh + (shown - 1) as f64 * 6.0 };
    let h = 2.0 + 26.0 + head_h + 8.0 + meta_lh + 5.0 + policy_lh + issues_h;
    let top = y + 10.0; // `.doctorcard{margin:10px 0}`
    let key = format!("{parent}>{}", seg("div", &["doctorcard", "compact"], None, 0));
    // `theme-weather.css:26-37` paints `.doctorcard{background:var(--ctrl-fill)}` (`--panel`), not
    // the page-local `.04` (the capture records `.024`).
    p.boxy([x, top, w, h], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &key);
    let x2 = x + 1.0 + 15.0;
    let w2 = w - 2.0 - 30.0;
    let head_key = format!("{key}>{}", seg("div", &["doctorhead"], None, 0));
    let copy_key = format!("{head_key}>{}", seg("div", &[], None, 0));
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
    lst.font.text_transform = "uppercase".into();
    let lk = format!("{copy_key}>{}", seg("div", &["doctorlabel"], None, 0));
    p.run([x2, top + 14.0, w2 * 0.65, label_lh], "Health check", &lst, &format!("{lk}~t0"));
    let label = if d.exists { "Last health check" } else { "Health check has not been run" };
    let stk = format!("{copy_key}>{}", seg("div", &["doctorstate", "small"], None, 1));
    p.run([x2, top + 14.0 + label_lh + 2.0, w2 * 0.65, state_lh], label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "800", 0.0)), &format!("{stk}~t0"));
    let stamp_key = format!("{head_key}>{}", seg("div", &["doctorstamp"], None, 1));
    let slh = lh_normal(p.rp, "DM Mono", 500, 12.0, 0.0);
    let sm = p.rp.measure_cached(stamp, "DM Mono", 500, 12.0, 0.0);
    let sw = sm.caret.last().copied().unwrap_or(0.0) as f64;
    // `.doctorstamp{text-align:right}` in the flex head: the run ends at the card's right edge.
    p.run([x2 + w2 - sw, top + 14.0, sw.max(1.0), slh], stamp, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("DM Mono", 12.0, "500", 0.0)), &format!("{stamp_key}~t0"));
    let meta_y = top + 14.0 + head_h + 8.0;
    let mk = format!("{key}>{}", seg("div", &["doctormeta"], None, 1));
    p.run([x2, meta_y, w2, meta_lh], &d.meta(), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("DM Mono", 13.0, "500", 0.0)), &format!("{mk}~t0"));
    let pol_y = meta_y + meta_lh + 5.0;
    let pk = format!("{key}>{}", seg("div", &["doctorpolicy"], None, 2));
    p.run([x2, pol_y, w2, policy_lh], "Runs only when requested to keep low-memory kiosks responsive.", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &format!("{pk}~t0"));
    if shown > 0 {
        let list_key = format!("{key}>{}", seg("div", &["doctorissues"], None, 3));
        let mut iy = pol_y + policy_lh + 10.0;
        for (i, (section, message, level)) in d.issues.iter().take(OVERVIEW_ISSUES).enumerate() {
            let cls = if level == "fail" { "bad" } else { "warn" };
            let ik = format!("{list_key}>{}", seg("div", &["doctorissue", cls], None, i));
            // `.doctorissue{border-left:3px solid var(--line);padding-left:8px}` — the 3 px is on the
            // LEFT edge (the capture's `bw [0,0,0,3]`); the tone is the level's own colour.
            let mut ist = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
            ist.border_width = [0.0, 0.0, 0.0, 3.0];
            ist.border_style = ["none".into(), "none".into(), "none".into(), "solid".into()];
            ist.border_color = [tok.line.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string(), if level == "fail" { "rgb(255, 138, 138)" } else { "rgb(255, 213, 138)" }.to_string()];
            p.boxy([x2, iy, w2, issue_lh], &ist, &ik);
            let text = format!("{}: {}", if section.is_empty() { "Check" } else { section.as_str() }, message);
            p.run([x2 + 11.0, iy, w2 - 11.0, issue_lh], &text, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{ik}~t0"));
            iy += issue_lh + 6.0;
        }
    }
    top + h + 10.0
}

/// The health action group (`actionGroup("Health actions", …)`, two 76 px buttons).
fn health_actions(p: &mut Painter, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "doctor-overview-actions"], None, 1));
    let title_lh = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let detail_lh = lh_explicit(13.0, 1.32);
    let btn_h = 76.0; // `--ctrl-action-min-lg` for the health actions (`layout.css:137-139`)
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    // The flex item is sized by the TRANSFORMED label: `text-transform:uppercase` widens it
    // (`control-overlay.css:97` on `.ctrlsec>summary`; `.actiongroup-title` is uppercase too,
    // `layout.css:186-189`).
    let tm = p.rp.measure_cached("HEALTH ACTIONS", "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let tw = tm.caret.last().copied().unwrap_or(0.0) as f64;
    // `.actiongroup-head{display:flex;gap:12px}` — the detail sits on the same row, right of the title.
    let dx = x + 13.0 + tw + 12.0;
    let dw = w - 26.0 - tw - 12.0;
    let detail = "Run a check here, then use Diagnostics for repair details and support tools.";
    let head_h = title_lh.max(detail_lh * wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw).len() as f64);
    let h = 2.0 + 24.0 + head_h + 8.0 + btn_h;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    p.run([x + 13.0, y + 13.0, tw.max(1.0), title_lh], "Health actions", &tst, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    let mut ly = y + 13.0;
    for line in wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw) {
        p.run([dx, ly, dw, detail_lh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        ly += detail_lh;
    }
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let gx = x + 13.0;
    let gw = w - 26.0;
    let gy = y + 13.0 + head_h + 8.0;
    // `repeat(auto-fit,minmax(min(100%,220px),1fr))` + `max-width:var(--ctrl-action-button-max);justify-self:center`
    // (`layout.css:222-236`): two 576 px tracks, each button capped at 420 and centred.
    let track = (gw - 12.0) / 2.0;
    let bw = track.min(420.0);
    action_button(p, &gk, 0, "act:doctor", "Run health check", "Inspect the dashboard now.", [gx + (track - bw) / 2.0, gy, bw, btn_h]);
    action_button(p, &gk, 1, "act:diagnostics", "Open Diagnostics", "Review plans, safe repairs, memory, and export tools.", [gx + track + 12.0 + (track - bw) / 2.0, gy, bw, btn_h]);
    y + h
}

/// The Health check card's body: the doctor card, the 12 px flex gap, the action group. Returns the
/// body's content height (the card frame adds its 98 + 29 px around it).
pub(crate) fn health_body(p: &mut Painter, parent: &str, doc: Option<&DoctorModel>, stamp: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let mut gy = top;
    if let Some(d) = doc {
        // `#ctrlhealth{display:flex;flex-direction:column;gap:12px}`, and the card adds its own
        // 10 px bottom margin, so the action group starts 22 px below the card.
        gy = doctor_card(p, parent, d, stamp, bx, bw, gy) + 12.0;
    }
    health_actions(p, parent, bx, bw, gy) - top
}

/// The Quick actions group: six tracks, five buttons, items 4/5 at columns 2/4.
fn quick_actions(p: &mut Painter, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>div.ctrlsecbody[0]>{}>{}", seg("div", &["ctrlrow", "actiongrid"], Some("ctrlactions"), 0), seg("div", &["actiongroup", "actiongroup-common"], None, 0));
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid", "ctrl-balanced-grid", "ctrl-grid-count-5"], None, 0));
    let gx = x + 13.0;
    let gw = w - 26.0;
    let gy = y + 13.0;
    let actions: [(&str, &str, &str); 5] = [
        ("act:sync", "Sync calendars", "Fetch every configured calendar now."),
        ("act:visibility", "Calendar visibility", "Show or hide calendars quickly. Sync access and provider settings stay unchanged."),
        ("act:refresh", "Refresh data", "Refresh calendar, weather, and alert data."),
        ("act:restart", "Restart browser", "Restart the kiosk browser without rebooting."),
        ("act:screenoff", "Screen off", "Blank the display now; touch wakes it."),
    ];
    let colw = (gw - 5.0 * 12.0) / 6.0;
    let bw = 2.0 * colw + 12.0;
    let bt_lh = lh_explicit(16.0, 1.15);
    let bd_lh = lh_explicit(13.0, 1.3);
    let mut btn_h: f64 = 64.0;
    for (_, _, bd) in actions.iter() {
        let n = wrap_text(p, bd, "Libre Franklin", 400, 13.0, bw - 26.0).len() as f64;
        btn_h = btn_h.max(12.0 + bt_lh + 4.0 + n * bd_lh + 12.0);
    }
    // FX108: the balanced grid is TWO rows — items 1-3 (cols 0/2/4) on row 1, items 4-5 (cols
    // 1/3) on row 2. `layout.css:249-252`'s explicit `grid-column:2 / span 2` + `4 / span 2`
    // push children 4-5 onto the second row; the port laid every button at `gy`, so row 2
    // overlapped row 1 button-for-button.
    let h = 2.0 + 24.0 + btn_h * 2.0 + 12.0;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &key);
    for (i, (tag, bt, bd)) in actions.iter().enumerate() {
        let col = match i {
            3 => 1,
            4 => 3,
            n => n * 2,
        };
        let bx = gx + col as f64 * (colw + 12.0);
        let by = if i >= 3 { gy + btn_h + 12.0 } else { gy };
        action_button(p, &gk, i, tag, bt, bd, [bx, by, bw, btn_h]);
    }
    y + h
}

/// One `.cbtn.actionbtn`: `.bt` then `.bd`, left-aligned, `padding:12px 13px`.
fn action_button(p: &mut Painter, parent: &str, idx: usize, tag: &str, bt: &str, bd: &str, r: Rect) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("button", &["cbtn", "actionbtn"], None, idx));
    p.boxy(r, &style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &key);
    let bt_lh = lh_explicit(16.0, 1.15);
    let bd_lh = lh_explicit(13.0, 1.3);
    let bt_key = format!("{key}>{}", seg("span", &["bt"], None, 0));
    p.run([r[0] + 13.0, r[1] + 12.0, r[2] - 26.0, bt_lh], bt, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bt_key}~t0"));
    let bd_key = format!("{key}>{}", seg("span", &["bd"], None, 1));
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    let mut ly = r[1] + 12.0 + bt_lh + 4.0;
    for line in wrap_text(p, bd, "Libre Franklin", 400, 13.0, r[2] - 26.0) {
        p.run([r[0] + 13.0, ly, r[2] - 26.0, bd_lh], &line, &dst, &format!("{bd_key}~t0"));
        ly += bd_lh;
    }
    p.hit(r, tag);
}

/// The Quick actions group's body height (the group is the whole body).
pub(crate) fn quick_body(p: &mut Painter, parent: &str, bx: f64, bw: f64, top: f64) -> f64 {
    quick_actions(p, parent, bx, bw, top) - top
}
