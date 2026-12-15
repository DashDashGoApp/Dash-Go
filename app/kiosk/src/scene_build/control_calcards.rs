//! F22g — the Calendars page's two small cards: MOON (`renderCtrlMoon`,
//! `control-location-lock.js:27-45`) and EVENT CACHE (`renderCtrlCache`, `control-cache.js:50-90`).
//!
//! **Moon** — `#ctrlmoon` holds one `actionGroup("Moon calendar","Generated phase events follow the
//! configured location.","displaygroup displaycompact")` with the single `Update moon` action, then
//! `ctrlStateCard(state, title, detail)`. Block flow, no gap: the capture measures the group
//! `1190x121` at y=596 and the state card `1190x67` at y=717.
//!
//! **Cache** — `renderCtrlMetricGrid(wrap, …)` makes `#ctrlcache` ITSELF the `.ctrlgrid`
//! (`wrap.className="ctrlgrid"`), so the six `div.stat` tiles AND the `div.ctrlrow` that holds the
//! two buttons are all grid items of one `repeat(auto-fit,minmax(min(100%,220px),1fr))` grid with a
//! 12 px gap (`layout.css:129,217`): 5 tracks at 1190, so `Issues` and the button row share row 2.
//! MEASURED: a tile is `2+16+31.2+2+44 = 95.19` when its value wraps to two lines (the value's line
//! box in this grid is **22** px, not the Overview tee's 20 — `.ctrlgrid .stat .v`), the button row
//! is two 48 px buttons stacked with a 12 px gap (each is `text + 34` wide, so both wrap).
use crate::data::calstatus::CacheStatus;
use crate::data::control_api::Stat;

use super::control::{fr_tracks, style, ControlSpec, Painter, TILE};
use super::control_calparts as w;
use super::control_disp_ui::{state_card, Act, Cols};
use super::keys::seg;

/// `.ctrlcals`-wide rail: the cards' bodies all sit on the 1190 px rail.
const GAP: f64 = 12.0;
/// `div.stat`'s vertical padding + border (`control-overlay.css:44-46`).
const STAT_PAD: f64 = 16.0;
/// `.k{min-height:2.4em}` at 13 px (`consistency.css:147-151`).
const K_MIN: f64 = 2.4 * 13.0;
/// MEASURED value line box inside `.ctrlgrid` (two lines of 22 make a 95.19 px tile).
const V_LH: f64 = 22.0;

/// Card 2 (Moon) — the action group + its status card. Returns the body height.
pub(crate) fn moon(p: &mut Painter, spec: &ControlSpec, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let mk = format!("{key}>div.ctrlsecbody[0]>{}", seg("div", &[], Some("ctrlmoon"), 0));
    let act = Act::new("cal:moon:update", "Update moon", "Refresh moon calendar.");
    // `#ctrl #ctrlpage-display .actiongroup-grid>.cbtn.actionbtn{max-width:420}` does NOT reach this
    // page: the Moon card's single action fills its 1164 px track (MEASURED in `controlcalmoon`).
    let mut y = super::control_disp_ui::group_w(
        p,
        &mk,
        0,
        "displaycompact",
        "Moon calendar",
        "Generated phase events follow the configured location.",
        Cols::Auto,
        &[act],
        bx,
        bw,
        top,
        f64::INFINITY,
    );
    if let Some(m) = spec.cal_moon {
        y = state_card(p, &mk, 1, m.state(), m.title(), &m.detail(), bx, bw, y);
    } else {
        // `catch(e){ctrlStateCard("warn","Moon calendar status unavailable",e.message)}`.
        y = state_card(p, &mk, 1, "warn", "Moon calendar status unavailable", "The moon calendar status could not be read.", bx, bw, y);
    }
    y - top
}

/// Card 4 (Event cache) — the metric grid, the optional note card and the two buttons.
pub(crate) fn cache(p: &mut Painter, spec: &ControlSpec, key: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let ck = format!("{key}>div.ctrlsecbody[0]>{}", seg("div", &["ctrlgrid"], Some("ctrlcache"), 0));
    let Some(st) = spec.cal_cache else {
        let y = state_card(p, &ck, 0, "bad", "Event cache status unavailable", "The cache status could not be read.", bx, bw, top);
        return y + 60.0 - top;
    };
    let mut items: Vec<Stat> = vec![
        Stat { label: "Mode".into(), value: st.mode() },
        Stat { label: "Cache file".into(), value: st.state().into() },
        Stat { label: "Generated".into(), value: st.generated_label() },
        Stat { label: "Coverage".into(), value: st.coverage_label() },
        Stat { label: "Expanded events".into(), value: format!("{}", st.event_count) },
        Stat { label: "Issues".into(), value: if st.issues.is_empty() { "none".into() } else { format!("{}", st.issues.len()) } },
    ];
    let tracks = fr_tracks(bw - GAP * 4.0, 5);
    let mut row1 = 0.0f64;
    for (i, it) in items.iter().enumerate().take(5) {
        row1 = row1.max(tile_h(p, it, tracks[i % 5]));
    }
    // Row 2: the Issues tile and the button row (two stacked 48 px buttons + a 12 px gap).
    let buttons = cache_buttons();
    let widths: Vec<f64> = buttons.iter().map(|(_, l, _)| advance(p, l) + 34.0).collect();
    let col_w = tracks[1];
    let stacked = widths.iter().sum::<f64>() + GAP > col_w;
    let row2 = tile_h(p, &items[5], tracks[0]).max(if stacked { 48.0 * 2.0 + GAP } else { 48.0 });
    let mut y = top;
    for (i, it) in items.iter().enumerate() {
        let (r, c) = (i / 5, i % 5);
        let rh = if r == 0 { row1 } else { row2 };
        stat_tile(p, &ck, i, it, [bx + tracks[..c].iter().sum::<f64>() + GAP * c as f64, y, tracks[c], rh]);
        if r == 0 && i == 4 {
            y += row1 + GAP;
        }
    }
    // `div.ctrlrow` — the 7th grid item, in row 2 column 2 (`layout.css:217`).
    let rk = format!("{ck}>{}", seg("div", &["ctrlrow"], None, 6));
    let mut by = top + row1 + GAP;
    for (i, (tag, label, kind)) in buttons.iter().enumerate() {
        plain_btn(p, &rk, i, tag, label, *kind, bx + col_w + GAP, by, widths[i]);
        by += 48.0 + GAP;
    }
    // The note card: painted AFTER the grid (it is `wrap.appendChild(ctrlStateCard(...))`, so it is
    // grid item 8 and starts its own row).
    let mut bottom = top + row1 + GAP + row2;
    if let Some((kind, title, detail)) = cache_note(st) {
        bottom += GAP;
        bottom = state_card(p, &ck, 7, kind, title, detail, bx, bw, bottom);
    }
    items.clear();
    bottom - top
}

/// `renderCtrlCache`'s two buttons (`control-cache.js:70-88`).
fn cache_buttons() -> Vec<(String, &'static str, u8)> {
    vec![("cal:cache:rebuild".to_string(), "Rebuild cache", 0), ("cal:cache:clear".to_string(), "Clear & rebuild", 1)]
}

/// The note card `renderCtrlCache` appends for an invalid/stale cache or its issues (`:62-68`).
fn cache_note(st: &CacheStatus) -> Option<(&'static str, &'static str, &'static str)> {
    if !st.valid {
        Some(("bad", "Event cache needs rebuilding", if st.exists { "The cache file exists but could not be read cleanly." } else { "No event cache file was found." }))
    } else if st.stale {
        Some(("warn", "Event cache is stale", "Calendar files changed or the cache is older than expected. Rebuild the cache to refresh the dashboard."))
    } else if !st.issues.is_empty() {
        Some(("warn", "Event cache has notes", "The cache reported issues while loading."))
    } else {
        None
    }
}

/// One `div.stat` tile (`control-overlay.css:44-50`): 2 px border, 16 px padding, `.k` at
/// `min-height:2.4em`, `.v` at the grid's own 22 px line box.
fn stat_tile(p: &mut Painter, parent: &str, idx: usize, it: &Stat, r: [f64; 4]) {
    let tok = p.t.clone();
    let k = format!("{parent}>{}", seg("div", &["stat"], None, idx));
    // `#ctrl .ctrlgrid .stat` (`consistency.css:77-88`) → `--ctrl-radius-md` 14 (the capture's value;
    // `control-overlay.css:102`'s 8 px is out-specified).
    let st = style(TILE, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
    p.boxy(r, &st, &k);
    let kk = format!("{k}>{}", seg("div", &["k"], None, 0));
    let kh = k_h(p, &it.label, r[2] - 26.0);
    let mut kst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), super::control::font("Libre Franklin", 13.0, "400", 0.0));
    kst.font.text_transform = "uppercase".into();
    let gh = w::glyph_h(p, "Libre Franklin", 400, 13.0);
    let mut ly = r[1] + 9.0;
    for line in super::control_overview::wrap_text(p, &it.label, "Libre Franklin", 400, 13.0, r[2] - 26.0) {
        p.run([r[0] + 13.0, ly, r[2] - 26.0, gh], &line, &kst, &format!("{kk}~t0"));
        ly += 16.0;
    }
    let _ = kh;
    let vk = format!("{k}>{}", seg("div", &["v"], None, 1));
    let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), super::control::font("DM Mono", 16.0, "400", 0.0));
    let vgh = w::glyph_h(p, "DM Mono", 400, 16.0);
    let mut vy = r[1] + 9.0 + K_MIN + 2.0;
    for line in super::control_overview::wrap_text(p, &it.value, "DM Mono", 400, 16.0, r[2] - 26.0) {
        p.run([r[0] + 13.0, vy, r[2] - 26.0, vgh], &line, &vst, &format!("{vk}~t0"));
        vy += V_LH;
    }
}

/// `.k`'s height: its own lines (13 px / 1.2 = 16) floored by `min-height:2.4em`.
fn k_h(p: &mut Painter, label: &str, w: f64) -> f64 {
    let n = super::control_overview::wrap_text(p, label, "Libre Franklin", 400, 13.0, w).len().max(1) as f64;
    (n * 16.0).max(K_MIN)
}

/// A tile's height for the column `w`.
fn tile_h(p: &mut Painter, it: &Stat, w: f64) -> f64 {
    let v = super::control_overview::wrap_text(p, &it.value, "DM Mono", 400, 16.0, w - 26.0).len().max(1) as f64;
    2.0 + STAT_PAD + k_h(p, &it.label, w - 26.0) + 2.0 + v * V_LH
}

fn advance(p: &mut Painter, text: &str) -> f64 {
    let m = p.rp.measure_cached(text, "Libre Franklin", 400, 17.0, 0.0);
    m.caret.last().copied().unwrap_or(0.0) as f64
}

/// One plain `button.cbtn` (`padding:16px`, `border:1px`, `min-height:48`, label is a text node at
/// the button's own 17px/400). MEASURED: the ink starts 17 px in, 14 px down.
#[allow(clippy::too_many_arguments)]
fn plain_btn(p: &mut Painter, parent: &str, idx: usize, tag: &str, label: &str, kind: u8, x: f64, y: f64, w: f64) {
    let tok = p.t.clone();
    let classes: &[&str] = if kind == 1 { &["cbtn", "danger"] } else { &["cbtn"] };
    let k = format!("{parent}>{}", seg("button", classes, None, idx));
    let (bg, bc) = if kind == 1 { (tok.danger_bg.as_str(), tok.danger_border.as_str()) } else { (tok.fill.as_str(), tok.line.as_str()) };
    let st = style(bg, "", 1.0, bc, 10.0, "", tok.fg.as_str(), super::control::font("Libre Franklin", 17.0, "400", 0.0));
    p.boxy([x, y, w, 48.0], &st, &k);
    let gh = w::glyph_h(p, "Libre Franklin", 400, 17.0);
    p.run([x + 17.0, y + 14.0, w - 34.0, gh], label, &st, &format!("{k}~t0"));
    p.hit([x, y, w, 48.0], tag);
}
