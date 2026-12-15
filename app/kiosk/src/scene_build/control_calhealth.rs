//! F22g-e — the Calendars page's **Calendar source health** card (`#ctrlcalhealth`),
//! `renderCtrlCalendarHealthPanel` + `renderCtrlCalendarHealth` (`control-calendars-logs.js:39-100`).
//!
//! Structure (`:25-100`):
//! 1. `div.calhealthtop.<level>` — a copy block (`.calhealthlabel` 12px/400 uppercase,
//!    `.calhealthstate` 26px/800, `.calhealthdetail` 14px/400) and the right-aligned
//!    `.calhealthstamp` (`Cache <ago>`);
//! 2. `div.healthgrid.calhealthgrid` — four `ctrlHealthPill`s (`span.hl` 11px/400 uppercase +
//!    `span.hv` 17px/700), four `1fr` tracks with an 8 px gap;
//! 3. `div.ctrlrow.compact.calhealthactions` — `Sync calendars`, `Rebuild event cache`,
//!    `Refresh health` (plain `cbtn`s, 15px/800, `min-height:48`);
//! 4. `div.ctrltable-scroll[data-scroll-policy="horizontal"]` > `table.ctrltable.calhealthtable` —
//!    `thead th` (12px/700 uppercase) over `tbody tr.calrow.<level>` with four `td`s.
//!
//! TABLE WIDTHS: `.ctrltable` is a `width:100%` auto table. WebKit's `TableLayoutAlgorithmAuto`
//! gives every column its MAX-CONTENT width and then distributes the remaining space (1190 -
//! sum(max-content)) in proportion to those max-contents, i.e. `final_i = mc_i * 1190 / sum(mc)`.
//! The `controlcalhealth` capture's columns (214.33 / 543.59 / 95.78 / 336.33, sum 1190.03) are
//! that rule; the ratios my shaped max-contents produce differ a few px per column (the same
//! proportional-face measure seam the surface gate records elsewhere), which is why the four
//! `td` families carry KNOWN_OPEN rows.
use crate::data::calhealth::Health;

use super::control::{fr_tracks, lh_normal, style, ControlSpec, Painter};
use super::control_calparts as w;
use super::control_disp_ui::state_card;
use super::keys::seg;

const GAP: f64 = 8.0;
/// `.th`/`.td` padding (`control-status-maintenance.css:30-40`): 7 px each side, 8 top / 7 bottom.
const CELL_PAD_X: f64 = 7.0;

/// The card's body. Returns its height.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, sec: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let hk = format!("{sec}>div.ctrlsecbody[0]>{}", seg("div", &[], Some("ctrlcalhealth"), 0));
    let Some(d) = spec.cal_health else {
        return state_card(p, &hk, 0, "bad", "Calendar source health unavailable", "The cache status could not be read.", bx, bw, top) - top;
    };
    let mut y = top;
    // --- summary card ---------------------------------------------------------------------
    let kind = d.summary.class();
    let sum = w::key(&hk, "div", &["calhealthtop", kind], 0);
    // `.calhealthtop.ok/.warn/.bad{background:var(--ctrl-state-*-bg);border-color:rgba(…,.38)}`
    // (`dashboard/control-status-maintenance.css:155-158`) — the summary card is NOT in the
    // `consistency.css:77-88` group, so its tone border survives; the base is `--ctrl-fill-quiet`.
    let (sbg, sbc) = match kind {
        "ok" => (tok.state_ok_bg.as_str(), "rgba(127, 214, 168, 0.38)"),
        "warn" => (tok.state_warn_bg.as_str(), "rgba(255, 213, 138, 0.38)"),
        "bad" => (tok.state_bad_bg.as_str(), "rgba(255, 138, 138, 0.38)"),
        _ => (tok.fill_quiet.as_str(), tok.line_soft.as_str()),
    };
    let st = style(sbg, "", 1.0, sbc, 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
    p.boxy([bx, y, bw, 97.0], &st, &sum);
    let ck = w::key(&sum, "div", &[], 0);
    // `.calhealthlabel`/`.calhealthstamp` are `--dimmer` `rgb(90, 90, 98)`
    // (`control-status-maintenance.css:159,162`), not `--dim`.
    let mut lst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
    lst.font.text_transform = "uppercase".into();
    let lk = w::key(&ck, "div", &["calhealthlabel"], 0);
    let lgh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
    p.run([bx + 17.0, y + 15.0, bw - 200.0, lgh], "Calendar source health", &lst, &format!("{lk}~t0"));
    let sk = w::key(&ck, "div", &["calhealthstate"], 1);
    let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 26.0, "800", 0.0));
    let sgh = w::glyph_h(p, "Libre Franklin", 800, 26.0);
    p.run([bx + 17.0, y + 31.0, bw - 200.0, sgh], &d.summary.state(), &sst, &format!("{sk}~t0"));
    let dk = w::key(&ck, "div", &["calhealthdetail"], 2);
    let dst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), super::control::font("Libre Franklin", 14.0, "400", 0.0));
    let dgh = w::glyph_h(p, "Libre Franklin", 400, 14.0);
    p.run([bx + 17.0, y + 65.0, bw - 200.0, dgh], &d.summary.detail(), &dst, &format!("{dk}~t0"));
    // `Cache ${st.generatedAt?ago(st.generatedAt):"not built"}` (`:32`). FX96 item 11: 1.5.26
    // subtracts this SECONDS stamp from a ms clock (`Cache 20756d ago`); `age_label` normalises the
    // epoch and floors the delta, so the card reads `Cache 8d ago` (or `never`) like every other row.
    let stamp = w::key(&sum, "div", &["calhealthstamp"], 1);
    let txt = if d.summary.generated_at > 0 {
        format!("Cache {}", crate::data::control_api::age_label(Some(d.summary.generated_at), spec.now_ms))
    } else {
        "Cache not built".to_string()
    };
    let m = p.rp.measure_cached(&txt, "Libre Franklin", 400, 12.0, 0.0);
    let tw = m.caret.last().copied().unwrap_or(0.0) as f64;
    p.run([bx + bw - 17.0 - tw, y + 40.5, tw.max(1.0), lgh], &txt, &lst, &format!("{stamp}~t0"));
    y += 97.0 + 12.0;
    // --- four health pills ---------------------------------------------------------------
    let gk = w::key(&hk, "div", &["healthgrid", "calhealthgrid"], 1);
    let tracks = fr_tracks(bw - GAP * 3.0, 4);
    for (i, (label, cls, value)) in d.summary.pills().iter().enumerate() {
        let pk = format!("{gk}>{}", seg("div", &["healthpill", cls], None, i));
        let pst = pill_style(&p.t, cls);
        let px = bx + tracks[..i].iter().sum::<f64>() + GAP * i as f64;
        p.boxy([px, y, tracks[i], 61.0], &pst, &pk);
        let hlk = w::key(&pk, "span", &["hl"], 0);
        // `.healthpill .hl{…color:var(--dimmer)}` (`control-status-maintenance.css:55`).
        let mut hlst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 11.0, "400", 0.0));
        hlst.font.text_transform = "uppercase".into();
        let hgh = w::glyph_h(p, "Libre Franklin", 400, 11.0);
        p.run([px + 13.0, y + 13.0, tracks[i] - 26.0, hgh], label, &hlst, &format!("{hlk}~t0"));
        let hvk = w::key(&pk, "span", &["hv"], 1);
        let hvst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "700", 0.0));
        let vgh = w::glyph_h(p, "Libre Franklin", 700, 17.0);
        p.run([px + 13.0, y + 29.0, tracks[i] - 26.0, vgh], value, &hvst, &format!("{hvk}~t0"));
    }
    y += 61.0 + 12.0;
    // --- actions --------------------------------------------------------------------------
    let ak = w::key(&hk, "div", &["ctrlrow", "compact", "calhealthactions"], 2);
    let acts = [("calh:sync", "Sync calendars"), ("calh:rebuild", "Rebuild event cache"), ("calh:refresh", "Refresh health")];
    // FX96 item 5: three equal tracks (`flex:1 1 0;max-width:320px`) instead of 136.4/171.3/134.2.
    let bw_i = super::control_set_ui::row_btn_w(bw, acts.len(), GAP);
    let mut ax = bx;
    for (i, (tag, label)) in acts.iter().enumerate() {
        let bk = format!("{ak}>{}", seg("button", &["cbtn"], None, i));
        let bst = style(tok.fill.as_str(), "", 1.0, tok.line.as_str(), 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 15.0, "800", 0.0));
        p.boxy([ax, y, bw_i, 48.0], &bst, &bk);
        let bgh = w::glyph_h(p, "Libre Franklin", 800, 15.0);
        p.run([ax + 13.0, y + 15.0, bw_i - 26.0, bgh], label, &bst, &format!("{bk}~t0"));
        p.hit([ax, y, bw_i, 48.0], tag);
        ax += bw_i + GAP;
    }
    y += 48.0 + 12.0;
    if d.rows.is_empty() {
        return y + state_card(p, &hk, 3, "empty", "No calendar sources yet", "Add .ics files under the calendars folder, use installer option 9 for a read-only calendar link, or option 10 for signed-in personal calendar sync.", bx, bw, y) - top;
    }
    // --- the table --------------------------------------------------------------------------
    table(p, spec, d, &hk, bx, bw, y) - top
}

/// `ctrlHealthPill`'s style per class. `.healthpill` is in the `consistency.css:77-88` card group
/// (`border-color:--ctrl-line-soft`, `--ctrl-radius-md` 14) — that rule out-specifies
/// `.healthpill.ok{border-color:rgba(127,214,168,.34)}`, which is why the capture's border is
/// `rgb(48, 50, 57)`. `.healthpill.ok` sets NO background, so it stays the base
/// `--ctrl-fill-quiet`; `.warn`/`.bad` DO (`.healthpill.warn/.bad{background:var(--ctrl-state-*-bg)}`,
/// `control-status-maintenance.css:52-53`).
fn pill_style(tok: &super::control_shell_tokens::ShellTokens, cls: &str) -> crate::visual::styles::PaintStyle {
    let bg = match cls {
        "warn" => tok.state_warn_bg.as_str(),
        "bad" => tok.state_bad_bg.as_str(),
        _ => tok.fill_quiet.as_str(),
    };
    style(bg, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 11.0, "400", 0.0))
}

/// `ctrlBadge`'s style per class (`control-status-maintenance.css:168-171`): a 999 px pill that is
/// NOT in the card group, so its own tone border/background apply.
fn badge_style(tok: &super::control_shell_tokens::ShellTokens, cls: &str) -> crate::visual::styles::PaintStyle {
    let (bg, bc) = match cls {
        "ok" => (tok.state_ok_bg.as_str(), "rgba(127, 214, 168, 0.35)"),
        "warn" => ("rgba(255, 213, 138, 0.10)", "rgba(255, 213, 138, 0.40)"),
        "bad" => ("rgba(255, 138, 138, 0.10)", "rgba(255, 138, 138, 0.40)"),
        _ => ("rgba(255, 255, 255, 0.05)", "rgba(255, 255, 255, 0.12)"),
    };
    style(bg, "", 1.0, bc, 999.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 12.0, "800", 0.0))
}


/// One cell's max-content width (`TableLayoutAlgorithmAuto`'s input) at `px`/`weight`.
///
/// MEASURED: the capture's columns are `mc_i * 1190 / sum(mc)` only when each max-content is
/// WebKit's HINTED advance (a whole device px per glyph, `cal_wrap::quantized_width`), not the
/// shaped sum: `EVENTS` shapes to 42 px but occupies 53, which is the difference between a
/// 81.7 px and the captured 95.78 px column.
fn mc(p: &mut Painter, text: &str, px: f64, weight: u32, ls: f64) -> f64 {
    let rp = &mut *p.rp;
    let mut m = |t: &str, family: &str, w: u32, s: f32, l: f32| -> f64 {
        rp.measure_cached(t, family, w, s, l).caret.last().copied().unwrap_or(0.0) as f64
    };
    crate::layout::calendar::cal_wrap::quantized_width(text, "Libre Franklin", weight, px as f32, ls as f32, &mut m)
}

/// The `width:100%` auto table: max-content per column, then the remaining 1190 px distributed in
/// proportion (`final_i = mc_i * w / sum(mc)`).
fn table(p: &mut Painter, spec: &ControlSpec, d: &Health, hk: &str, bx: f64, bw: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    // `fmtDateTime` renders in the kiosk's own zone (the capture container runs the same TZ).
    let z = crate::time::tz::Zone::load_default();
    // --- column max-contents ---------------------------------------------------------------
    let head = ["Calendar", "Health", "Events", "Source"];
    let mut cols = [0.0f64; 4];
    for (i, h) in head.iter().enumerate() {
        cols[i] = mc(p, h, 12.0, 700, 0.0) + 2.0 * CELL_PAD_X;
    }
    for r in d.rows.iter() {
        let name_line = 10.0 + 8.0 + mc(p, &r.name, 14.0, 800, 0.0);
        let meta_line = mc(p, if r.tag.is_empty() { &r.url } else { &r.tag }, 12.0, 400, 0.0);
        cols[0] = cols[0].max(name_line.max(meta_line) + 2.0 * CELL_PAD_X);
        let badge = mc(p, &r.health(), 12.0, 800, 0.0) + 18.0;
        let issue = mc(p, &r.issue(spec.now_ms), 12.0, 400, 0.0);
        cols[1] = cols[1].max(badge.max(issue) + 2.0 * CELL_PAD_X);
        cols[2] = cols[2].max(mc(p, &format!("{}", r.events), 14.0, 400, 0.0) + 2.0 * CELL_PAD_X);
        let mut src = mc(p, &r.source_main(&z), 14.0, 400, 0.0).max(mc(p, &r.source_meta(), 12.0, 400, 0.0));
        src = src.max(0.0);
        cols[3] = cols[3].max(src + 2.0 * CELL_PAD_X);
    }
    let total: f64 = cols.iter().sum();
    let mut tracks: Vec<f64> = cols.iter().map(|c| c * bw / total).collect();
    // The distributed columns must still fill the table exactly (the capture's sum is 1190.03).
    let sum: f64 = tracks.iter().sum();
    tracks[3] += bw - sum;
    // --- the table box + head row -----------------------------------------------------------
    // The scroll wrapper paints no box; the `<table>` does (the capture's `[365,952,1190,150]`).
    // FX108: the table is as tall as its rows — the fixed 150 (thead 31 + two 59 px rows + the
    // 1 px border) overran the card for every calendar past the second.
    let tbl_h = 32.0 + 59.0 * d.rows.len() as f64;
    let tk = w::key(hk, "div", &["ctrltable-scroll"], 3);
    let tbl = format!("{tk}>{}", seg("table", &["ctrltable", "calhealthtable"], None, 0));
    // `.ctrltable` (`control-overlay.css:106`) declares NO border and no radius: `border-collapse`
    // + `th/td{border-bottom:1px solid var(--line-soft)}` (`:107`) is the whole border model.
    let tst = style(tok.fill.as_str(), "", 0.0, tok.line_soft.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
    p.boxy([bx, y, bw, tbl_h], &tst, &tbl);
    let thead = w::key(&tbl, "thead", &[], 0);
    let tr = w::key(&thead, "tr", &[], 0);
    let mut x = bx;
    for (i, h) in head.iter().enumerate() {
        let thk = format!("{tr}>{}", seg("th", &[], None, i));
        let mut cell = style("transparent", "", 1.0, tok.line_soft.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 12.0, "750", 0.0));
        cell.border_width = [0.0, 0.0, 1.0, 0.0];
        cell.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
        p.boxy([x, y, tracks[i], 31.0], &cell, &thk);
        let mut hst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), super::control::font("Libre Franklin", 12.0, "750", 0.0));
        hst.font.text_transform = "uppercase".into();
        let gh = w::glyph_h(p, "Libre Franklin", 700, 12.0);
        p.run([x + CELL_PAD_X, y + 8.0, tracks[i] - 2.0 * CELL_PAD_X, gh], h, &hst, &format!("{thk}~t0"));
        x += tracks[i];
    }
    // --- rows ------------------------------------------------------------------------------
    let tb = w::key(&tbl, "tbody", &[], 0);
    let mut ry = y + 31.0;
    for (i, r) in d.rows.iter().enumerate() {
        let cls = format!("calrow {}", r.class());
        let rowk = format!("{tb}>{}", seg("tr", &["calrow", r.class()], None, i));
        let _ = cls;
        let mut cx = bx;
        // td[0]: the name line (dot + strong) over the meta line.
        let c0 = format!("{rowk}>{}", seg("td", &[], None, 0));
        // `.ctrltable th,.ctrltable td{border-bottom:1px solid var(--line-soft)}` (`control-overlay.css:107`).
        let mut cell = style("transparent", "", 1.0, tok.line_soft.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "400", 0.0));
        cell.border_width = [0.0, 0.0, 1.0, 0.0];
        cell.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
        let nk = format!("{c0}>{}", seg("div", &["calname"], None, 0));
        if !r.color.is_empty() && r.color.len() <= 80 {
            let dk = format!("{nk}>{}", seg("span", &["caldot"], None, 0));
            // `.caldot{width:10px;height:10px;border-radius:999px;box-shadow:0 0 0 2px
            // rgba(255,255,255,0.10)}` (`control-status-maintenance.css:165`).
            let dst = style(&w::chip_color(&r.color), "", 0.0, tok.line.as_str(), 999.0, "rgba(255, 255, 255, 0.1) 0px 0px 0px 2px", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "800", 0.0));
            p.boxy([cx + CELL_PAD_X, ry + 13.0, 10.0, 10.0], &dst, &dk);
        }
        let nst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "800", 0.0));
        let ngh = w::glyph_h(p, "Libre Franklin", 800, 14.0);
        let nx = if r.color.is_empty() { cx + CELL_PAD_X } else { cx + CELL_PAD_X + 18.0 };
        p.run([nx, ry + 9.0, tracks[0] - (nx - cx) - CELL_PAD_X, ngh], if r.name.is_empty() { &r.url } else { &r.name }, &nst, &format!("{nk}~t0"));
        let mk = format!("{c0}>{}", seg("div", &["calmeta"], None, 1));
        let mst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
        let mgh = w::glyph_h(p, "Libre Franklin", 400, 12.0);
        p.run([cx + CELL_PAD_X, ry + 29.0, tracks[0] - 2.0 * CELL_PAD_X, mgh], if r.tag.is_empty() { &r.url } else { &r.tag }, &mst, &format!("{mk}~t0"));
        p.boxy([bx, ry, tracks[0], 59.0], &cell, &c0);
        cx += tracks[0];
        // td[1]: the level badge over the issue line.
        let c1 = format!("{rowk}>{}", seg("td", &[], None, 1));
        p.boxy([cx, ry, tracks[1], 59.0], &cell, &c1);
        let label = r.health();
        let bw2 = mc(p, &label, 12.0, 800, 0.0) + 18.0;
        let bk = format!("{c1}>{}", seg("span", &["calbadge", r.class()], None, 0));
        let bst = badge_style(&p.t, r.class());
        p.boxy([cx + CELL_PAD_X, ry + 9.0, bw2, 23.0], &bst, &bk);
        let bgh = w::glyph_h(p, "Libre Franklin", 800, 12.0);
        p.run([cx + CELL_PAD_X + 9.0, ry + 13.0, bw2 - 18.0, bgh], &label, &bst, &format!("{bk}~t0"));
        let ik = format!("{c1}>{}", seg("div", &["calissue"], None, 1));
        let ist = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
        let mut iy = ry + 36.0;
        for line in w::lines_of(p, &r.issue(spec.now_ms), 12.0, 400, tracks[1] - 2.0 * CELL_PAD_X) {
            p.run([cx + CELL_PAD_X, iy, tracks[1] - 2.0 * CELL_PAD_X, mgh], &line, &ist, &format!("{ik}~t0"));
            iy += 15.0;
        }
        cx += tracks[1];
        // td[2]: the event count.
        let c2 = format!("{rowk}>{}", seg("td", &[], None, 2));
        p.boxy([cx, ry, tracks[2], 59.0], &cell, &c2);
        let est = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "400", 0.0));
        p.run([cx + CELL_PAD_X, ry + 9.0, tracks[2] - 2.0 * CELL_PAD_X, ngh], &format!("{}", r.events), &est, &format!("{c2}~t0"));
        cx += tracks[2];
        // td[3]: `fmtDateTime(mtime)` / `missing` over the source meta.
        let c3 = format!("{rowk}>{}", seg("td", &[], None, 3));
        p.boxy([cx, ry, tracks[3], 59.0], &cell, &c3);
        let sm = w::key(&c3, "div", &[], 0);
        let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 14.0, "400", 0.0));
        p.run([cx + CELL_PAD_X, ry + 9.0, tracks[3] - 2.0 * CELL_PAD_X, ngh], &r.source_main(&z), &sst, &format!("{sm}~t0"));
        let meta = r.source_meta();
        if !meta.is_empty() {
            let smk = w::key(&c3, "div", &["calmeta"], 1);
            let smst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 12.0, "400", 0.0));
            p.run([cx + CELL_PAD_X, ry + 29.0, tracks[3] - 2.0 * CELL_PAD_X, mgh], &meta, &smst, &format!("{smk}~t0"));
        }
        ry += 59.0;
    }
    let _ = lh_normal;
    let _ = tok.dim.as_str();
    y + tbl_h
}
