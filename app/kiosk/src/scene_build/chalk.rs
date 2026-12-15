//! F17 — the CHALKBOARD surface (`app/ui/chalkboard.js` + `chalkboard.css` at tag v1.5.26), painted
//! 1:1 in its own root `div#chalkboard` (1.5.26 creates the root in JS and appends it to `body`,
//! `chalkboard.js:42,55`, so there is no shell around it):
//!
//! * `.cb-head` (`:4`): the `Chalkboard` title, its `#cbboardstate` pill, then — RIGHT-aligned by the
//!   title's `margin-right:auto` — `.cb-tools` (six `cb-btn`), `.cb-colors` (six 44 px swatches),
//!   `↶ Undo`, `↷ Redo` and the `×` close. `@media(max-width:1600px)` wraps that into three rows
//!   (`:11`); the numbers live in `chalk_layout`, gated against `fixtures/visual/scenes/chalk_*`.
//! * `.cb-board` (`:7`): one `svg#cbsvg` at the board's own size, `viewBox 0 0 W H`, with the four
//!   band groups `#cb-persistent`/`#cb-band-0..2` in that order (`chalkboard.js:50`); every stroke is
//!   a `<polyline points="x,y …">` in BOARD coordinates with
//!   `stroke-linecap:round;stroke-linejoin:round` (`makeStrokeNode`, `:108`), highlighter adds
//!   `opacity:0.32` (`:108`), and the band group carries the fade bucket's opacity (`.cb-band-1
//!   {.65}` / `.cb-band-2{.38}`, `:7`). The stroke being drawn sits in the same groups — 1.5.26 draws
//!   it on `#cblive` canvas (`:119`) and commits the polyline on `up` (`:127`).
//! * `.cb-foot` (`:8`): `Board` label, the `.cb-board-pick` pill (`Dark`/`Light`), `Clear temp`,
//!   `Clear all`, the `.cb-actions` confirm bar when it is up, and the right-aligned `#cbstatus`.
//!
//! Colours are the default theme's resolved `--fg`/`--dim`/`--line`/`--bg`/`--panel`/`--card`.
use std::sync::Arc;

use crate::render::scene::Item;
use crate::render::Replay;

use crate::kiosk::apps::chalk::{paint_color_themed, Chalk, SOFT, TOOLS};
use super::chalk_layout::{self, run_w, ChalkGeom, Tier, ACT_FS};
use super::app_theme::Colors;
use super::chorewheel_kit::{font, run, style};
use super::hit::Hit;
use super::keys::seg;
use super::{Builder, Rect};


pub struct ChalkBody {
    pub items: Vec<Arc<Item>>,
    pub hits: Vec<Hit>,
    /// Text runs for the capture gate: `(owner, pen x, line-box top)`.
    pub runs: Vec<(String, f64, f64)>,
    /// `#cbboard` in screen px — the pointer-drag clamp (`pt()`, `chalkboard.js:65`).
    pub board: Rect,
    pub geom: ChalkGeom,
}

/// One surface build. `profile` selects the owner key's document class (D52: always the Balanced
/// `html[0]` root now; the `div.lite#chalkboard` class is gone).
pub fn build(app: &Chalk, vw: f64, vh: f64, profile: &str, rp: &mut Replay) -> ChalkBody {
    build_themed(app, vw, vh, profile, "basic", rp)
}

/// [`build`] painting the ACTIVE theme: `chalkboard.css` is entirely `var(--bg --panel --card --fg
/// --dim --line --accent --today)`, so every colour below comes from the palette and `basic`
/// reproduces the pre-F25 paint byte for byte.
pub fn build_themed(app: &Chalk, vw: f64, vh: f64, profile: &str, theme: &str, rp: &mut Replay) -> ChalkBody {
    let c = Colors::of(theme);
    let C = c.strs();
    let row = action_row(app);
    let row_labels: Vec<&str> = row.as_ref().map(|r| r.buttons.iter().map(|b| b.0.as_str()).collect()).unwrap_or_default();
    let g = chalk_layout::geom_row(vw, vh, row.as_ref().map(|r| (r.label.as_str(), row_labels.as_slice())), rp);
    let mut b = Builder::new(vw, vh);
    let board = g.board;
    let mut out = ChalkBody { items: Vec::new(), hits: Vec::new(), runs: Vec::new(), board, geom: g.clone() };

    let html = crate::tier::root_class(profile);
    // D52: one tier — the `div.lite#chalkboard` class (and its 0.6 px fill outline) is gone.
    let root_classes: &[&str] = &["show"];
    let root = format!("{html}>body[0]>{}", seg("div", root_classes, Some("chalkboard"), 17));
    let panel = format!("{root}>{}", seg("section", &["cb-panel"], None, 0));
    let head = format!("{panel}>{}", seg("div", &["cb-head"], None, 0));
    let foot = format!("{panel}>{}", seg("div", &["cb-foot"], None, 2));
    let board_key = format!("{panel}>{}", seg("div", &["cb-board", if app.board == "light" { "light" } else { "dark" }], Some("cbboard"), 1));

    // ---- root / panel / head -----------------------------------------------------------------
    b.push_box(g.root, &style(C.bg, 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400")), &root);
    let rad = if matches!(g.tier, Tier::Small | Tier::Tiny) { 18.0 } else { 24.0 };
    let mut panel_st = style(C.bg, 1.0, C.line, rad, C.fg, font("Libre Franklin", 16.0, "400"));
    panel_st.background_image = format!("linear-gradient({0}, {0}), none", C.panel);
    panel_st.box_shadow = "rgba(0, 0, 0, 0.45) 0px 0px 0px 1px".into();
    b.push_box(g.panel, &panel_st, &panel);
    b.push_clip(g.panel);
    let mut head_st = style(C.panel, 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400"));
    head_st.border_width = [0.0, 0.0, 1.0, 0.0];
    head_st.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
    b.push_box(g.head, &head_st, &head);

    // The title (h2) and the board-state pill, whose <i> dot and <b> text are children of the h2.
    let h2 = seg("h2", &["cb-title"], Some("chalkboard-title"), 0);
    let title_st = style("transparent", 0.0, C.line, 0.0, C.fg, font("Libre Franklin", g.title_fs, "850"));
    // The h2's line box is centred in the head's row (`align-items:center`), which is what puts the
    // 22 px title's glyph top at 41.5 in the 47 px row.
    let title_box = [g.title[0], g.title[1] + (g.title[3] - g.title_lh) / 2.0, g.title[2], g.title_lh];
    run(&mut b, rp, &mut out.runs, &format!("{head}>{h2}>{}~t0", seg("span", &[], None, 0)), &title_st, title_box, g.title_lh, "Chalkboard", false);
    let pill_key = format!("{head}>{h2}>{}", seg("span", &["cb-board-state"], Some("cbboardstate"), 1));
    let mut pill_st = style(C.card, 1.0, C.line, 999.0, C.dim, font("Libre Franklin", 13.0, "400"));
    if !app.persist { pill_st.border_style = std::array::from_fn(|_| "dashed".into()); }
    b.push_box(g.pill, &pill_st, &pill_key);
    let dot_st = style(if app.board == "light" { C.card } else { C.bg }, 2.0, C.line, 999.0, C.dim, font("Libre Franklin", 13.0, "400"));
    b.push_box(g.pill_dot, &dot_st, &format!("{pill_key}>{}", seg("i", &[], None, 0)));
    let b_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 13.0, "900"));
    let state = format!("{} board{}", if app.board == "light" { "Light" } else { "Dark" }, if app.persist { "" } else { " \u{00b7} temporary" });
    run(&mut b, rp, &mut out.runs, &format!("{pill_key}>{}~t0", seg("b", &[], None, 0)), &b_st, g.pill_text, g.pill_fs, &state, false);

    // Tools + colours: a right-aligned run on the wide tier, the grid rows below 1600. A button's
    // box is its run + `2*pad + 2*border` wide, so on the wide tier the run's pen is the box's
    // content origin; in the wrapped tier the tools stretch to their grid track and the label CENTRES.
    let (tool_fs, tool_lh): (f64, f64) = if matches!(g.tier, Tier::Small | Tier::Tiny) { (14.0, 16.0) } else { (15.0, 17.0) };
    for (i, (id, label)) in TOOLS.iter().enumerate() {
        let on = app.tool == *id;
        let st = style(if on { C.panel } else { C.card }, 1.0, if on { C.accent } else { C.line }, if matches!(g.tier, Tier::Small | Tier::Tiny) { 12.0 } else { 14.0 }, if on { C.accent } else { C.fg }, font("Libre Franklin", tool_fs, "800"));
        let k = button_key(&head, "div", &["cb-tools"], 0, "button", &["cb-btn"], i, on);
        let r = g.tool[i];
        b.push_box(r, &st, &k);
        let ty = r[1] + (r[3] - tool_lh) / 2.0;
        let tx = centre_x(rp, r, label, 800, tool_fs);
        run(&mut b, rp, &mut out.runs, &format!("{k}~t0"), &st, [tx, ty, r[2], tool_lh], tool_lh, label, false);
        out.hits.push(Hit::new(r, format!("tool:{id}")));
    }
    for (i, (id, _label)) in SOFT.iter().enumerate() {
        let on = app.color == *id;
        let st = style(&paint_color_themed(id, C.fg), 3.0, if on { C.accent } else { C.line }, 999.0, C.fg, font("Libre Franklin", 12.0, "800"));
        let k = button_key(&head, "div", &["cb-colors"], 1, "button", &["cb-color"], i, on);
        b.push_box(g.swatch[i], &st, &k);
        out.hits.push(Hit::new(g.swatch[i], format!("color:{id}")));
    }
    let small_fs: f64 = if g.tier == Tier::Tiny { 13.0 } else { 14.0 };
    let small_lh = (small_fs * 1.15).floor();
    // FX38c: `updateUndoButtons` (`:42`) — an empty stack DISABLES its button, and
    // `.cb-btn:disabled{opacity:.38}` (`chalkboard.css:6`) paints it at that opacity; a disabled
    // button takes no press, so only an enabled one carries a hit.
    let enabled = [!app.undo.is_empty(), !app.redo.is_empty()];
    for (i, (label, id, r)) in [("\u{21b6} Undo", "cbundo", g.undo), ("\u{21b7} Redo", "cbredo", g.redo)].iter().enumerate() {
        let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", small_fs, "800"));
        let k = format!("{head}>{}", seg("button", &["cb-btn", "cb-small"], Some(id), i));
        let prev = b.op_push(if enabled[i] { 1.0 } else { 0.38 });
        b.push_box(*r, &st, &k);
        let lx = centre_x(rp, *r, label, 800, small_fs);
        run(&mut b, rp, &mut out.runs, &format!("{k}~t0"), &st, [lx, r[1] + (r[3] - small_lh) / 2.0, r[2], small_lh], small_lh, label, false);
        b.op_restore(prev);
        if enabled[i] { out.hits.push(Hit::new(*r, if i == 0 { "undo:".into() } else { "redo:".into() })) }
    }
    {
        let close_fs: f64 = if matches!(g.tier, Tier::Wide | Tier::Medium) { 24.0 } else { 22.0 };
        let close_lh = (close_fs * 1.15).floor();
        let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", close_fs, "800"));
        let k = format!("{head}>{}", seg("button", &["cb-btn", "cb-close"], Some("chalkboard-close"), 2));
        b.push_box(g.close, &st, &k);
        let lx = centre_x(rp, g.close, "\u{00d7}", 800, close_fs);
        run(&mut b, rp, &mut out.runs, &format!("{k}~t0"), &st, [lx, g.close[1] + (g.close[3] - close_lh) / 2.0, g.close[2], close_lh], close_lh, "\u{00d7}", false);
        out.hits.push(Hit::new(g.close, "close:".into()));
    }

    // ---- the board and its ink ---------------------------------------------------------------
    b.push_clip(g.board);
    b.push_box(g.board, &style(if app.board == "light" { C.card } else { C.bg }, 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 16.0, "400")), &board_key);
    b.push_svg(g.board, &committed_svg(app, g.board, C.fg, C.accent), &format!("{board_key}>{}", seg("svg", &[], Some("cbsvg"), 0)));
    b.pop_clip();

    // ---- the foot ----------------------------------------------------------------------------
    let mut foot_st = style(C.panel, 0.0, C.line, 0.0, C.fg, font("Libre Franklin", 14.0, "400"));
    foot_st.border_width = [1.0, 0.0, 0.0, 0.0];
    foot_st.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    b.push_box(g.foot, &foot_st, &foot);
    let lab_st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "800"));
    run(&mut b, rp, &mut out.runs, &format!("{foot}>{}~t0", seg("span", &["cb-label"], None, 0)), &lab_st, g.label, 17.0, "Board", false);
    let pick_key = format!("{foot}>{}", seg("div", &["cb-board-pick"], None, 0));
    b.push_box(g.pick, &style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", 14.0, "850")), &pick_key);
    let ch_lh = (14.0f64 * 1.1).floor();
    for (i, (id, label)) in [("dark", "Dark"), ("light", "Light")].iter().enumerate() {
        let on = app.board == *id;
        let st = style(if on { C.panel } else { C.card }, 1.0, if on { C.accent } else { C.line }, 11.0, if on { C.accent } else { C.dim }, font("Libre Franklin", 14.0, "850"));
        let k = button_key(&pick_key, "", &[], 0, "button", &["cb-board-choice"], i, on);
        let r = g.pick_btn[i];
        b.push_box(r, &st, &k);
        let lx = centre_x(rp, r, label, 850, 14.0);
        run(&mut b, rp, &mut out.runs, &format!("{k}~t0"), &st, [lx, r[1] + (r[3] - ch_lh) / 2.0, r[2], ch_lh], ch_lh, label, false);
        out.hits.push(Hit::new(r, format!("board:{id}")));
    }
    for (label, tag, idx, r) in [("Clear temp", "clear:temp", 0usize, g.clear_temp), ("Clear all", "clear:all", 1, g.clear_all)] {
        let id = if idx == 1 { Some("cbclearall") } else { None };
        let st = style(C.card, 1.0, C.line, 14.0, C.fg, font("Libre Franklin", small_fs, "800"));
        let k = format!("{foot}>{}", seg("button", &["cb-btn", "cb-small"], id, idx));
        b.push_box(r, &st, &k);
        let lx = centre_x(rp, r, label, 800, small_fs);
        run(&mut b, rp, &mut out.runs, &format!("{k}~t0"), &st, [lx, r[1] + (r[3] - small_lh) / 2.0, r[2], small_lh], small_lh, label, false);
        out.hits.push(Hit::new(r, tag.to_string()));
    }
    if let Some(r) = &row { confirm(&mut b, &mut out, &foot, &c, rp, r) }
    if !app.status.is_empty() {
        let st = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "400"));
        // `margin-left:auto;text-align:right`: the run's right edge is the foot's content edge.
        let w = rp.measure_cached(&app.status, "Libre Franklin", 400, 14.0, 0.0).width as f64;
        let x = g.status[0] + g.status[2] - w;
        run(&mut b, rp, &mut out.runs, &format!("{foot}>{}~t0", seg("div", &["cb-status"], Some("cbstatus"), 0)),
            &st, [x, g.status[1], w.max(1.0), 20.0], 20.0, &app.status, false);
    }
    // FX38: the live / pending ink paints LAST (still inside the board's clip): the foot never
    // overlaps the board, and items emitted after it keep every earlier item's structural hash, so a
    // move or a release diffs to its own segments only.
    b.push_clip(g.board);
    live_segments(&mut b, app, g.board, C.fg, &board_key);
    b.pop_clip();
    b.pop_clip();
    out.items = b.into_items();
    out
}

/// The pen x of a label CENTRED in its button (WebKit's inline box is the content box, so a
/// `min-width` wider than the run centres it — the `×` close at 46 px, and every grid-stretched
/// tool). Uses the same pinned/hinted width the layout sized the button from.
fn centre_x(rp: &mut Replay, r: Rect, text: &str, weight: u32, size: f64) -> f64 {
    r[0] + (r[2] - run_w(rp, text, weight, size)) / 2.0
}

/// `parent > mid > button`, with the `.on` state folded into the button's class list (the capture's
/// keys: `button.cb-btn.on[0]`, `button.cb-color.on[0]`, `button.cb-board-choice.on[0]`).
fn button_key(parent: &str, mid_tag: &str, mid_cls: &[&str], mid_idx: usize, tag: &str, cls: &[&str], idx: usize, on: bool) -> String {
    let btn = if on {
        let mut c = cls.to_vec();
        c.push("on");
        seg(tag, &c, None, idx)
    } else {
        seg(tag, cls, None, idx)
    };
    if mid_tag.is_empty() { return format!("{parent}>{btn}") }
    format!("{parent}>{}>{btn}", seg(mid_tag, mid_cls, None, mid_idx))
}

/// `showClearAllConfirm` (`:144-153`): `Clear the entire chalkboard?` + `Keep board` + `Clear all`
/// inside `.cb-actions.show`, in the foot's flow right after `Clear all`.
///
/// FX15 (3): every box comes from [`chalk_layout::geom`]'s `.cb-actions` model — the confirm is a
/// flex item of the foot, so its position is the layout's, not a re-derivation here. The two
/// `.cb-action` labels are centred in their 36 px buttons (`font:850 13px/1.1`, `line-height` 14),
/// which is what the owner saw broken: the labels used to paint on the buttons' top edge while the
/// question sat 11 px lower.
#[allow(non_snake_case)]
fn confirm(b: &mut Builder, out: &mut ChalkBody, foot: &str, c: &Colors, rp: &mut Replay, row: &ActionRow) {
    let C = c.strs();
    let g = out.geom.clone();
    let r = g.actions;
    if r[2] <= 0.0 {
        return;
    }
    let k = format!("{foot}>{}", seg("div", &["cb-actions", "show"], Some("cbactions"), 0));
    b.push_box(r, &style(C.card, 1.0, C.line, 14.0, C.dim, font("Libre Franklin", ACT_FS, "900")), &k);
    let lab = style("transparent", 0.0, C.line, 0.0, C.dim, font("Libre Franklin", 14.0, "900"));
    let l = g.action_label;
    run(b, rp, &mut out.runs, &format!("{k}>{}~t0", seg("span", &["cb-action-label"], None, 0)),
        &lab, l, l[3], &row.label, false);
    let act_lh = (ACT_FS * 1.1).floor();
    for (i, (label, tag, danger)) in row.buttons.iter().enumerate() {
        let Some(&br) = g.action_btn.get(i) else { break };
        let color = if *danger { C.today } else { C.fg };
        let st = style(C.panel, 1.0, if *danger { C.today } else { C.line }, 11.0, color, font("Libre Franklin", ACT_FS, "850"));
        let bk = format!("{k}>{}", seg("button", &["cb-action"], None, i));
        b.push_box(br, &st, &bk);
        // `align-items:center` in a 36 px button: the 14 px line box sits `(36 - 14) / 2` down.
        run(b, rp, &mut out.runs, &format!("{bk}~t0"), &st, [br[0], br[1] + (br[3] - act_lh) / 2.0, br[2], act_lh], act_lh, label, true);
        out.hits.push(Hit::new(br, tag.to_string()));
    }
}

/// The foot's `.cb-actions` content: the clear-all confirm (`showClearAllConfirm`, `:144-153`) or
/// FX38c's Edit row (`showActions`, `:154-159`). `buttons` = `(label, hit tag, .cb-danger)`.
pub struct ActionRow {
    pub label: String,
    pub buttons: Vec<(String, String, bool)>,
}

/// The row the current state shows, if any (the confirm wins: it clears the selection).
pub fn action_row(app: &Chalk) -> Option<ActionRow> {
    if app.clear_confirm {
        return Some(ActionRow { label: "Clear the entire chalkboard?".into(), buttons: vec![
            ("Keep board".into(), "confirm:keep".into(), false), ("Clear all".into(), "confirm:all".into(), true)] });
    }
    let (label, btns) = app.edit_actions()?;
    Some(ActionRow { label: label.into(), buttons: btns.into_iter().map(|(l, t)| (l, t, false)).collect() })
}

#[path = "chalk_ink.rs"]
pub mod ink;
pub use ink::{committed_svg, ink_svg, ink_svg_themed, InkCache};
use ink::live_segments;
