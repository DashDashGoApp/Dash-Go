//! `sidebar_layout_split` — FX31d: the C7c sidebar box model, split into the half that CANNOT read
//! the weather and the half that is nothing but the weather.
//!
//! FX31c memoised the whole sidebar geometry pass on a key that folded the weather's OUTPUT BOXES
//! (`scene_build::geowx`), so a weather arrival that left the boxes alone reused the pass. When the
//! projection is IN (a day rotation, a `.big` digit count, a description that wraps) the whole
//! column was re-laid-out — the C6b agenda tree, its measured title wrap, the clock and the
//! `#agenda`/`#agendalist` rects — although the only boxes weather can move are `#wxnow`, `#wx14`
//! and everything BELOW them (`sidebar_layout` read the weather trees nowhere else). This module
//! keeps that split as a type boundary:
//!
//! * [`SbAbove`] — the weather-free half: the clock/`#agenda`/`#agendalist` geometry (`agenda_ch`,
//!   both clock heights, the flex split) plus the agenda tree and its measured rows. Its inputs are
//!   the viewport, the typography, the events and the dock state; FX31d memoises it on a key with
//!   NO weather input at all.
//! * `WxBoxes` — the one measurement of the two weather content boxes (`sidebar_wx::wxnow_box` +
//!   `wx14_rows`), shared by the projection (`geowx`), the box model and the paints. FX31c
//!   computed these 3-5x per pass (`geowx::sig`, `sidebar_layout` base, the class pass,
//!   `sidebar.rs`); after FX31d a pass measures them exactly once.
//! * [`SbAbove::boxes`] — pure arithmetic that places the column from the two halves. No text is
//!   measured here, so re-placing after an IN projection costs a handful of rects, not a column.
//!
//! `sidebar_layout` (the capture/feed entry point, unchanged in behaviour) is the one-call form of
//! the two: it measures the boxes, derives the above half and places. The dashboard path never
//! calls it — `scene_build::sections` hands both halves in.
use serde_json::Value;

use super::calendar::cal_wrap::Measure;
use super::sidebar_geom::{clock_height, flex_split, js_round, Classes, Rect, SbDockInput, SbFaces, SbSizes, APP_GRID_GAP};
use super::sidebar_wx::{wx14_rows, wxnow_box, Wx14Row, WxnowOut};

/// One rect with its content/scroll heights, as the capture dumps them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Box2 {
    pub r: Rect,
    pub ch: f64,
    pub sh: f64,
}
impl Box2 {
    fn zero() -> Box2 {
        Box2 { r: Rect::default(), ch: 0.0, sh: 0.0 }
    }
    fn of(r: Rect) -> Box2 {
        Box2 { r, ch: r.h, sh: r.h }
    }
}

/// The full sidebar dump; field names mirror the capture keys. `wxnow_kids`/`rows` carry the child
/// rects (relative to `#wxnow` / the `#wx14` row box top-left, as the harness dumps them) — only the
/// one-call [`sidebar_layout`] fills them (the dashboard path keeps them in `SideGeom`, which owns
/// the same boxes, so it never clones the child runs).
#[derive(Clone, Debug, Default)]
pub struct SidebarBoxes {
    pub sidebar: Box2,
    pub clock: Box2,
    pub agenda: Box2,
    pub agendalist: Box2,
    pub weather: Box2,
    pub wxnow: Box2,
    pub wx14: Box2,
    pub wxnow_kids: Vec<(String, Rect)>,
    pub rows: Vec<Wx14Row>,
    pub dock: SbDockInput,
}

/// The two measured weather content boxes of ONE pass: `#wxnow`'s box + child rects and the
/// `#wx14` rows. Pure output of `(trees, SbSizes, SbFaces)` — FX31d's single-compute unit.
pub struct WxBoxes {
    pub now: WxnowOut,
    pub rows: Vec<Wx14Row>,
}

impl WxBoxes {
    /// Measure both boxes once. Same calls, same order, same closures the C7c model has always
    /// made, so the boxes are byte-identical to the pre-FX31d pass.
    pub fn of(sz: &SbSizes, now: &Value, strip: &Value, faces: &SbFaces, m: Measure) -> WxBoxes {
        WxBoxes { now: wxnow_box(sz, now, faces, m), rows: wx14_rows(sz, strip, faces, m) }
    }
    pub fn rows_sum(&self) -> f64 {
        self.rows.iter().map(|r| r.rect.h).sum()
    }
}

/// The weather-FREE half of the column: everything whose box is a function of the viewport, the
/// resolved typography, the events and the dock state, plus the pre-computed pieces the weather
/// half needs (`agenda_ch`, `weather_h`, both clock heights).
pub struct SbAbove {
    pub sz: SbSizes,
    pub vw: f64,
    pub vh: f64,
    pub sw: f64,
    pub col_x: f64,
    pub stacks: crate::render::fontpresets::AreaStacks,
    /// the C6b agenda tree (drives the `#agendalist` rows).
    pub tree: Value,
    pub abox: Vec<crate::layout::calendar::agenda_geom::ABox>,
    /// `#agendalist`'s title line-height (the agenda rows' row pitch).
    pub list_lh: f64,
    /// the agenda flow height (`#agendalist` scrollHeight).
    pub list_sh: f64,
    pub cal: crate::data::caltype::CalType,
    /// `#clock` clientHeight in the two dock states (`#app.fit-stack` uses the strip rule).
    pub clock_plain_ch: f64,
    pub clock_strip_ch: f64,
    /// the class-free clock rect (`dock.clock_scroll`).
    pub base_clock_rect: f64,
    /// `#agenda`'s flex height (`js_round(lu(0.55*vh))`).
    pub agenda_ch: f64,
    /// `js_round` of the `#weather` flex remainder, and its client height (1px border-top).
    pub weather_h: f64,
    pub weather_ch: f64,
    pub sb_key: String,
    pub ag_key: String,
    pub clock_key: String,
    pub list_key: String,
    pub w_key: String,
    pub wxnow_key: String,
    pub wx14_key: String,
}

/// The sidebar's area stacks (`fontPresets` default): the same resolution the geometry pass has
/// always run. Nothing in the box model reads it; it is carried for the column's paint seams.
pub fn default_stacks() -> crate::render::fontpresets::AreaStacks {
    use crate::render::fontpresets::FontSettings;
    FontSettings { font_preset: "default".into(), clock_text_font: Some("default".into()), weather_text_font: Some("default".into()), ..Default::default() }.area_stacks()
}

impl SbAbove {
    /// The geometry-only half (no agenda tree, no keys): what [`sidebar_layout`] needs.
    pub fn geom(sz: &SbSizes, vw: f64, vh: f64, faces: &SbFaces, list_sh: f64) -> SbAbove {
        let (agenda_lu, weather_lu) = flex_split(vh);
        let weather_h = js_round(weather_lu);
        let clock_plain_ch = clock_height(sz, false, faces);
        SbAbove {
            sz: sz.clone(),
            vw,
            vh,
            sw: sz.sw,
            col_x: vw - sz.sw,
            stacks: default_stacks(),
            tree: Value::Null,
            abox: Vec::new(),
            list_lh: 0.0,
            list_sh,
            cal: Default::default(),
            clock_plain_ch,
            clock_strip_ch: clock_height(sz, true, faces),
            base_clock_rect: clock_plain_ch + 1.0,
            agenda_ch: js_round(agenda_lu),
            weather_h,
            weather_ch: weather_h - 1.0, // 1px border-top
            sb_key: String::new(),
            ag_key: String::new(),
            clock_key: String::new(),
            list_key: String::new(),
            w_key: String::new(),
            wxnow_key: String::new(),
            wx14_key: String::new(),
        }
    }

    /// The C7a dock reads, from the class-free layout (only `wxnow_scroll` is weather-derived).
    pub fn dock(&self, wx: &WxBoxes) -> SbDockInput {
        SbDockInput {
            cal_width: self.vw - self.sw - APP_GRID_GAP,
            sidebar_client: self.vh,
            sidebar_scroll: self.vh,
            agenda_client: self.agenda_ch,
            weather_client: self.weather_ch,
            clock_scroll: self.base_clock_rect,
            wxnow_scroll: wx.now.rect.h - 1.0,
        }
    }

    /// Place the column's boxes for `applied`: the above half is fixed, the weather half comes from
    /// this pass's [`WxBoxes`]. Zero measurement — safe to re-run after an IN projection.
    pub fn boxes(&self, wx: &WxBoxes, applied: Classes) -> SidebarBoxes {
        let clock_ch = if applied.stack { self.clock_strip_ch } else { self.clock_plain_ch };
        let clock_rect = clock_ch + 1.0;
        let mut b = SidebarBoxes { dock: self.dock(wx), ..Default::default() };
        if applied.stack {
            // display:contents on #sidebar/#agenda and display:none on #weather/#agendalist/#wx14:
            // WebKit reports 0/0 for all of them; only the full-width clock strip stays laid out.
            b.clock = Box2 { r: Rect { x: 0.0, y: 0.0, w: self.vw, h: clock_rect }, ch: clock_ch, sh: clock_ch };
            return b;
        }
        b.sidebar = Box2::of(Rect { x: 0.0, y: 0.0, w: self.sw, h: self.vh });
        b.clock = Box2 { r: Rect { x: 0.0, y: 0.0, w: self.sw, h: clock_rect }, ch: clock_ch, sh: clock_ch };
        b.agenda = Box2::of(Rect { x: 0.0, y: 0.0, w: self.sw, h: self.agenda_ch });
        let list_h = self.agenda_ch - clock_rect - applied.compact_toggle();
        b.agendalist = Box2 { r: Rect { x: 0.0, y: clock_rect, w: self.sw, h: list_h }, ch: list_h, sh: self.list_sh };
        let weather_h = self.weather_h;
        b.weather = Box2 {
            r: Rect { x: 0.0, y: self.agenda_ch, w: self.sw, h: weather_h },
            ch: self.weather_ch,
            sh: 0.0, // filled below with the content sum
        };
        if applied.weather_hidden() {
            b.weather = Box2::zero(); // #weather{display:none} -> 0/0
            b.wxnow = Box2::zero();
            b.wx14 = Box2::zero();
            return b;
        }
        let toggle = applied.inline_toggle();
        let weather_y = self.agenda_ch + 1.0; // #weather starts after agenda; +1px #weather border-top
        let wxnow_y = weather_y + toggle;
        let wxnow_h = wx.now.rect.h;
        b.wxnow = Box2 { r: Rect { x: self.vw - self.sw, y: wxnow_y, w: self.sw, h: wxnow_h }, ch: wxnow_h - 1.0, sh: wxnow_h - 1.0 };
        if applied.wx14_hidden() {
            b.wx14 = Box2::zero(); // #wx14{display:none} -> 0/0 (its rows are not measured either)
        } else {
            let wx14_h = (self.weather_ch - toggle - wxnow_h).max(0.0);
            // scrollHeight rounds the 1/64-LU row sum to integer px
            b.wx14 = Box2 { r: Rect { x: self.vw - self.sw, y: wxnow_y + wxnow_h, w: self.sw, h: wx14_h }, ch: wx14_h, sh: wx.rows_sum().round() };
        }
        b.weather.sh = (toggle + wxnow_h + b.wx14.ch).max(self.weather_ch);
        b
    }
}

/// One sidebar layout pass, the pre-FX31d entry point: measure the weather boxes, derive the
/// weather-free half, place. `now`/`strip` = the C7b `render_weather` trees built with the
/// day-limit the app had at render time; `agenda_list_scroll` = the C6b agenda flow height
/// (caller: `agenda_boxes`-derived); `applied` = classes at dump time.
///
/// The dashboard path (`scene_build::sidebar`/`sections`) does NOT use this: it measures `WxBoxes`
/// once per pass and hands both halves to `SbAbove::boxes`, so the column's above-half can be
/// memoised without the weather (FX31d).
#[allow(clippy::too_many_arguments)]
pub fn sidebar_layout(
    sz: &SbSizes,
    vw: f64,
    vh: f64,
    now: &Value,
    strip: &Value,
    faces: &SbFaces,
    m: Measure,
    agenda_list_scroll: f64,
    applied: Classes,
) -> SidebarBoxes {
    let wx = WxBoxes::of(sz, now, strip, faces, m);
    let mut b = SbAbove::geom(sz, vw, vh, faces, agenda_list_scroll).boxes(&wx, applied);
    b.wxnow_kids = wx.now.kids;
    b.rows = wx.rows;
    b
}
