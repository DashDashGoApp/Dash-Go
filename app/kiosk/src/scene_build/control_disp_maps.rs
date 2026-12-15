//! F22e — Display card 5, **Event maps & cache** (`data-lazy="mapcache"`, `#ctrlmapcache`).
//!
//! `renderCtrlMapCache` (`control-cache.js:67-120`) order, as the capture shows it:
//! 1. the plugin's `ctrlSetLoading(wrap, "Checking event maps & cache…", …)` card — and, because
//!    the renderer never clears it afterwards, it STAYS as the card's first child (a 1.5.26 bug the
//!    port reproduces: `ctrlSetLoading` only replaces children when the wrapper is empty, so its
//!    `div.ctrlstate.loading` outlives the paint that follows);
//! 2. `Map behavior` (`grid-1-feature`) — `Interactive event maps: On|Off`;
//! 3. `section.mapcachesummary` — `.mapcachesummary-title` + four `.mapcachemetric` tiles in
//!    `div.mapcacheprimarygrid`;
//! 4. the `.mapprewarm` action button;
//! 5. the `Maintenance` group (`mapmaintgroup`) with four plain `.cbtn`s;
//! 6. `details.mapcachedetails` — `Cache details` summary + the `.ctrlmini` line and one
//!    `.mapproviderrow` per provider.
//!
//! MEASURED (`fixtures/visual/scenes/controldisplaym_1920x1080.json`): the loading card is 67 px;
//! the metric grid is FOUR auto-fit tracks of 288.5 (`layout.css:222`'s `minmax(min(100%,220px),1fr)`
//! out-specifies `.mapcacheprimarygrid`'s two columns) with tiles `26 + 17·lines`; the prewarm
//! button is 64 px with `.bt` at +12 and `.bd` at +35 (`.mapprewarm` is `display:block`, so its two
//! spans do not take the action button's 26 px strut); the maintenance group's buttons are 56 px.
use crate::data::display_api::{fmt_bytes, num, MapCache};
use crate::data::model::Settings;

use super::control::{font, lh_normal, style, ControlSpec, Painter};
use super::control_disp_ui::{act_button, group, state_card, tracks, tracks_at, Act, Cols, GAP, PAD};
use super::control_overview::wrap_text;
use super::keys::seg;

/// `renderCtrlMapCache`'s body.
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, parent: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let mut y = state_card(
        p,
        parent,
        0,
        "loading",
        "Checking event maps & cache\u{2026}",
        "Reading concise cache health and maintenance state.",
        bx,
        bw,
        top,
    );
    let st = spec.settings.cloned().unwrap_or_default();
    let maps_on = truthy(&st, "showInteractiveMaps");
    let (bt, bd) = if maps_on { ("Interactive event maps: On", "Static event-map previews remain available in every profile.") } else { ("Interactive event maps: Off", "Static event-map previews remain available in every profile.") };
    y = group(p, parent, 1, "grid-1-feature", "Map behavior", "Choose whether event locations may open an interactive full-screen map.", Cols::One, &[Act::new("map:interactive", bt, bd).on(maps_on)], bx, bw, y);
    let Some(m) = spec.maps else {
        // `catch` branch (`:119`): the behaviour group plus one bad state card.
        return super::control_disp_ui::state_card(p, parent, 2, "bad", "Map cache status unavailable", "The cache status could not be read.", bx, bw, y) - top;
    };
    y = summary(p, m, spec, parent, bx, bw, y + GAP);
    // `.mapprewarm` (`display-profile.css:41`): 64 px, `.bt` +12, `.bd` +35.
    let pk = format!("{parent}>{}", seg("button", &["cbtn", "actionbtn", "mapprewarm"], None, 0));
    let pr = [bx, y + GAP, bw, 64.0];
    p.boxy(pr, &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &pk);
    let gh = |p: &mut Painter, size: f64, weight: u32| {
        let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight, size as f32, 0.0);
        (m.ascent + m.descent) as f64
    };
    let bk = format!("{pk}>{}", seg("span", &["bt"], None, 0));
    let b_gh = gh(p, 16.0, 850);
    p.run([bx + 13.0, pr[1] + 12.0, bw - 26.0, b_gh], "Prewarm visible maps", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "850", 0.0)), &format!("{bk}~t0"));
    let dk = format!("{pk}>{}", seg("span", &["bd"], None, 1));
    let d_gh = gh(p, 13.0, 400);
    p.run([bx + 13.0, pr[1] + 35.0, bw - 26.0, d_gh], "Build previews for the current event range.", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
    p.hit(pr, "map:prewarm");
    y = pr[1] + pr[3];
    y = maint(p, parent, bx, bw, y);
    details(p, m, parent, bx, bw, y + GAP, spec.now_ms, spec.mapcache_details_open) - top
}

fn truthy(st: &Settings, key: &str) -> bool {
    match st.raw.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => !s.is_empty(),
        Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        Some(serde_json::Value::Object(_)) => true,
        _ => false,
    }
}

/// `ago(t)` for a `t` in SECONDS (`control-status-health.js:1` reachable from `control-cache.js`).
/// FX96 item 11: this used to be a second, UNCLAMPED formatter (`age_unclamped`) that printed the
/// capture's `oldest -31251m ago`; every age in the console now goes through
/// [`crate::data::control_api::age_label`], which normalises the epoch and floors at zero.
fn ago(secs: Option<i64>, now_ms: i64) -> String {
    match secs {
        Some(s) if s > 0 => crate::data::control_api::age_label(Some(s), now_ms),
        _ => "none".into(),
    }
}

fn or_dash(v: Option<f64>) -> String {
    v.map(num).unwrap_or_else(|| "\u{2014}".into())
}

/// `section.mapcachesummary` (`:88-100`): title, four metric tiles, plus the provider warning card.
fn summary(p: &mut Painter, m: &MapCache, spec: &ControlSpec, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["mapcachesummary"], None, 0));
    let tk = format!("{key}>{}", seg("div", &["mapcachesummary-title"], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "750", 0.0));
    tst.font.text_transform = "uppercase".into();
    p.run([x, y, w, 13.0], "Cache health", &tst, &format!("{tk}~t0"));
    let grid_y = y + 16.0 + 8.0;
    let last = m.last_result.clone().unwrap_or(serde_json::Value::Null);
    let prewarm_line = if last.get("locationsConsidered").and_then(serde_json::Value::as_f64).is_some() {
        format!(
            "Last prewarm: {} rendered \u{00b7} {} cached \u{00b7} {} failed",
            num(last.get("rendered").and_then(serde_json::Value::as_f64).unwrap_or(0.0)),
            num(last.get("alreadyCached").and_then(serde_json::Value::as_f64).unwrap_or(0.0)),
            num(last.get("failed").and_then(serde_json::Value::as_f64).unwrap_or(0.0))
        )
    } else if m.prewarm_last_end.is_some() {
        format!("Last prewarm: {}", ago(m.prewarm_last_end, spec.now_ms))
    } else {
        "Last prewarm: not yet".into()
    };
    let metrics = [
        format!(
            "Rendered event maps: {}/{} \u{00b7} {}/{} \u{00b7} oldest {}",
            num(m.image_count),
            or_dash(m.image_max_files),
            fmt_bytes(m.image_bytes),
            fmt_bytes(m.image_max_bytes),
            ago(m.oldest_image, spec.now_ms)
        ),
        format!(
            "Tile cache: {}/{} \u{00b7} {}/{} \u{00b7} oldest {}",
            num(m.tile_count),
            or_dash(m.tile_max_files),
            fmt_bytes(m.tile_bytes),
            fmt_bytes(m.tile_max_bytes),
            ago(m.oldest_tile, spec.now_ms)
        ),
        m.provider_line(),
        prewarm_line,
    ];
    let gk = format!("{key}>{}", seg("div", &["mapcacheprimarygrid"], None, 1));
    let tr = tracks_at(w, metrics.len(), 220.0);
    let gh = |p: &mut Painter| {
        let mm = p.rp.measure_cached("Hxg", "Libre Franklin", 400, 13.0, 0.0);
        (mm.ascent + mm.descent) as f64
    };
    let mut gy = grid_y;
    for (ri, row) in metrics.chunks(tr.len()).enumerate() {
        let mut rh = 26.0f64;
        for txt in row {
            let n = wrap_text(p, txt, "Libre Franklin", 400, 13.0, tr[0] - 26.0).len().max(1);
            rh = rh.max(26.0 + 17.0 * n as f64);
        }
        for (ci, txt) in row.iter().enumerate() {
            let mx = x + tr[..ci].iter().sum::<f64>() + GAP * ci as f64;
            let mk = format!("{gk}>{}", seg("div", &["mapcachemetric"], None, ri * tr.len() + ci));
            p.boxy([mx, gy, tr[ci], rh], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &mk);
            let mut ly = gy + 13.0;
            for line in wrap_text(p, txt, "Libre Franklin", 400, 13.0, tr[ci] - 26.0) {
                let line_gh = gh(p);
                p.run([mx + 13.0, ly, tr[ci] - 26.0, line_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{mk}~t0"));
                ly += 17.0;
            }
        }
        gy += rh + GAP;
    }
    gy -= GAP;
    if !m.provider_error.is_empty() {
        gy = state_card(p, parent, 3, "warn", "Map provider recently had trouble", &m.provider_error, x, w, gy + GAP);
    }
    gy
}

/// The `Maintenance` group (`actionGroup("Maintenance", …, "displaygroup mapmaintgroup")`).
fn maint(p: &mut Painter, parent: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("div", &["actiongroup", "displaygroup", "mapmaintgroup"], None, 2));
    let title_lh = lh_normal(p.rp, "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let head_h = title_lh.max(17.0);
    let labels = ["Clean expired", "Clear event maps", "Clear tiles", "Clear all cache"];
    let tags = ["map:cleanup", "map:clear-images", "map:clear-tiles", "map:clear-all"];
    // MEASURED (base witness `controldisplaym_1920x1080_base`): the four maintenance buttons are
    // 48 px — the same `--ctrl-tap-min` control height as every other `.cbtn` — and the group is
    // 13 + head 17 + 8 + 48 + 13 = 99 px. (56 was the compact 1024x600 frame's height.)
    let btn_h = 48.0;
    // FX83: the row WRAPS when the grid holds fewer tracks than there are buttons. At 1024x600 the
    // compact tier's 190 px minimum gives the four buttons four tracks; the narrow tier's `1fr`
    // collapse does not, and indexing past the track vector was a PANIC (not a paint).
    let rows = labels.len().div_ceil(tracks(w - 26.0, labels.len(), p.vw()).len());
    let h = 13.0 + head_h + 8.0 + btn_h * rows as f64 + GAP * (rows - 1) as f64 + 13.0;
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "850", 0.0)), &key);
    let x2 = x + 13.0;
    let w2 = w - 26.0;
    let hk = format!("{key}>{}", seg("div", &["actiongroup-head"], None, 0));
    let tk = format!("{hk}>{}", seg("div", &["actiongroup-title"], None, 0));
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    tst.font.text_transform = "uppercase".into();
    p.run([x2, y + 13.0, w2, title_lh], "Maintenance", &tst, &format!("{tk}~t0"));
    let dk = format!("{hk}>{}", seg("div", &["actiongroup-detail"], None, 1));
    let detail = "Cache actions stay explicit and destructive clears still require confirmation.";
    let tm = p.rp.measure_cached("MAINTENANCE", "Libre Franklin", 850, 14.0, 0.07 * 14.0);
    let tw = tm.caret.last().copied().unwrap_or(0.0) as f64;
    let dw = w2 - tw - GAP;
    p.run([x2 + tw + GAP, y + 13.0, dw, 17.0], detail, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
    let gk = format!("{key}>{}", seg("div", &["actiongroup-grid"], None, 1));
    let tr = tracks(w2, labels.len(), p.vw());
    let gy = y + 13.0 + head_h + 8.0;
    for (i, (label, tag)) in labels.iter().zip(tags.iter()).enumerate() {
        let (ri, ci) = (i / tr.len(), i % tr.len());
        let bx = x2 + tr[..ci].iter().sum::<f64>() + GAP * ci as f64;
        let ry = gy + ri as f64 * (btn_h + GAP);
        let cls: &[&str] = if i == 0 { &["cbtn"] } else { &["cbtn", "danger"] };
        let bk = format!("{gk}>{}", seg("button", cls, None, i));
        let r = [bx, ry, tr[ci], btn_h];
        p.boxy(r, &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &bk);
        // MEASURED: the label's glyph sits 14 px below the button's top (padding 12 + the 17px
        // strut's 2 px leading), centred horizontally.
        let l_gh = {
            let m = p.rp.measure_cached("Hxg", "Libre Franklin", 400, 17.0, 0.0);
            (m.ascent + m.descent) as f64
        };
        p.centred(bx + 1.0, tr[i] - 2.0, gy + 14.0, label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &format!("{bk}~t0"), l_gh);
        p.hit(r, tag);
    }
    y + h
}

/// `details.mapcachedetails` (`:110-118`): the disclosure + its body. The summary's own line lands
/// 6.5 px below the frame (the `details`-before-slot sizing quirk recorded for
/// `details.ctrlstatus-more`), and the body's three rows follow at the capture's own offsets.
///
/// FX108: the disclosure WORKS — CLOSED lays no body (the capture's rows are layout-only, the
/// same 1.5.26 quirk family as the builtins drawer, and FX26d's rule applies: what cannot show
/// contributes nothing); OPEN grows the frame to hold the mini line + the provider rows and the
/// card height follows. The summary is the toggle (hit `map:details`).
fn details(p: &mut Painter, m: &MapCache, parent: &str, x: f64, w: f64, y: f64, now_ms: i64, open: bool) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("details", &["mapcachedetails"], None, 0));
    let styles = if m.style_counts.is_empty() {
        "none".into()
    } else {
        m.style_counts.iter().map(|(k, v)| format!("{k}:{}", num(*v))).collect::<Vec<_>>().join(" \u{00b7} ")
    };
    let mini = format!(
        "Map locations {}/{} \u{00b7} styles {} \u{00b7} geocode entries {} \u{00b7} newest tile {}.",
        num(m.image_location_count),
        or_dash(m.image_max_locations),
        styles,
        num(m.geocode_count),
        ago(m.newest_tile, now_ms)
    );
    // The `details`' border box stops at its SUMMARY (50 = 48 + 2 border) when CLOSED: the body
    // contributes nothing (the `contain:layout paint` sizing quirk recorded for
    // `details.ctrlstatus-more`; measured: the card is 648 px, i.e. 521 of body). OPEN grows the
    // frame to the body's bottom + the 13 px padding (`.mapcachedetails-body`,
    // information-architecture.css:50): the mini line at +57, provider rows at +93 on a 55 px pitch.
    let n = m.providers.len();
    let body_bottom = if n == 0 { 57.0 + 14.0 } else { 93.0 + 55.0 * (n as f64 - 1.0) + 43.0 };
    let h = if open { body_bottom + 13.0 } else { 50.0 };
    p.boxy([x, y, w, h], &style("transparent", "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &key);
    let sk = format!("{key}>{}", seg("summary", &[], None, 0));
    p.run([x + 13.0, y + 14.5, w - 26.0, 16.0], "Cache details", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "800", 0.0)), &format!("{sk}~t0"));
    p.hit([x, y, w, 48.0], "map:details");
    if open {
        let bk = format!("{key}>{}", seg("div", &["mapcachedetails-body"], None, 0));
        let mk = format!("{bk}>{}", seg("div", &["ctrlmini"], None, 0));
        let bx = x + 13.0;
        let bw = w - 26.0;
        // `.ctrlmini` is declared twice — `control-overlay.css:105` (`--dim`) is overridden by
        // `control-status-maintenance.css:21` (`--dimmer`, `rgb(90,90,98)`), which is what every
        // capture records on a mini run.
        p.run([bx, y + 57.0, bw, 14.0], &mini, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 14.0, "400", 0.0)), &format!("{mk}~t0"));
        if !m.providers.is_empty() {
            let lk = format!("{bk}>{}", seg("div", &["mapproviderlist"], None, 1));
            for (i, pr) in m.providers.iter().enumerate() {
                let rk = format!("{lk}>{}", seg("div", &["mapproviderrow"], None, i));
                // OT6/D52 — the base frame LAYS OUT the provider rows (the lite tier's
                // `contain:layout paint` truncated them out of the witness): a 43 px quiet-fill frame
                // at +93 with 55 px steps, its line 13 px in and 13 px down.
                p.boxy([bx, y + 93.0 + 55.0 * i as f64, bw, 43.0], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &rk);
                p.run([bx + 13.0, y + 106.0 + 55.0 * i as f64, bw - 26.0, 14.0], &pr.line(), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{rk}~t0"));
            }
        }
    }
    let _ = (act_button, PAD, Cols::One);
    y + h
}
