//! F22a — the Dashboard Control console's OVERVIEW page (Device status, Health check, Quick
//! actions), the not-yet-built pages' placeholder card, and the in-panel PIN gate. Split out of
//! `scene_build/control.rs` for the 400-line guard; every shell citation is there.
//!
//! Overview DOM (`app/index.html:92-96`, filled by JS): `details.ctrlsec[0]` → `#ctrlstatus`,
//! `details.ctrlsec[1]` → `#ctrlhealth`, `details.ctrlsec.ctrlsec-actions[2]` → `#ctrlactions`.
//!
//! `#ctrlstatus` is `renderCtrlStatus`'s tree (`control-status-health.js:24-58`): three
//! `section.ctrlstatus-group` and a `details.ctrlstatus-more`. Geometry:
//! * `#ctrlstatus.ctrlstatus-sections{display:flex;flex-direction:column;gap:12px}` (`layout.css:205`),
//!   group `{display:grid;gap:8px}` (`:206`), title `{12px;850;.075em;uppercase;dimmer}` (`:207`),
//!   grid `repeat(auto-fit,minmax(min(100%,180px),1fr));gap:8px` (`:208`).
//! * tile `div.stat`: `{background:rgba(255,255,255,0.04);border:1px solid var(--line-soft);
//!   border-radius:8px;padding:8px 12px}` (`control-overlay.css:44-46`), `.k{13px;dimmer;uppercase;
//!   .06em}` (`:47`) plus `display:block;min-height:2.4em;line-height:1.2` (`consistency.css:147-152`),
//!   `.v{mono 16px;fg;margin-top:2px;line-height:1.25}` (`control-overlay.css:49-50`).
//! * `details.ctrlstatus-more{...border-radius:14px;background:var(--ctrl-fill-quiet)}` (`layout.css:209`),
//!   `summary{min-height:48px;padding:0 12px;font-weight:850}` (`:210`), body `padding:0 12px 12px` (`:211`).
//! * `.ctrlsecbody>div{width:min(100%,1190px);margin-inline:auto}` (`layout.css:167-171`; the token is
//!   `--ctrl-editor-max:1190px`, `display-profile.css:5`) — a 1360 px body centres a 1190 px rail.
//!
//! Health card (`control-status-health.js:133-162`): `.doctorcard{border-radius:14px;
//! padding:13px 15px;background:rgba(255,255,255,0.04);margin:10px 0}`, `.doctorlabel{12px;700;
//! uppercase;.08em;dimmer}`, `.doctorstate.small{18px/1.12}`, `.doctorstamp{mono 12px;right}`,
//! `.doctormeta{mono 13px;dim;margin-top:8px}`, `.doctorpolicy{12px/1.3;dimmer;margin-top:5px}`,
//! `.doctorissues{gap:6px;margin-top:10px}`, `.doctorissue{border-left:3px;padding-left:8px}`
//! (`control-status-maintenance.css:80-93`, `layout.css:124`).
//!
//! Quick actions (`control-system-actions.js:96-124`): `.actiongroup.actiongroup-common` with a
//! `ctrl-balanced-grid ctrl-grid-count-5` grid — six `1fr` tracks, each button spanning two, items
//! 4/5 at columns 2/4 (`layout.css:245-252`); buttons `min-height:64px;padding:12px`, `.bt{16px/1.15
//! 850}`, `.bd{13px/1.3 dim;margin-top:4px}` (`:188-196`).
use crate::data::control_api::{Stat, StatusModel};

use super::control::{font, fr_tracks, lh_explicit, lh_normal, style, ControlSpec, Painter, TILE};
use super::Rect;
use super::keys::seg;

/// `.ctrlsecbody>div` rail cap (`layout.css:167-171`).
const RAIL_MAX: f64 = 1190.0;

/// FX96 item 2 — `--ctrl-radius-sm` (`tokens.css`): the radius every small Control surface uses.
/// The Device-status tiles were the console's only 8 px corner; they take the token now.
const TILE_RADIUS: f64 = 10.0;

/// The `#ctrlsecbody` child rail: `min(100%,1190px)`, centred in the body's 16 px padding.
fn rail(page: Rect, body_pad: f64) -> (f64, f64) {
    let avail = page[2] - 2.0 * body_pad;
    let w = avail.min(RAIL_MAX);
    (page[0] + body_pad + (avail - w) / 2.0, w)
}

/// The page element's owner prefix (`#ctrlpage-<name>` is `#ctrlmain`'s 2nd `div`).
pub(crate) fn page_root(root: &str, tab_name: &str) -> String {
    // The six `.ctrlpage` divs follow the tab rail (`div[0]`) in `app/index.html:91-105` order:
    // overview[1], display[2], calendars[3], content[4], control[5], system[6].
    let idx = match tab_name {
        "overview" => 1,
        "display" => 2,
        "calendars" => 3,
        "content" => 4,
        "control" => 5,
        _ => 6,
    };
    format!("{root}>div#ctrlpanel[0]>div#ctrlmain[4]>{}", seg("div", &["ctrlpage", "show"], Some(&format!("ctrlpage-{tab_name}")), idx))
}

/// `details.ctrlsec` frame constants, all measured from the capture:
/// * border 1 px each side + `padding:var(--ctrl-space-3)` = 12 (`layout.css:130` re-declares the
///   card padding for every `.ctrlsec`), so the summary starts 13 px below the card top;
/// * summary `min-height:52` (`tokens.css:13`) BUT `#ctrl details.ctrlsec>summary` overrides it with
///   `padding:16px` and a 44x44 `::after` caret (`lite-performance.css:2-15,16-30`), so the summary's
///   border box is 16+44+16 = **76 px** closed and 77 px (its `[open]` `border-bottom:1px`) when open;
/// * `[open]>summary{margin-bottom:var(--ctrl-gap-compact)}` = 8 (`lite-performance.css:31`);
/// * body `padding:0 16px 16px` (`layout.css:132`), then the card's 12 px bottom padding + 1 border.
/// Closed card = 1+12+76+12+1 = 102; open = 98 + body + 16 + 12 + 1.
pub(crate) const SEC_PAD: f64 = 12.0;
pub(crate) const SEC_SUM: f64 = 76.0;
pub(crate) const SEC_CLOSED: f64 = 102.0;
/// Card top -> body content top (open card): 1 border + 12 pad + 77 summary + 8 gap.
pub(crate) const SEC_BODY_TOP: f64 = 98.0;
/// Body content bottom -> card bottom: 16 body padding + 12 card padding + 1 border.
pub(crate) const SEC_TAIL: f64 = 29.0;
/// A CLOSED card's body top: 1 border + 12 pad + 76 summary — no `[open]` border-bottom and no 8 px
/// summary gap (`lite-performance.css:31` is `[open]`-only). Measured: `#ctrlactions` is 89 px below
/// the closed card's top at `control_1920x1080.json` and 98 px below an open one.
///
/// FX26d: nothing is painted from here down any more (a closed card's body is layout-only in the
/// reference and emits no items here), so the constant survives as the geometry witness of the
/// 13 px band the fix removed: `SEC_CLOSED` 102 - 89 = 13, the strip the card's own bottom padding
/// used to show (`tests/control_closed_band.rs` walks exactly that band).
#[allow(dead_code)]
pub(crate) const SEC_BODY_TOP_CLOSED: f64 = 89.0;

/// The card body's rail box: the card's 1 px border + 12 px padding + the body's 16 px padding,
/// then `min(100%,1190px)` centred (`layout.css:167-171`).
pub(crate) fn body_rail(page: Rect) -> (f64, f64) {
    rail([page[0] + 29.0, 0.0, page[2] - 58.0, 0.0], 0.0)
}

/// One `details.ctrlsec`, MEASURED then painted: an OPEN card's body runs ONCE with `dry` set
/// (boxes, runs and hits suppressed, the layout arithmetic is identical) to size the frame, the
/// `details` box and its `summary` are painted behind it, then the body runs for real.
///
/// FX26g: the page itself is laid out twice per build (`control.rs` measures at the gutter-free
/// width to decide the 10 px scrollbar, then paints), so this MEASURE used to run a third time for
/// nothing: inside a measuring pass the body's second call emitted nothing and its height was
/// already in `h`. An open card now runs its body THREE times per build (a measure per pass, one
/// paint) instead of four.
///
/// FX26d: a CLOSED card paints NO body items. WebKit's closed `<details>` lays its content out and
/// then paint-suppresses it (`control-overlay.css:95`'s `overflow:hidden` on the card is all the
/// capture sees — the port's 13 px window between `SEC_BODY_TOP_CLOSED` 89 and `SEC_CLOSED` 102
/// was painting the first body row inside the card's own bottom padding: half a group label, or
/// the rounded top edge of a tile). A closed card's frame is the CONSTANT `SEC_CLOSED` whatever
/// the body returns, so the dry pass is skipped too — that removes both the leaked strip and the
/// body's allocation/`format!` work for a card that cannot show it (the audit's ~9-of-10 painter
/// calls per page). The reference's "body exists but is inert" shape is still what
/// `control_set.rs`'s `data-lazy` rule models: it only decides whether an OPEN card has a body.
///
/// The body closure gets the body's content top and returns its content HEIGHT, so a card whose body
/// grows (more tiles, a second action group) sizes itself without a per-card formula.
#[allow(clippy::too_many_arguments)]
pub(crate) fn section<F>(p: &mut Painter, title: &str, key: &str, tag: &str, page: Rect, y: f64, open: bool, profile: &str, body: F) -> f64
where
    F: FnMut(&mut Painter, f64) -> f64,
{
    let tok = p.t.clone();
    let mut body = body;
    // Card top -> body content top. Only an OPEN card has one; a closed card never runs its body.
    let top = y + SEC_BODY_TOP;
    let h = if open {
        let was = p.dry;
        p.dry = true;
        let bh = body(p, top);
        p.dry = was;
        SEC_BODY_TOP + bh + SEC_TAIL
    } else {
        SEC_CLOSED
    };
    // `theme-weather.css:24,33` (`#ctrl .ctrlsec`, and its `body.ctrl-lite` twin) both end the
    // cascade on `--ctrl-fill`: the `--ctrl-fill-quiet` that `lite-performance.css:42-50` sets is
    // out-specified by the later file, in BOTH profiles (F25-2 found the same on the capture).
    let _ = profile;
    let bg = tok.fill.as_str();
    let st = style(bg, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "700", 0.0));
    p.boxy([page[0], y, page[2], h], &st, key);
    // The card's own frame, for `focusCtrlSection` (a card that just opened is scrolled into the
    // page port). `p.hit` below carries only the header row.
    if !p.dry {
        p.cards.push((format!("sec:{tag}"), [page[0], y, page[2], h]));
    }
    // `summary`: `padding:16px` + the 44 px caret => 76 (77 with the `[open]` border-bottom, which is
    // part of the summary's border box).
    let sum_h = if open { SEC_SUM + 1.0 } else { SEC_SUM };
    let sum = [page[0] + 1.0 + SEC_PAD, y + 1.0 + SEC_PAD, page[2] - 2.0 - 2.0 * SEC_PAD, sum_h];
    let sk = format!("{key}>{}", seg("summary", &[], None, 0));
    let mut bst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "750", 0.07 * 14.0));
    if open {
        // `#ctrl details.ctrlsec[open] > summary{border-bottom:1px solid var(--line-soft)}`
        // (`lite-performance.css:31`). The rule is on the BOTTOM: the capture's open summary is
        // `bw [0,0,1,0]`, `bs [none,none,solid,none]`, bottom `rgb(48, 50, 57)` = `--line-soft`.
        // FX26j: the port had it in the LEFT slot, so every open card drew a 1 px vertical line down
        // the summary's left edge instead of the `[open]` rule under it.
        bst.border_width = [0.0, 0.0, 1.0, 0.0];
        bst.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
        bst.border_color = [tok.line.as_str().to_string(), tok.line.as_str().to_string(), tok.line_soft.as_str().to_string(), tok.line.as_str().to_string()];
    }
    p.boxy(sum, &bst, &sk);
    let ls = 0.07 * 14.0;
    let mut tst = bst.clone();
    tst.font = font("Libre Franklin", 14.0, "700", ls);
    tst.font.text_transform = "uppercase".into();
    // The run is centred on the summary's CONTENT box (76, the border-bottom excluded).
    p.run([sum[0] + 16.0, sum[1], sum[2] - 32.0 - 56.0, SEC_SUM], title, &tst, &format!("{sk}~t0"));
    // `summary::after`: `content:"▾"/"▸"` (`control-overlay.css:98-99`), 44x44,
    // `background:var(--ctrl-fill);border:1px solid var(--ctrl-line-soft);color:var(--accent);
    // border-radius:10px;font-size:22px;line-height:1` (`lite-performance.css:16-30`,
    // `theme-weather.css:47-51`, `consistency.css:91-93`).
    let ck = format!("{sk}::after");
    let cx0 = sum[0] + sum[2] - 16.0 - 44.0;
    let cst = style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 10.0, "", tok.accent.as_str(), font("Libre Franklin", 22.0, "400", 0.0));
    p.boxy([cx0, sum[1] + 16.0, 44.0, 44.0], &cst, &ck);
    p.centred(cx0 + 1.0, 42.0, sum[1] + 16.0 + 1.0, if open { "\u{25be}" } else { "\u{25b8}" }, &cst, &format!("{ck}~t0"), 22.0);
    p.hit([page[0], y, page[2], 1.0 + SEC_PAD + sum_h], &format!("sec:{tag}"));
    // FX26d: ONLY an open card runs its body for real. A closed card emits nothing at all — no
    // paint items, no clip, no inert scope (the dry pass above was skipped too, so the closure
    // never runs): the card's 102 px frame is the whole picture, which is what the reference's
    // paint-suppressed `<details>` shows. See the fn doc for the leaked 13 px band this removes.
    // FX26g: `p.dry` means this whole card is being MEASURED (the page's own extent pass), so the
    // second body run emits nothing and its height is already in `h` above — it was pure layout.
    if open && !p.dry {
        body(p, top);
    }
    y + h
}

/// FX96 item 4 — ONE four-up grid for the Device-status card's visible groups.
///
/// 1.5.26's `repeat(auto-fit,minmax(min(100%,180px),1fr))` (`layout.css:208`) resolves against the
/// ITEM COUNT: a 3-item group ran three 391.3 px tracks, the 5-item group four 291.5 px tracks and
/// the next group three again, so nothing in the card lined up vertically twice. The visible groups
/// now share `repeat(4,minmax(0,1fr))` (291.5 px tracks at 1920), and rows are `align-items:stretch`
/// (the tallest tile in a row sizes every tile in it, `stat_group`).
const STAT_COLS: usize = 4;

/// The tracks of one visible `ctrlstatus-grid`: always [`STAT_COLS`] equal tracks.
fn grid_tracks(w: f64) -> Vec<f64> {
    fr_tracks(w - 8.0 * (STAT_COLS - 1) as f64, STAT_COLS)
}

/// The MORE strip keeps 1.5.26's auto-fit rule (`repeat(auto-fit,minmax(180px,1fr))`): it is a
/// disclosure body, not the card's metric grid.
fn more_tracks(w: f64, n: usize) -> Vec<f64> {
    let cols = (((w + 8.0) / 188.0).floor() as usize).clamp(1, n.max(1));
    fr_tracks(w - 8.0 * (cols - 1) as f64, cols)
}

/// One tile's height for ITS row: border 2 + padding 16 + `.k` (min-height 2.4em, `line-height:1.2`)
/// + 2 + `.v` (`16px/1.25`, wrapped). Right-hand tiles whose value wraps ("12 files · 4 locations")
/// make the whole auto row taller and every tile in it STRETCHES to the row height.
fn tile_k_h(p: &mut Painter, label: &str, w: f64) -> f64 {
    let n = wrap_text(p, label, "Libre Franklin", 400, 13.0, w).len().max(1) as f64;
    (n * lh_explicit(13.0, 1.2)).max(2.4 * 13.0)
}

fn tile_v_h(p: &mut Painter, value: &str, w: f64) -> f64 {
    let n = wrap_text(p, value, "DM Mono", 500, 16.0, w).len().max(1) as f64;
    n * lh_explicit(16.0, 1.25)
}

fn tile_h(p: &mut Painter, it: &Stat, w: f64) -> f64 {
    2.0 + 16.0 + tile_k_h(p, &it.label, w) + 2.0 + tile_v_h(p, &it.value, w)
}

/// `div.stat.unknown`: `.k` above `.v`, `padding:8px 12px`.
fn stat_tile(p: &mut Painter, key: &str, it: &Stat, x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    // FX96 item 2: `border-radius:var(--ctrl-radius-sm)` (10), not the console's only 8 px corner —
    // the tiles are the same material as the card that holds them (and its `.ctrlstatus-more`).
    let st = style(TILE, "", 1.0, tok.line_soft.as_str(), TILE_RADIUS, "", tok.fg.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, key);
    let k_box = tile_k_h(p, &it.label, w - 26.0);
    let kl = lh_normal(p.rp, "Libre Franklin", 400, 13.0, 0.0);
    let mut kst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    kst.font.text_transform = "uppercase".into();
    let kk = format!("{key}>{}", seg("div", &["k"], None, 0));
    // `.k{display:block;min-height:2.4em;line-height:1.2}` (`consistency.css:147-152`): the text sits on
    // the FIRST line of the box, i.e. its line box starts at the box top (no vertical centring).
    p.run([x + 13.0, y + 9.0, w - 26.0, kl], &it.label, &kst, &format!("{kk}~t0"));
    let v_lh = lh_explicit(16.0, 1.25);
    let vst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("DM Mono", 16.0, "500", 0.0));
    let vk = format!("{key}>{}", seg("div", &["v"], None, 1));
    let mut vy = y + 9.0 + k_box + 2.0;
    for line in wrap_text(p, &it.value, "DM Mono", 500, 16.0, w - 26.0) {
        p.run([x + 13.0, vy, w - 26.0, v_lh], &line, &vst, &format!("{vk}~t0"));
        vy += v_lh;
    }
}

/// One `section.ctrlstatus-group`: title row + tile grid; returns the group's bottom.
fn stat_group(p: &mut Painter, parent: &str, gi: usize, title: &str, items: &[Stat], x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("section", &["ctrlstatus-group"], None, gi));
    let tlh = lh_normal(p.rp, "Libre Franklin", 850, 12.0, 0.0);
    let mut tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 12.0, "750", 0.0));
    tst.font.text_transform = "uppercase".into();
    let tk = format!("{key}>{}", seg("div", &["ctrlstatus-group-title"], None, 0));
    p.run([x, y, w, tlh], title, &tst, &format!("{tk}~t0"));
    let grid_y = y + tlh + 8.0;
    let gkey = format!("{key}>{}", seg("div", &["ctrlstatus-grid"], None, 1));
    let tracks = grid_tracks(w);
    let mut gy = grid_y;
    for (r, row) in items.chunks(tracks.len()).enumerate() {
        let th = row.iter().map(|it| tile_h(p, it, tracks[0] - 0.0)).fold(0.0, f64::max);
        for (ci, it) in row.iter().enumerate() {
            let tx = x + tracks[..ci].iter().sum::<f64>() + 8.0 * ci as f64;
            let tkey = format!("{gkey}>{}", seg("div", &["stat", "unknown"], None, r * tracks.len() + ci));
            stat_tile(p, &tkey, it, tx, gy, tracks[ci], th);
        }
        gy += th + 8.0;
    }
    (gy - 8.0).max(grid_y)
}

/// `details.ctrlstatus-more` — the summary row, plus its tile grid when open.
///
/// MEASURED WEBKIT QUIRK (reproduced): in the reference the `details`' border box is
/// **50 px** (48 summary + 2 border) even with `open` set — its body is laid out at the static
/// position below the summary and contributes NO height to the card (`control_1920x1080.json`:
/// `details.ctrlstatus-more[0]` is `[365,686.5625,1190,50]` while its 11 tiles are laid out from
/// y=735.5625). It is the lite tier's `contain:layout paint` on `.ctrlsecbody`
/// (`lite-performance.css:38`): WebKit sizes the `<details>` before its slotted content, so the
/// card's own height stops at the summary. Both the frame and the flow height are therefore 50 and
/// the tiles overflow (clipped by the details' `overflow:hidden`, `layout.css:209`).
fn more_card(p: &mut Painter, parent: &str, st: &StatusModel, open: bool, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{parent}>{}", seg("details", &["ctrlstatus-more"], None, 0));
    let sum_h = 48.0;
    // FX96 item 12 — this disclosure was a CARD INSIDE A CARD: 1190x50, radius 14, the same 1 px
    // `--ctrl-line-soft` ring and the same fill as the 1394x496 card 16 px above it. It is a footer
    // STRIP now (`border:0;border-top:1px solid var(--ctrl-line-soft);border-radius:0;
    // background:transparent`), so the Overview keeps ONE level of framing. Height is the same
    // 48 px summary + the 1 px top rule (49); the body still never adds height (see above).
    // FX108: the strip finally WORKS. CLOSED keeps the 49 px footer (frame + summary + hit) and
    // lays NO body — the capture's tiles are layout-only (the WebKit `contain:layout paint` quirk
    // documented above), and FX26d's rule applies: a body that cannot show contributes nothing.
    // OPEN grows the strip to hold the tiles (the FX67-2 builtins-drawer pattern), and the card's
    // height follows because this function's return feeds it.
    let gx = x + 1.0 + 12.0;
    let gw = w - 2.0 - 24.0;
    let gy = y + 1.0 + sum_h;
    let tracks = more_tracks(gw, st.more.len());
    // Tile-row heights first (measure-only, dry-pass safe), so the frame can size to them.
    let mut ths: Vec<f64> = Vec::new();
    let mut tiles_h = 0.0f64;
    for row in st.more.chunks(tracks.len()) {
        let th = row.iter().map(|it| tile_h(p, it, tracks[0])).fold(0.0, f64::max);
        tiles_h += th;
        ths.push(th);
    }
    let gaps = ths.len().saturating_sub(1) as f64 * 8.0;
    let show = open && !st.more.is_empty();
    let frame_h = if show { sum_h + 1.0 + tiles_h + gaps + 12.0 } else { sum_h + 1.0 };
    let mut fst = style("transparent", "", 1.0, tok.line_soft.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0));
    fst.border_width = [1.0, 0.0, 0.0, 0.0];
    fst.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    fst.border_color = [tok.line_soft.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string(), tok.line.as_str().to_string()];
    p.boxy([x, y, w, frame_h], &fst, &key);
    let sk = format!("{key}>{}", seg("summary", &[], None, 0));
    p.run([x + 13.0, y + 1.0, w - 26.0, sum_h], "More device details", &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 18.0, "850", 0.0)), &format!("{sk}~t0"));
    // FX108: the summary STRIP is the toggle — open or closed (the old hit covered the whole
    // frame, which would have made an open strip's tiles dismiss it).
    p.hit([x, y, w, sum_h + 1.0], "sec:more");
    if show {
        let bk = format!("{key}>{}", seg("div", &["ctrlstatus-more-body"], None, 0));
        let gk = format!("{bk}>{}", seg("div", &["ctrlstatus-grid"], None, 0));
        let mut ty = gy;
        for (r, row) in st.more.chunks(tracks.len()).enumerate() {
            let th = ths[r];
            for (ci, it) in row.iter().enumerate() {
                let tx = gx + tracks[..ci].iter().sum::<f64>() + 8.0 * ci as f64;
                stat_tile(p, &format!("{gk}>{}", seg("div", &["stat", "unknown"], None, r * tracks.len() + ci)), it, tx, ty, tracks[ci], th);
            }
            ty += th + 8.0;
        }
    }
    y + frame_h
}

// FX16: the wrap lives in `scene_build/control_wrap.rs` (400-line guard); the call sites keep
// `control_overview::wrap_text`.
pub(crate) use super::control_wrap::wrap_text;

/// The Overview page. `cursor` is the ABSOLUTE content y (`page[1] + 12 - scroll`); returns the
/// absolute bottom (`scrollHeight + page[1] - scroll`, so the caller adds `scroll` back).
pub(crate) fn overview(p: &mut Painter, spec: &ControlSpec, page: Rect, cursor: &mut f64, root: &str) -> f64 {
    let root = page_root(root, "overview");
    let (bx, bw) = body_rail(page);
    let mut y = *cursor;
    let s0 = format!("{root}>{}", seg("details", &["ctrlsec"], None, 0));

    // --- Device status (the one `data-default-open="true"` card) --------------------------
    let status = spec.status;
    y = section(p, "Device status", &s0, "status", page, y, spec.status_open, spec.profile, |p, top| {
        let Some(st) = status else { return 0.0 };
        let stk = format!("{s0}>div.ctrlsecbody[0]>{}", seg("div", &["ctrlstatus-sections"], Some("ctrlstatus"), 0));
        let mut gy = top;
        for (gi, (title, items)) in [("Network", &st.network), ("Device", &st.device), ("Data freshness", &st.freshness)].iter().enumerate() {
            gy = stat_group(p, &stk, gi, title, items, bx, bw, gy) + 12.0;
        }
        more_card(p, &stk, st, spec.more_open, bx, bw, gy) - top
    }) + 12.0; // section `margin-bottom` (the stack's 12 px rhythm)

    // --- Health check ------------------------------------------------------------------
    let s1 = format!("{root}>{}", seg("details", &["ctrlsec"], None, 1));
    let doc = spec.doctor;
    let stamp = spec.doctor_stamp;
    y = section(p, "Health check", &s1, "health", page, y, spec.health_open, spec.profile, |p, top| {
        let hk = format!("{s1}>div.ctrlsecbody[0]>{}", seg("div", &[], Some("ctrlhealth"), 0));
        super::control_health::health_body(p, &hk, doc, stamp, bx, bw, top)
    }) + 12.0;

    // --- Quick actions ------------------------------------------------------------------
    let s2 = format!("{root}>{}", seg("details", &["ctrlsec", "ctrlsec-actions"], None, 2));
    y = section(p, "Quick actions", &s2, "qa", page, y, spec.qa_open, spec.profile, |p, top| {
        super::control_health::quick_body(p, &s2, bx, bw, top)
    });
    *cursor = y;
    y
}
