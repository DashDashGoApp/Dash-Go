//! F6 — the ONE shared "simple `#pop`" builder every small modal popup uses.
//!
//! 1.5.26 opens all of these through `popupOpenTransaction` (a `#pop` panel rewritten in place,
//! `popup-overlays.js:156-181`); only the mode class and the body differ:
//!
//! | surface | mode | panel | source |
//! |---|---|---|---|
//! | health warnings (4 variants) | `healthwarningpop` | `max-width:560px` | `health-warning-actions.js:58-118` |
//! | managed schedule | `managedschedulepop` | `max-width:560px` | `managed-schedules-popup.js:77-130` |
//! | app-calendar group | `eventpop` | `min(760px,94vw)` | `app-calendar-actions.js:73-196` |
//! | app dialog focus helpers | — | (no paint) | `app-dialog.js:1-19` |
//!
//! So the shell is ported ONCE — head `18px 20px 14px`, a 26 px / 1.25 title, a 46x46 `#popclose`
//! and mono 19 px `#popwhen`; body `18px 24px 24px` at 18 / 1.55 (`popups-alerts-maps.css:11-40`)
//! — plus the three tier re-statements that actually bite: `#pop.healthwarningpop{max-width:560px}`
//! (`:376`), `#pop.managedschedulepop #popbody{max-width:680px}` (`managed-schedules-popup.css:2`,
//! a no-op under the 560 panel) and `#pop.eventpop`'s compact head/body
//! (`event-popup-compact.css:4-13`).
//!
//! Bodies are a block list ([`Block`]) so each popup's own module only spells out its TEXT and
//! BUTTONS. A button carries a caller-chosen `id`; [`SimplePopup::hit`] maps a tap back to it, so a
//! trigger never re-derives a rect.
//!
//! WITNESS: `fixtures/visual/scenes/healthwarn_{1920x1080,1024x600}.json` joined box-for-box by
//! `tests/simple_popups.rs`. The other modes gate on structure + text + hits (no committed capture
//! yet — recorded as KNOWN_OPEN there).
use std::sync::Arc;

use crate::layout::calendar::cal_wrap::MONO_VAR_STACK;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::paint::wrap_lines;
use super::popup_alert::frame_of;
use super::popup_event::SANS;
use super::Builder;
use super::simplepop_blocks::{block_h, paint_block};
use super::simplepop_style::{box_rect, font, four, measure, mk_style, mono_metrics, normal_box, quad, run, Tokens};

/// Which 1.5.26 mode class the popup opens with — it decides width and paddings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Health,
    Managed,
    Group,
}

/// The button variants the three popups use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BtnKind {
    /// `.healthwarning-btn` / `.managed-schedule-button`: panel2, `--line`, 48 px.
    Plain,
    /// `.healthwarning-btn.duration`: accent-tinted.
    Duration,
    /// `.healthwarning-btn.warning-choice`: left-aligned.
    Choice,
    /// `.healthwarning-btn.ghost`: transparent, `--dim`, right-aligned, 108 px min.
    Ghost,
    /// `.managed-schedule-action`: a left-aligned title + detail pair.
    Action,
    /// `.appgroup-open-action`: a full-width accent-outlined button.
    Open,
    /// `.managed-schedule-button.primary`: accent fill, `--onaccent` text.
    Primary,
    /// `.managed-schedule-button.danger`: `--danger` text (the armed skip).
    Danger,
}

/// One body button. `id` is the caller's own tag, surfaced through [`SimplePopup::hit`].
#[derive(Clone, Debug)]
pub struct Btn {
    pub id: u16,
    pub label: String,
    /// The second line of a `.managed-schedule-action`; `None` for a plain button.
    pub detail: Option<String>,
    pub kind: BtnKind,
}

impl Btn {
    pub fn new(id: u16, label: &str) -> Btn {
        Btn { id, label: label.to_string(), detail: None, kind: BtnKind::Plain }
    }
    pub fn kind(mut self, k: BtnKind) -> Btn {
        self.kind = k;
        self
    }
    pub fn detail(mut self, d: &str) -> Btn {
        self.detail = Some(d.to_string());
        self
    }
}

/// The small-text variants of [`Block::Text`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextCls {
    /// `.healthwarning-copy`: 17 / 1.38 `--fg`.
    Copy,
    /// `.managed-schedule-intro`: `margin:0`, `--muted`, 1.42 (a 25 px line box at 17 px).
    Intro,
    /// `.healthwarning-prompt`: mono 13 / 800, `letter-spacing:.05em`, uppercase, `--dim`.
    Prompt,
    /// `.healthwarning-status`: 14 / 1.32 `--dim`, `min-height:1.25em`.
    Status,
    /// `.healthwarning-note`: top rule + 11 px, 14 / 1.35 `--dimmer`.
    Note,
    /// `.appgroup-note`: 16 / 1.35 `--dim`, no margin.
    GroupNote,
    /// `.managed-schedule-subhead`: a bold line at the body's own 18 / 1.55.
    Subhead,
    /// `.appgroup-action-section`: mono 12 / 800 uppercase `--dim`.
    Section,
    /// `.managed-schedule-message`: `.92em`, `min-height:1.25em` -> a 20.68 px box at 18 px.
    Message,
    /// `.healthwarning-device-note`: the selection popup's critical sentence (same box as `Note`).
    DeviceNote,
}

/// One body block, in DOM order.
#[derive(Clone, Debug)]
pub enum Block {
    Text(TextCls, String),
    /// `.managed-schedule-detail`: a panel2 box of label / value / optional note lines.
    Detail { label: String, value: String, note: Option<String> },
    /// `.managed-schedule-custom`: the "Move to a date" label, a date box and its hint.
    Field { value: String, hint: String },
    /// A button grid (`cols` columns, `gap` apart, every button `btn_h` tall).
    Buttons { cols: usize, gap: f64, btn_h: f64, buttons: Vec<Btn> },
    /// `.appgroup-action-row`: a 44 px check column, a title/detail pair and a state line.
    Row(Row),
    /// `.appgroup-item` card (the routines person toggle): a bold title plus a dim detail.
    Card { title: String, detail: String },
    /// A pure spacer for the markup whose gaps are NOT the body's own (`margin-top:6px` on
    /// `.appgroup-action-section`, the outer 10 px grid around a list whose rows sit 8 apart).
    Gap(f64),
}

/// One `.appgroup-action-row`.
#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    pub detail: String,
    pub state: String,
    pub done: bool,
    /// Some(hit id) when the server identified this row enough to act on it, and the checkbox is
    /// therefore a press target. A row painted from a projection that carried no identifier keeps
    /// `None` and paints exactly as before (`app-calendar-actions.js:80-82`: the checkboxes stay
    /// disabled until the server supplies the identifiers).
    pub press: Option<u16>,
}

/// The built overlay: paint items, the panel/close rects and every button's screen box.
pub struct SimplePopup {
    pub items: Vec<Arc<Item>>,
    pub panel: [f64; 4],
    pub close: Option<[f64; 4]>,
    /// `(caller id, screen rect)` in paint order.
    pub hits: Vec<(u16, [f64; 4])>,
    pub boxes: usize,
    pub runs: usize,
}

impl SimplePopup {
    /// The caller id of the button painted at `(x, y)`, if any.
    pub fn hit(&self, x: f64, y: f64) -> Option<u16> {
        self.hits.iter().find(|(_, r)| x >= r[0] && x < r[0] + r[2] && y >= r[1] && y < r[1] + r[3]).map(|(id, _)| *id)
    }
}

/// What the caller spells out: the mode, the head lines and the body blocks.
pub struct Spec {
    pub mode: Mode,
    pub title: String,
    pub when: String,
    pub blocks: Vec<Block>,
}

const TITLE_FS: f64 = 26.0;
const TITLE_LH: f64 = 32.0; // 26 * 1.25 = 32.5 FLOORED
const CLOSE_SIDE: f64 = 46.0;

/// `#pop`'s own box model per mode (`popups-alerts-maps.css:11-40`, `event-popup-compact.css:4-13`).
struct Geom {
    w: f64,
    hpad: f64,
    htop: f64,
    hbot: f64,
    bpad: f64,
    btop: f64,
    bbot: f64,
    title_lh: f64,
    when_fs: f64,
    when_gap: f64,
    /// The body's own block gap: the health/managed wrappers are `gap:14px`, `.appgroup-popup` 10.
    body_gap: f64,
    max_h: f64,
}

fn geometry(mode: Mode, vw: f64, vh: f64) -> Geom {
    match mode {
        Mode::Health => Geom {
            // `width:88%` + `max-width:560px`; under 640 px `width:min(94vw,560px)` (`:376,392`).
            w: if vw <= 640.0 { (0.94 * vw).min(560.0) } else { (0.88 * vw).min(560.0) },
            hpad: 20.0, htop: 18.0, hbot: 14.0, bpad: 24.0, btop: 18.0, bbot: 24.0,
            title_lh: TITLE_LH, when_fs: 19.0, when_gap: 8.0,
            // `.healthwarning-popup{display:flex;flex-direction:column;gap:14px}` (`:377`).
            body_gap: 14.0, max_h: 0.82 * vh,
        },
        Mode::Managed => Geom {
            w: (0.88 * vw).min(560.0),
            hpad: 20.0, htop: 18.0, hbot: 14.0, bpad: 24.0, btop: 18.0, bbot: 24.0,
            title_lh: TITLE_LH, when_fs: 19.0, when_gap: 8.0,
            // `.managed-schedule-popup{display:grid;gap:14px}` (`managed-schedules-popup.css:3`).
            body_gap: 14.0, max_h: 0.82 * vh,
        },
        Mode::Group => Geom {
            // `#pop.eventpop{max-width:min(760px,94vw);width:min(94vw,760px)}` (`:4-7`).
            w: (0.94 * vw).min(760.0),
            hpad: 18.0, htop: 14.0, hbot: 12.0, bpad: 18.0, btop: 12.0, bbot: 16.0,
            title_lh: ((0.031 * vw).clamp(22.0, 30.0) * 1.16).floor(),
            when_fs: (0.0215 * vw).clamp(16.0, 19.0), when_gap: 7.0,
            // `#pop.eventpop .appgroup-action-list{display:grid;gap:8px}` (`calendar.css:720`); the
            // outer `.appgroup-popup`'s 10 px gap arrives as `Block::Gap(2)` (`calendar.css:688`).
            body_gap: 8.0, max_h: vh - 24.0,
        },
    }
}

fn title_fs(mode: Mode, vw: f64) -> f64 {
    match mode {
        Mode::Group => (0.031 * vw).clamp(22.0, 30.0),
        _ => TITLE_FS,
    }
}

/// Build one simple popup.
pub fn build(spec: &Spec, table: &StyleTable, base: &Scene, rp: &mut Replay) -> SimplePopup {
    let (vw, vh, body_root) = frame_of(base, table);
    let g = geometry(spec.mode, vw, vh);
    let tk = Tokens::of(table);
    // `#popbody`'s content box: the panel's 2 px borders and the body padding, minus the 2 px the
    // captured `.appgroup-action-row` boxes sit inside the section's own inline size.
    let inner_w = g.w - 2.0 - 2.0 * g.bpad - if spec.mode == Mode::Group { 2.0 } else { 0.0 };
    let tfs = title_fs(spec.mode, vw);
    let title_avail = (g.w - 2.0 - 2.0 * g.hpad - CLOSE_SIDE - 16.0).max(40.0);
    let mut title = wrap_lines(&spec.title, title_avail, &mut |s| measure(rp, s, SANS, 700, tfs));
    if title.is_empty() {
        title.push(spec.title.clone());
    }
    let top_h = (title.len() as f64 * g.title_lh).max(CLOSE_SIDE - 4.0);
    // `#pop.eventpop #popwhen{line-height:1.28}` is an EXPLICIT line-height -> a floored whole-px
    // box (19 * 1.28 -> 24); every other mode leaves `normal`, i.e. ascent+descent+gap of the face.
    let when_lh = if spec.mode == Mode::Group { (g.when_fs * 1.28).floor() } else { normal_box(mono_metrics(rp, g.when_fs)) };
    let head_h = g.htop + top_h + g.when_gap + when_lh + g.hbot + 1.0;
    let heights: Vec<f64> = spec.blocks.iter().map(|blk| block_h(blk, inner_w, rp)).collect();
    // The body's own offsets, computed ONCE (paint and the panel's height use the same numbers):
    // every block takes the body gap plus the previous `Gap`'s extra, and a `Gap` takes nothing.
    let mut body_h = 0.0;
    {
        let mut extra = 0.0f64;
        for (i, h) in heights.iter().enumerate() {
            if i > 0 {
                body_h += match spec.blocks[i] {
                    Block::Gap(_) => 0.0,
                    _ => g.body_gap + extra,
                };
            }
            extra = match spec.blocks[i] {
                Block::Gap(v) => v,
                _ => 0.0,
            };
            body_h += h;
        }
    }
    let total_h = (2.0 + head_h + g.btop + body_h + g.bbot).min(g.max_h).max(0.0);
    let panel_x = (vw - g.w) * 0.5;
    let panel_y = (vh - total_h) * 0.5;

    let mut b = Builder::new(vw, vh);
    let pop = format!("{body_root}>{}", seg("div", &["show"], Some("scrim"), 7));
    let mode_cls = match spec.mode {
        Mode::Health => "healthwarningpop",
        Mode::Managed => "managedschedulepop",
        Mode::Group => "eventpop",
    };
    let panel = format!("{pop}>{}", seg("div", &[mode_cls], Some("pop"), 0));
    let plain = font(MONO_VAR_STACK, 17.0, "400", 17.0);
    b.push_box([0.0, 0.0, vw, vh], &mk_style(tk.lt.scrim(), [0.0; 4], four(""), [0.0; 4], "", plain.clone()), &pop);
    b.push_box([panel_x, panel_y, g.w, total_h], &mk_style(&tk.panel, [1.0; 4], four(&tk.line), [14.0; 4], tk.lt.pop_shadow(), plain.clone()), &panel);

    b.push_clip([panel_x + 1.0, panel_y + 1.0, g.w - 2.0, total_h - 2.0]);
    let head = format!("{panel}>{}", seg("div", &[], Some("pophead"), 0));
    let head_y = panel_y + 1.0;
    b.push_box([panel_x + 1.0, head_y, g.w - 2.0, head_h], &mk_style(&tk.panel, [0.0, 0.0, 1.0, 0.0], quad("", "", &tk.line_soft, ""), [0.0; 4], tk.lt.head_shadow(), plain.clone()), &head);
    let top = format!("{head}>{}", seg("div", &[], Some("poptop"), 0));
    let text_x = panel_x + 1.0 + g.hpad;
    for (i, line) in title.iter().enumerate() {
        let key = format!("{top}>{}~t{i}", seg("div", &[], Some("poptitle"), 0));
        run(&mut b, &key, &tk.fg, SANS, tfs, 700, g.title_lh, text_x, head_y + g.htop + i as f64 * g.title_lh, line, rp);
    }
    let close = format!("{top}>{}", seg("button", &[], Some("popclose"), 0));
    let close_r = [panel_x + g.w - 1.0 - g.hpad - CLOSE_SIDE + 4.0, head_y + g.htop - 4.0, CLOSE_SIDE, CLOSE_SIDE];
    let close_bg = tk.lt.close_bg();
    let close_line = tk.lt.child_border(&tk.line_soft);
    b.push_box(close_r, &mk_style(&close_bg, [1.0; 4], four(&close_line), [999.0; 4], "", plain.clone()), &close);
    run(&mut b, &format!("{close}~t0"), &tk.dim, "Sans", 22.0, 400, 22.0, close_r[0] + 14.0, close_r[1] + 12.0, "\u{d7}", rp);
    // `#popwhen`: mono 19 px, `margin-top:8px` (`popups-alerts-maps.css:36`; `eventpop` re-states 7).
    // The managed popup supplies `when` through `eventPopupWhen` (a `span.wstart` fragment,
    // `event-popup.js:2-12`); every other surface sets the div's text directly.
    let when_key = if spec.mode == Mode::Managed {
        format!("{head}>{}>{}~t0", seg("div", &[], Some("popwhen"), 1), seg("span", &["wstart"], None, 0))
    } else {
        format!("{head}>{}~t0", seg("div", &[], Some("popwhen"), 1))
    };
    let when_y = head_y + g.htop + top_h + g.when_gap;
    if !spec.when.is_empty() {
        run(&mut b, &when_key, &tk.dim, MONO_VAR_STACK, g.when_fs, 400, when_lh, text_x, when_y, &spec.when, rp);
    }
    b.pop_clip();

    b.push_clip([panel_x + 1.0, head_y + head_h, g.w - 2.0, (total_h - 2.0 - head_h).max(0.0)]);
    let body_key = format!("{panel}>{}", seg("div", &[], Some("popbody"), 1));
    // The body's OWN wrapper element (`.healthwarning-popup`, `.managed-schedule-popup`,
    // `section.appgroup-popup.appgroup-action-popup`) and, for the group surface, the
    // `.appgroup-action-list` the rows and the `Completed` caption live inside.
    let wrap_seg = match spec.mode {
        Mode::Health => seg("div", &["healthwarning-popup"], None, 0),
        Mode::Managed => seg("div", &["managed-schedule-popup"], None, 0),
        Mode::Group => seg("section", &["appgroup-popup", "appgroup-action-popup"], None, 0),
    };
    let wrap_key = format!("{body_key}>{wrap_seg}");
    let list_key = format!("{wrap_key}>{}", seg("div", &["appgroup-action-list"], None, 0));
    let ox = panel_x + 1.0 + g.bpad;
    let mut y = head_y + head_h + g.btop;
    let mut hits = Vec::new();
    let mut extra = 0.0f64;
    for (i, blk) in spec.blocks.iter().enumerate() {
        if i > 0 {
            // A `Gap` ADDS to the body's own gap (the real markup nests an 8 px list inside a
            // 10 px grid, and `.appgroup-action-section` carries a 6 px `margin-top`); the Gap
            // block itself takes no gap of its own.
            y += match blk {
                Block::Gap(_) => 0.0,
                _ => g.body_gap + extra,
            };
        }
        extra = match blk {
            Block::Gap(v) => *v,
            _ => 0.0,
        };
        let parent = match blk {
            Block::Row(_) | Block::Text(TextCls::Section, _) => &list_key,
            _ => &wrap_key,
        };
        paint_block(&mut b, blk, &tk, parent, i, ox, y, inner_w, heights[i], &mut hits, rp);
        y += heights[i];
    }
    b.pop_clip();

    let items = b.into_items();
    let boxes = items.iter().filter(|i| matches!(i.kind, Kind::Box(_))).count();
    let runs = items.len() - boxes;
    let panel = box_rect(&items, &format!("div.{mode_cls}#pop[0]")).unwrap_or([panel_x, panel_y, g.w, total_h]);
    SimplePopup { close: box_rect(&items, "button#popclose[0]"), items, panel, hits, boxes, runs }
}
