//! F22e — Display card 6, **Screen controls & sleep schedule** (`data-lazy="screen"`,
//! `#ctrlscreensettings`).
//!
//! `renderCtrlScreenSettings` (`control-navigation.js:49-77`) builds ONE `div.ctrlcardrow
//! .ctrlcardrow-screen` holding two `actionGroup`s of three `caction`s each:
//! * `Screen controls` — `Turn screen off` / `Wake screen` / `Night dim: on|off` (the last one
//!   carries `.on` and `data-setting-key="nightDim"`, `aria-pressed`);
//! * `Sleep schedule` — `Schedule: on|off` / `Off HH:MM` / `On HH:MM`, whose time buttons open the
//!   inline editor (`showInlineTimeEditor`, `:64-76`): `div.inline-time-editor` with the copy line,
//!   the `HH:MM` field (the live OSK), `Save` and `Cancel` (`display-profile.css:23`).
//!
//! At `min-width:1280px` the row is `repeat(2,minmax(0,1fr)); align-items:stretch` with each group a
//! column flex whose grid is `flex:1 1 auto` (`information-architecture.css:8-12`), so the SHORTER
//! group's grid rows STRETCH to the taller one's height — the capture's 70/86 px pair beside a
//! 78/78 px pair, both grids 168 px tall. Below 1280 the two groups stack.
use super::control::{font, lh_normal, style, ControlSpec, Painter};
use super::control_disp_ui::{act_button, act_h, tracks, Act, GAP, PAD};
use super::keys::seg;

/// The card body.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, parent: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let row = format!("{parent}>{}", seg("div", &["ctrlcardrow", "ctrlcardrow-screen"], None, 0));
    let two = spec.vp.0 >= 1280.0;
    let colw = if two { (bw - GAP) / 2.0 } else { bw };
    let night = match spec.settings.as_ref().and_then(|s| s.raw.get("nightDimEnabled")) {
        Some(serde_json::Value::Bool(b)) => *b,
        None => true, // `!== false` (`:54`)
        _ => true,
    };
    let sleep = spec
        .settings
        .as_ref()
        .and_then(|s| s.raw.get("displaySleepEnabled"))
        .map(|v| matches!(v, serde_json::Value::Bool(true)) || v.is_string() || v.is_number())
        .unwrap_or(false);
    let off = time_of(spec, "displaySleepOff", "22:30");
    let on = time_of(spec, "displaySleepOn", "06:00");
    let power = vec![
        Act::new("scr:off", "Turn screen off", "Touch wakes it."),
        Act::new("scr:on", "Wake screen", "Force DPMS on."),
        Act::new("scr:night", if night { "Night dim: on" } else { "Night dim: off" }, "Dim dashboard background after sunset.").on(night),
    ];
    let off_bt = format!("Off {off}");
    let on_bt = format!("On {on}");
    let sched = vec![
        Act::new("scr:sched", if sleep { "Schedule: on" } else { "Schedule: off" }, "Use the times below.").on(sleep),
        Act::new("scr:off-time", &off_bt, "Set bedtime."),
        Act::new("scr:on-time", &on_bt, "Set wake time."),
    ];
    let g0 = plan(p, &power, colw - 2.0 - 2.0 * PAD);
    let g1 = plan(p, &sched, colw - 2.0 - 2.0 * PAD);
    let head2 = |p: &mut Painter, title: &str, detail: &str| {
        let tlh = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
        let tm = p.rp.measure_cached(&title.to_uppercase(), "Libre Franklin", 850, 14.0, 0.07 * 14.0);
        let tw = tm.caret.last().copied().unwrap_or(0.0) as f64;
        let dw = (colw - 2.0 - 2.0 * PAD) - tw - GAP;
        let n = super::control_overview::wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw * super::control_disp_ui::ADV).len().max(1);
        (tlh.max(17.0 * n as f64), tw, dw)
    };
    let (h0, _, _) = head2(p, "Screen controls", "Blanking only affects the display; the dashboard keeps running.");
    let (h1, _, _) = head2(p, "Sleep schedule", "Automatically turn the display off and back on at set times.");
    let nat = |head: f64, g: &Plan| 13.0 + head + 8.0 + g.natural + 13.0;
    // `align-items:stretch`: next to each other both groups take the taller NATURAL height.
    let hbox = nat(h0, &g0).max(nat(h1, &g1));
    let g0_box = if two { hbox } else { nat(h0, &g0) };
    let g1_box = if two { hbox } else { nat(h1, &g1) };
    let mut y = top;
    draw_group(p, &row, 0, "grid-3-screen", "Screen controls", "Blanking only affects the display; the dashboard keeps running.", &power, &g0, bx, colw, y, g0_box, h0);
    let mut bottom = y + g0_box;
    if two {
        draw_group(p, &row, 1, "grid-3-screen", "Sleep schedule", "Automatically turn the display off and back on at set times.", &sched, &g1, bx + colw + GAP, colw, y, g1_box, h1);
    } else {
        y += g0_box + GAP;
        draw_group(p, &row, 1, "grid-3-screen", "Sleep schedule", "Automatically turn the display off and back on at set times.", &sched, &g1, bx, colw, y, g1_box, h1);
        bottom = y + g1_box;
    }
    bottom - top
}

fn time_of(spec: &ControlSpec, key: &str, fallback: &str) -> String {
    match spec.settings.as_ref().and_then(|s| s.raw.get(key)).and_then(|v| v.as_str()) {
        Some(t) if !t.is_empty() => t.to_string(),
        _ => fallback.to_string(),
    }
}

/// One group's grid plan: the auto-fit tracks and each row's natural height.
struct Plan {
    tracks: Vec<f64>,
    row_h: Vec<f64>,
    natural: f64,
}

fn plan(p: &mut Painter, acts: &[Act], w: f64) -> Plan {
    let tr = tracks(w, acts.len(), p.vw());
    let rows = acts.len().div_ceil(tr.len()).max(1);
    let mut row_h = vec![64.0f64; rows];
    for (i, a) in acts.iter().enumerate() {
        let ci = i % tr.len();
        row_h[i / tr.len()] = row_h[i / tr.len()].max(act_h(p, a, tr[ci]));
    }
    let natural = row_h.iter().sum::<f64>() + GAP * (rows - 1) as f64;
    Plan { tracks: tr, row_h, natural }
}

#[allow(clippy::too_many_arguments)]
fn draw_group(p: &mut Painter, parent: &str, idx: usize, cls: &str, title: &str, detail: &str, acts: &[Act], g: &Plan, x: f64, w: f64, y: f64, hbox: f64, head_h: f64) {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "displaygroup", cls], None, idx));
    // `.displaygroup` keeps `--ctrl-fill` (`theme-weather.css:24-31`); every capture's
    // `.actiongroup.displaygroup` box records it, not layout.css's loud `.actiongroup` fill.
    p.boxy([x, y, w, hbox], &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let x2 = x + 1.0 + PAD;
    let w2 = w - 2.0 - 2.0 * PAD;
    let title_lh = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    let tm = p.rp.measure_cached(&title.to_uppercase(), "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let tw = tm.caret.last().copied().unwrap_or(0.0) as f64;
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    p.run([x2, y + 13.0, tw.max(1.0), title_lh], title, &tst, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    let dw = w2 - tw - GAP;
    let mut ly = y + 13.0;
    for line in super::control_overview::wrap_text(p, detail, "Libre Franklin", 400, 13.0, dw * super::control_disp_ui::ADV) {
        p.run([x2 + tw + GAP, ly, dw, 17.0], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
        ly += 17.0;
    }
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let gy = y + 13.0 + head_h + 8.0;
    // `flex:1 1 auto` on the grid: the free space of the stretched group is split equally over the
    // auto rows, so a shorter group's rows grow (the capture's 78/78 beside 70/86).
    let avail = (hbox - (13.0 + head_h + 8.0 + 13.0)).max(g.natural);
    let rows = g.row_h.len();
    // `align-content:stretch` splits the FREE space equally over the auto rows: a group whose rows
    // already fill the stretched height (the screen-controls pair, 70 + 12 + 86) keeps them, and a
    // shorter one (the schedule's 70 + 70) grows both to 78 (the capture's own numbers).
    let per = (avail - g.natural) / rows as f64;
    let mut ry = gy;
    for (ri, rh) in g.row_h.iter().enumerate() {
        let use_h = *rh + per.max(0.0);
        for (ci, tw) in g.tracks.iter().enumerate() {
            let i = ri * g.tracks.len() + ci;
            let Some(a) = acts.get(i) else { continue };
            let bw = tw.min(super::control_disp_ui::BTN_MAX);
            let bx = x2 + g.tracks[..ci].iter().sum::<f64>() + GAP * ci as f64 + (tw - bw) / 2.0;
            act_button(p, &gk, i, a, [bx, ry, bw, use_h]);
        }
        ry += use_h + GAP;
    }
}
