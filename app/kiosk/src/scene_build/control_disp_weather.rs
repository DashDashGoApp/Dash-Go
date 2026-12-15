//! F22e — Display card 4, **Weather & alerts** (`data-lazy="weatheralerts"`, `#ctrlweatheralerts`).
//!
//! `renderCtrlWeatherAlerts` (`control-display-weather.js:39-68`) builds, in order:
//! 1. `section.weatherhealthsummary` — a flex column (`gap:12`) of `div.weatherhealthhead`
//!    (`.weatherhealthtitle` 15px/850 + the `Refresh weather` `.cbtn`, `align-items:center`) and
//!    `div.weatherhealthgrid` of `div.weatherhealthrow.ok|.bad` rows (name `.wxhealthname` 15px/800,
//!    detail `.wxhealthdetail` 13px/1.25, `margin-top:3px`);
//! 2. four `actionGroup`s: Background alert monitoring (`grid-1-feature`), Dashboard alert banner
//!    and Current-weather details (`grid-2-feature`), Custom endpoint security (`grid-1-feature`).
//!
//! Every string is the JS's own template (`weatherHealthLabel`, `weatherHealthDetail`, the
//! `On`/`Off` labels, the mute label from `ctrlMutedAlertLabel`) — nothing here invents copy.
//! MEASURED from `fixtures/visual/scenes/controldisplayw_1920x1080.json`: the head row is 48 px
//! tall with the title's glyph at +15 and the button's at +14; the grid's rows are 64 px with the
//! name at +13 and the detail at +35; the section adds no bottom gap, so the first group starts on
//! its last row's edge (834).
use crate::data::display_api::WeatherAlerts;
use crate::data::model::Settings;

use super::control::{font, style, ControlSpec, Painter};
use super::control_disp_ui::{group, tracks, Act, Cols, GAP};
use super::control_overview::wrap_text;
use super::keys::seg;

/// The card body (`details.ctrlsec[3]`'s `#ctrlweatheralerts`).
pub(crate) fn body(p: &mut Painter, spec: &ControlSpec, parent: &str, bx: f64, bw: f64, top: f64) -> f64 {
    let Some(w) = spec.weather else { return 0.0 };
    let st = spec.settings.cloned().unwrap_or_default();
    let mut y = top + health(p, w, parent, bx, bw, top);
    y = group(p, parent, 0, "grid-1-feature", "Background alert monitoring", "Automatic five-minute checks are separate from the temporary banner mute.", Cols::One, &[monitor_act(&st)], bx, bw, y) + 0.0;
    y = group(p, parent, 1, "grid-2-feature", "Dashboard alert banner", "Temporary mute never disables background alert monitoring.", Cols::Auto, &banner_acts(spec, &st), bx, bw, y);
    let expanded = st.weather_detail_mode != "standard";
    y = group(
        p,
        parent,
        2,
        "grid-2-feature",
        "Current-weather details",
        "Standard keeps the forecast compact. Expanded adds UV and air quality when available.",
        Cols::Auto,
        &[Act::new("wx:standard", "Standard", "Temperature and conditions only").on(!expanded), Act::new("wx:expanded", "Expanded", "Adds UV and air quality").on(expanded)],
        bx,
        bw,
        y,
    );
    let private_on = truthy_raw(&st, "allowPrivateWxApi");
    let (bt, bd) = if private_on {
        ("Private custom endpoint: Allowed", "HTTP and private-address custom endpoints are enabled.")
    } else {
        ("Private custom endpoint: Blocked", "Only public HTTPS custom endpoints are accepted.")
    };
    let g3 = group(
        p,
        parent,
        3,
        "grid-1-feature",
        "Custom endpoint security",
        "Private Open-Meteo-compatible endpoints are blocked unless you deliberately allow RFC1918 or IPv6 ULA destinations. Loopback, link-local, metadata, CGNAT, and special-use ranges remain blocked.",
        Cols::One,
        &[Act::new("wx:private", bt, bd).on(private_on)],
        bx,
        bw,
        y,
    );
    g3 - top
}

fn truthy_raw(st: &Settings, key: &str) -> bool {
    match st.raw.get(key) {
        Some(serde_json::Value::Bool(b)) => *b,
        Some(serde_json::Value::String(s)) => !s.is_empty(),
        Some(serde_json::Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0),
        _ => false,
    }
}

/// `alert monitoring`'s single button (`:55`).
fn monitor_act(st: &Settings) -> Act {
    let on = match st.raw.get("weatherAlerts").and_then(|v| v.get("enabled")) {
        Some(serde_json::Value::Bool(b)) => *b,
        None => true,
        _ => false,
    };
    if on {
        Act::new("wx:monitor", "Alert monitoring: On", "Controls whether Dash-Go checks and surfaces weather alerts.").on(true)
    } else {
        Act::new("wx:monitor", "Alert monitoring: Off", "Controls whether Dash-Go checks and surfaces weather alerts.")
    }
}

/// The banner group's two buttons: the mute toggle (`ctrlMutedAlertLabel`, `:6-14`) and
/// `Preview alert` (`:59`).
fn banner_acts(spec: &ControlSpec, st: &Settings) -> Vec<Act> {
    let until = st.raw.get("alertsMutedUntil").and_then(|v| v.as_i64()).unwrap_or(0);
    let muted = until > spec.now_ms;
    let (bt, bd) = if muted && !spec.muted_label.is_empty() {
        (spec.muted_label, "Resume the dashboard alert banner now.")
    } else if muted {
        ("Muted until —", "Resume the dashboard alert banner now.")
    } else {
        ("Mute alerts for 12 hours", "Dashboard banner stays visible until you mute it.")
    };
    vec![
        Act::new("wx:mute", bt, bd).on(!muted),
        Act::new("wx:preview", "Preview alert", "Show a local banner without fetching or muting."),
    ]
}

/// `section.weatherhealthsummary` (`:43-48`); returns its height.
fn health(p: &mut Painter, w: &WeatherAlerts, parent: &str, x: f64, wd: f64, top: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["weatherhealthsummary"], None, 0));
    let head = format!("{key}>{}", seg("div", &["weatherhealthhead"], None, 0));
    // `.weatherhealthtitle{font-weight:850;font-size:15px}` on the flex row's centre line.
    let title = w.title();
    let tkey = format!("{head}>{}", seg("div", &["weatherhealthtitle"], None, 0));
    let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "850", 0.0));
    let gh = |p: &mut Painter, size: f64, weight: &str| {
        let m = p.rp.measure_cached("Hxg", "Libre Franklin", weight.parse().unwrap_or(400), size as f32, 0.0);
        (m.ascent + m.descent) as f64
    };
    let tgh = gh(p, 15.0, "850");
    // The grid's own width decides the title's wrap box: the button is pushed to the right edge.
    let btn_label = "Refresh weather";
    let bm = p.rp.measure_cached(btn_label, "Libre Franklin", 400, 17.0, 0.0);
    // The pill is sized by the TRANSFORMED label at WebKit's own advance (`ADV` corrects the
    // shaped metric); its text then sits 17 px in from the border.
    let bwid = (bm.caret.last().copied().unwrap_or(0.0) as f64 / super::control_disp_ui::ADV + 32.0).max(48.0);
    p.run([x, top + 15.0, wd - bwid - GAP, tgh], &title, &tst, &format!("{tkey}~t0"));
    let bk = format!("{head}>{}", seg("button", &["cbtn"], None, 0));
    let br = [x + wd - bwid, top, bwid, 48.0];
    p.boxy(br, &style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &bk);
    let bgh = gh(p, 17.0, "400");
    p.run([br[0] + 17.0, top + 14.0, bwid - 34.0, bgh], btn_label, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "400", 0.0)), &format!("{bk}~t0"));
    p.hit(br, "wx:refresh");
    let gy = top + 60.0; // 48 px head + the flex gap
    let gk = format!("{key}>{}", seg("div", &["weatherhealthgrid"], None, 1));
    let tr = tracks(wd, w.sources.len().max(1), p.vw());
    let mut ry = gy;
    for (ri, row) in w.sources.chunks(tr.len()).enumerate() {
        let mut rh = 64.0f64; // MEASURED: 11 + 22 (name) + 3 + 16 (one detail line) + 12
        for (ci, src) in row.iter().enumerate() {
            let inner = wd - 26.0;
            let nl = wrap_text(p, &src.name(), "Libre Franklin", 800, 15.0, inner).len().max(1);
            let dl = wrap_text(p, &src.detail_bits().join(" \u{00b7} "), "Libre Franklin", 400, 13.0, inner).len().max(1);
            rh = rh.max(11.0 + 22.0 * nl as f64 + 3.0 + 16.0 * dl as f64 + 12.0);
            let cls = if src.ok { "ok" } else { "bad" };
            let rk = format!("{gk}>{}", seg("div", &["weatherhealthrow", cls], None, ri * tr.len() + ci));
            let rx = x + tr[..ci].iter().sum::<f64>() + GAP * ci as f64;
            // `.weatherhealthrow.ok{border-color:var(--ctrl-state-ok-border);background:var(--ctrl-state-ok-bg)}`
            // / `.bad{…bad…}` (`information-architecture.css:37-38`); the base row is `--ctrl-fill-quiet`
            // (`:36`) — the port painted `--ctrl-fill`, which is the `.024` the capture does NOT have.
            let (rbg, rbc) = if src.ok {
                (tok.state_ok_bg.as_str(), tok.state_ok_border.as_str())
            } else {
                (tok.state_bad_bg.as_str(), tok.state_bad_border.as_str())
            };
            p.boxy([rx, ry, tr[ci], rh], &style(rbg, "", 1.0, rbc, 14.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &rk);
            let nk = format!("{rk}>{}", seg("div", &["wxhealthname"], None, 0));
            let n_gh = gh(p, 15.0, "800");
            p.run([rx + 13.0, ry + 13.0, tr[ci] - 26.0, n_gh], &src.name(), &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &format!("{nk}~t0"));
            let dk = format!("{rk}>{}", seg("div", &["wxhealthdetail"], None, 1));
            // `.wxhealthdetail` has NO colour rule (`information-architecture.css:40`,
            // `theme-weather.css:98` set only size/opacity) → it inherits the row's `--fg`.
            // `#ctrl .wxhealthdetail{…opacity:.82}` (`theme-weather.css:98`, base
            // `information-architecture.css:40`): the detail div is its own group over its runs —
            // both rows' detail lines are at .82 in the capture (`controldisplayw`), so FX26s enters
            // it around them and the builder composes it.
            let prev = p.op_enter(0.82);
            let mut ly = ry + 35.0;
            for line in wrap_text(p, &src.detail_bits().join(" \u{00b7} "), "Libre Franklin", 400, 13.0, tr[ci] - 26.0) {
                let l_gh = gh(p, 13.0, "400");
                p.run([rx + 13.0, ly, tr[ci] - 26.0, l_gh], &line, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0)), &format!("{dk}~t0"));
                ly += 16.0;
            }
            p.op_restore(prev);
        }
        ry += rh + GAP;
    }
    let grid_bottom = (ry - GAP).max(gy);
    let mut h = grid_bottom - top;
    if w.sources.is_empty() {
        // `ctrlStateCard("info","Source health not cached",…)` replaces the grid (`:47`).
        let card = super::control_disp_ui::state_card(
            p,
            &gk,
            0,
            "info",
            "Source health not cached",
            "Open the forecast once or use Refresh weather to populate provider status.",
            x,
            wd,
            gy,
        );
        h = card - top;
    }
    let _ = &key;
    h
}
