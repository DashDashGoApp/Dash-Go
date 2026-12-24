//! F22a — the native Dashboard Control CONSOLE: scrim, panel, head, tab rail, the six pages and
//! the in-panel PIN gate, painted as one display list.
//!
//! Geometry is quoted from the frozen CSS (tag v1.5.26); the bundle order decides which rule wins.
//! `dashboard/control-overlay.css` and `dashboard/control-status-maintenance.css` are in the
//! `dashboard` bundle, then the `control` bundle appends `control/layout.css` LAST
//! (`app/ui/css/bundle.manifest.json`), so layout.css is the final word on the shell:
//! * root `#ctrl` — `position:fixed;inset:0;background:rgba(0,0,0,0.6)` (`control-overlay.css:4-7`);
//!   `.show{display:flex;align-items:center;justify-content:center;padding:18px}` (`layout.css:13-18`),
//!   `padding:24px` at >=1280 (`:40-41`), `10px` at <=760 (`:92`).
//! * panel `#ctrlpanel` — `width:min(1180px,calc(100vw - 56px)); height:min(920px,calc(100vh - 44px));
//!   min-height:min(700px,calc(100vh - 44px)); display:flex; flex-direction:column; overflow:hidden`
//!   (`layout.css:19-30`); >=1280 width becomes `min(1480px,calc(100vw - 96px))` (`:42`); <=760
//!   `width:min(980px,96vw); height:90vh` (`:93-98`). Radius 14 + 1px border from
//!   `control-overlay.css:9-12`; `padding:24px 28px 26px`, the gradient and the
//!   `0 18px 55px rgba(0,0,0,.52)` shadow from `control-status-maintenance.css:4`.
//! * head `.ctrlhead` — `display:flex;align-items:flex-start;justify-content:space-between;gap:18px;
//!   margin:0 0 10px` (`control-status-maintenance.css:2`); `h2{font-size:24px;margin:0 0 6px}`
//!   (`control-overlay.css:16`); `.ctrlsubtitle{font-size:14px;line-height:1.35;margin-top:3px;
//!   color:var(--dimmer)}` (`control-status-maintenance.css:3`); `#ctrlclose{min-width:48px;
//!   min-height:52px;border-radius:999px;border:1px solid var(--line-soft);
//!   background:rgba(255,255,255,0.055);color:var(--dim);font-size:24px}` (`control-overlay.css:18-25`).
//! * `#ctrlmsg{margin:10px 0 4px;padding:8px 10px;border:1px solid transparent;border-radius:10px;
//!   background:rgba(0,0,0,0.18);font-size:15px;min-height:1.2em}` and `#ctrlmsg:empty{padding:0;
//!   border:0;margin:0;min-height:0}` (`control-status-maintenance.css:5-6`) — an empty message has
//!   NO box.
//! * tab rail `#ctrl .ctrltabs` — `display:grid;grid-template-columns:repeat(6,minmax(0,1fr));
//!   gap:8px;margin:12px 0 8px;padding:8px;border:1px solid var(--line-soft);border-radius:14px;
//!   background:var(--ctrl-fill)` (`layout.css:138-149`); buttons `min-height:52px;padding:8px 12px;
//!   border-radius:10px;font-size:15px;font-weight:800` (`:150-160`); the selected one gets
//!   `background:var(--ctrl-accent-bg);border-color:var(--ctrl-accent-border)` (`consistency.css:9-19`).
//!   <=1100 => 3 columns, <=760 => 2 (`layout.css:264-269`).
//! * page `#ctrlmain .ctrlpage.show[data-scroll-policy]` — `flex:1 1 auto;overflow-y:auto;
//!   padding-right:4px;padding-left:14px;scrollbar-gutter:stable` (`layout.css:62-78`), i.e. the
//!   CONTENT column is `width - 14 - 4 - 10` (the 10 px is `::-webkit-scrollbar{width:10px}`,
//!   `:82`). This painter is that scroller.
//! * section `details.ctrlsec` — `border:1px solid var(--line-soft);border-radius:14px;margin:12px 0;
//!   background:var(--ctrl-fill)` (`control-status-maintenance.css:7`); `summary{min-height:52px;
//!   display:flex;align-items:center;justify-content:space-between;padding:14px 16px;font-size:14px;
//!   letter-spacing:.07em;text-transform:uppercase;font-weight:700}` (`layout.css:115-119`); body
//!   `padding:0 16px 16px` (`control-status-maintenance.css:9`).
//!
//! The Overview cards and the PIN pad live in `control_overview.rs` (400-line guard). The five
//! non-Overview pages paint a labelled native placeholder card — this chunk's stated scope.
use std::sync::Arc;

use crate::kiosk::apps::control::Tab;
use crate::render::Replay;

use super::keys::seg;
use super::Builder;

pub use super::control_painter::*;


/// What the console paints for one frame.
pub struct ControlSpec<'a> {
    /// The dashboard theme the console must paint in (`DashboardData::theme`, the same slug
    /// `applyTheme` writes to `html[data-theme]`). The shell's colours come from its palette
    /// (`--ctrl-*`); `basic` is the 1.5.26 `:root` fallback and an unknown slug resolves to it.
    pub theme: &'a str,
    pub tab: Tab,
    pub locked: bool,
    pub status: Option<&'a crate::data::control_api::StatusModel>,
    pub doctor: Option<&'a crate::data::control_api::DoctorModel>,
    pub msg: &'a str,
    pub pin_notice: &'a str,
    /// `#ctrlpin .dots`' digits (`"—"` at zero).
    pub pad_display: &'a str,
    pub more_open: bool,
    /// FX108: the Display page's `Cache details` disclosure (`details.mapcachedetails`).
    pub mapcache_details_open: bool,
    /// The health card's right-aligned stamp, pre-formatted (`fmtDateTime(checkedAt*1000)`).
    pub doctor_stamp: &'a str,
    /// `body.ctrl-lite`'s tier (`control-lifecycle.js:43`) — also changes the card fill
    /// (`body.ctrl-lite #ctrl .ctrlsec{background:var(--ctrl-fill-quiet)}`, `lite-performance.css:44-49`).
    pub profile: &'a str,
    /// The three Display cards' models; `None` = a card that never opened (no body).
    pub display: Option<&'a super::control_display::DisplayModel<'a>>,
    pub content: Option<&'a super::control_content::ContentModel<'a>>,
    /// `GET /api/calendars/manage` — `None` keeps section 1's body empty, exactly what the lazy
    /// loader paints before a card's first toggle.
    pub cal: Option<&'a crate::data::calendars_api::Manage>,
    /// `GET /api/moon/status` for the Moon card (`None` until its first open).
    pub cal_moon: Option<&'a crate::data::calstatus::MoonStatus>,
    /// `GET /api/cache/status` for the Event cache card.
    pub cal_cache: Option<&'a crate::data::calstatus::CacheStatus>,
    /// `GET /api/household-schedules` for the Household Schedules card.
    pub cal_sched: Option<&'a crate::data::hsc::Schedules>,
    /// F22n: the Household Schedules rule editor (`hscEditRule`); `Some` replaces the card's body.
    pub hsc_edit: Option<&'a super::control_hscedit::EditorView<'a>>,
    /// `GET /api/cache/status` folded into the Calendar source health card.
    pub cal_health: Option<&'a crate::data::calhealth::Health>,
    /// F22k: `GET /api/calendars`; `Some` = the `#pop.calendarconfirm` popup is OPEN (`control-calendars.js:307`).
    pub calvis: Option<&'a crate::data::calvis::CalVis>,
    /// The page's own scroll offset (`#ctrlmain .ctrlpage.show` scrollTop).
    pub scroll: f64,
    /// The console's wall clock (`Date.now()`), for the cards' `ago()`/mute strings.
    pub now_ms: i64,
    /// The viewport — the only thing the cards' `@media (min-width:1280px)` rules need.
    pub vp: (f64, f64),
    /// `GET /api/weather` for the Weather & alerts card (`None` until its first open).
    pub weather: Option<&'a crate::data::display_api::WeatherAlerts>,
    /// `GET /api/maps/status` for the Event maps & cache card.
    pub maps: Option<&'a crate::data::display_api::MapCache>,
    /// The settings document the Display cards read (`CONFIG`/`SETTINGS` in 1.5.26).
    pub settings: Option<&'a crate::data::model::Settings>,
    /// `ctrlMutedAlertLabel`'s `Muted until <time>` title, pre-formatted by the caller (it needs the
    /// zone); empty = not muted.
    pub muted_label: &'a str,
    /// The System page's four lazy models + the output consoles (`None` = a card that never opened).
    pub system: Option<&'a super::control_system::SystemView<'a>>,
    /// The inline time editor's open field (`"displaySleepOff"`/`"displaySleepOn"`), `None` = shut.
    pub time_edit: Option<&'a str>,
    /// `#ctrlscreensettings`' live `HH:MM` field text while the editor is open.
    pub time_value: &'a str,
    /// F22j: the Settings page's five lazy models + its open/confirm state (one field, so a union
    /// merge with the parallel Calendars/Messages pages stays cheap).
    pub settings_page: Option<&'a super::control_set::SettingsView<'a>>,
    pub ui: &'a crate::kiosk::apps::control_ui::Ui,
}

pub(crate) use super::control_style::{font, fr_tracks, lh_explicit, lh_normal, style};

/// `#ctrlpanel`'s rect for `vp`: `width:min(1180px,calc(100vw - 56px))`, `min(1480px,calc(100vw - 96px))`
/// at >=1280, `min(980px,96vw)`/`90vh` at <=760 (`layout.css:19-42,93-98`), centred by the flex root.
/// Shared with the halo prewarm (`render::warm`), which must build the SAME box the open will.
pub fn panel_rect(vp: (f64, f64)) -> [f64; 4] {
    let (vw, vh) = vp;
    let (pw, ph) = if vw <= 760.0 {
        ((980.0f64).min(vw * 0.96), vh * 0.9)
    } else if vw >= 1280.0 {
        ((1480.0f64).min(vw - 96.0), (920.0f64).min(vh - 44.0).max((700.0f64).min(vh - 44.0)))
    } else {
        ((1180.0f64).min(vw - 56.0), (920.0f64).min(vh - 44.0).max((700.0f64).min(vh - 44.0)))
    };
    [(vw - pw) / 2.0, (vh - ph) / 2.0, pw, ph]
}

/// Build the console for `vp`.
/// `_profile` is the caller's profile NAME, kept for provenance only: D52 paints the console on the
/// Balanced (base) tier on every device, so no name reaches a paint decision (`tier::is_lite`).
pub fn build(spec: &ControlSpec, vp: (f64, f64), _profile: &str, rp: &mut Replay) -> ControlBuild {
    let (vw, vh) = vp;
    // F25-2: the shell's colours come from the ACTIVE theme's palette (the RAW one — `--ctrl-*` mixes
    // keep the declared alpha, see docs/Dash-Go_2.0.0_Theming.md), resolved once per build.
    // FX43: one `Arc` for the whole build — every page's `p.t.clone()` is a refcount bump.
    let shell = Arc::new(super::control_shell_tokens::shell_tokens(&crate::visual::palette::Palette::from_theme(spec.theme), spec.theme));
    let mut p = Painter { t: shell.clone(), b: Builder::new(vw, vh), rp, keys: Vec::new(), hits: Vec::new(), cards: Vec::new(), runs: Vec::new(), dry: false, inert: false, clip: None, page_hits: Default::default(), wrap_memo: std::collections::HashMap::new(), scratch: None };
    let root = root_key();
    // `.pinlocked` is on `#ctrlpanel` itself while the pad owns the panel (`showPinLock`,
    // `control-location-lock.js:293`: `panel.classList.add("pinlocked")`), so the owner key is the
    // captured `div.pinlocked#ctrlpanel[0]`.
    let pcls: &[&str] = if spec.locked { &["pinlocked"] } else { &[] };
    let panel_key = format!("{root}>{}", seg("div", pcls, Some("ctrlpanel"), 0));

    // `#ctrl` itself: the scrim covers the whole viewport (`inset:0`).
    // `#ctrl{background:rgba(0,0,0,0.6)}` (`control-overlay.css:5`) — the scrim itself is theme-inert;
    // its border is 0 px, so the `currentColor` WebKit reports there is the panel's `--fg`.
    p.boxy([0.0, 0.0, vw, vh], &style(SCRIM, "", 0.0, &shell.fg, 0.0, "", &shell.fg, font("Libre Franklin", 18.0, "400", 0.0)), &root);

    // `#ctrlpanel` — width/height per media tier (`layout.css:19-42,93-98`).
    let panel = panel_rect(vp);
    // `#ctrlpanel{background:var(--bg);border:1px solid var(--line)}` — `theme-weather.css:12-17`,
    // the LAST word on the panel's paint: `control-lazy-loader.js:25` appends the control bundle to
    // `<head>` after the dashboard bundle, and `theme-weather.css` is 12th of its 19 files (only
    // `layout.css`, last, follows it — and that one owns width/height/flex, never background).
    // The gradient and the halo in `dashboard/control-status-maintenance.css:4`
    // (`background:linear-gradient(180deg,rgba(255,255,255,0.035),rgba(255,255,255,0.015)),var(--bg);
    // box-shadow:0 18px 55px rgba(0,0,0,0.52)`) are 1.5.26's own literals and stay theme-inert.
    //
    // FX26j: the GRADIENT is dead CSS at BOTH tiers, so it is never painted. `theme-weather.css:12-17`
    // re-declares the `background` SHORTHAND (`#ctrlpanel,body.ctrl-lite #ctrlpanel{background:
    // var(--bg);…}`), and a shorthand resets `background-image`; the balanced capture
    // `fixtures/visual/scenes/control_1024x600.json` carries `div#ctrlpanel` as `bg rgb(10,10,13)`
    // with NO `bgi` key, and every lite capture the same. FX26b painted it for the full tier from the
    // (unreachable) `control-status-maintenance.css:4` rule, which made the console read as a raised
    // card on every tier.
    //
    // The SHADOW is the base halo `sh: rgba(0, 0, 0, 0.52) 0px 18px 55px 0px` (both balanced
    // captures carry it; the `body.ctrl-lite #ctrlpanel{box-shadow:none}` twin at
    // `lite-performance.css:39` / `control-theme-actions-lite.css:68` went with the tier, D52).
    let panel_st = style(&shell.bg, "", 1.0, &shell.line, 14.0, PANEL_SHADOW, &shell.fg, font("Libre Franklin", 18.0, "400", 0.0));
    p.boxy(panel, &panel_st, &panel_key);
    p.b.push_clip(panel);

    // padding 24px 28px 26px inside the 1px border.
    let (pad_x, pad_t, pad_b) = (28.0, 24.0, 26.0);
    let cx = panel[0] + 1.0 + pad_x;
    let cw = panel[2] - 2.0 - 2.0 * pad_x;
    let inner_bottom = panel[1] + panel[3] - 1.0 - pad_b;

    if spec.locked {
        // `.pinlocked` hides the head and the message and centres `#ctrlpin` in the panel
        // (`console-shell-tabs.css:76-80`); `#ctrlmain` is `hidden` (`setCtrlMainVisible(false)`).
        let h = super::control_pin::pin_pad(&mut p, spec, [cx, panel[1] + 1.0 + pad_t, cw, inner_bottom - panel[1] - pad_t], &panel_key);
        let _ = h;
        let keys = p.keys;
        let hits = p.hits;
        let cards = p.cards;
        let runs = p.runs;
        p.b.pop_clip();
        return ControlBuild { items: p.b.into_items(), panel, close: None, page: panel, content_h: 0.0, hits, keys, cards, runs, page_hits: p.page_hits, thumb: None };
    }

    let frame = super::cx::shell::paint(&mut p, spec, panel, &panel_key);
    p.b.pop_clip();
    if let Some(v) = spec.calvis { super::control_calconfirm::paint(&mut p, v, vw, vh); }
    // FX66-2: the People inbox-PIN keypad is a `position:fixed;inset:0` overlay too (`z-index:10050`).
    if let Some(view) = spec.settings_page.and_then(|s| s.pin_form).and_then(|f| f.keypad_view()) {
        super::control_set_person::keypad(&mut p, &view, vw, vh);
    }
    // `scrollHeight` of the page: its content bottom measured from the page's own top.
    let (page, content_h) = (frame.page, frame.content_h);
    super::control_scrollthumb::paint(&mut p, page, content_h, spec.scroll, &format!("{panel_key}>cx-page::-webkit-scrollbar-thumb"));
    let thumb = super::control_scrollthumb::geom(page, content_h);
    let keys = p.keys;
    let hits = p.hits;
    let cards = p.cards;
    let runs = p.runs;
    ControlBuild { items: p.b.into_items(), panel, close: Some(frame.close), page, content_h, hits, keys, cards, runs, page_hits: p.page_hits, thumb }
}
