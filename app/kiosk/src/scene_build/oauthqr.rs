//! F19 — the OAuth display overlay PAINTER: `#oauthdisplay` (scrim) + `.oauth-display-panel` and
//! its five children, from `app/ui/css/dashboard/oauth-display.css` and the markup at
//! `app/index.html:173-181`.
//!
//! # The CSS this ports (quoted)
//! * `#oauthdisplay{position:fixed;inset:0;z-index:220;display:none;place-items:center;padding:clamp(12px,2vw,28px);…;background:rgba(0,0,0,.72)}`
//!   — z-index **220** is above every other dashboard layer (`#pop` 110, `#applauncher` 120,
//!   `#radarfull` 125), so the overlay paints over the popup slot, not inside it.
//! * `.oauth-display-panel{width:min(760px,100%);max-height:calc(100vh - 24px);…;padding:clamp(16px,2.8vw,28px);border:1px solid var(--line);border-radius:22px;background:var(--bg);text-align:center;box-shadow:0 22px 70px rgba(0,0,0,.42)}`
//!   with `html.profile-lite .oauth-display-panel{box-shadow:none}`.
//! * `h2` `font:800 clamp(24px,3vw,38px)/1.1`; `p` `margin:8px auto 0;max-width:58ch;color:var(--dim);font:600 clamp(14px,1.7vw,18px)/1.35`
//!   (`.oauth-display-countdown` re-states weight 800 + `--fg`; `.oauth-display-fallback` shrinks to
//!   `clamp(12px,1.35vw,15px)`).
//! * `.oauth-display-qr-wrap{display:grid;place-items:center;width:fit-content;min-width:min(40vh,70vw);min-height:min(40vh,70vw);margin:clamp(14px,2vw,22px) auto;padding:clamp(12px,1.6vw,18px);border-radius:14px;background:#fff;box-shadow:0 2px 10px rgba(0,0,0,.24)}`
//!   (content-box: no global `box-sizing` in 1.5.26, so `min-width` is a CONTENT width).
//! * `#oauthdisplay-qr{display:block;width:min(52vh,70vw,560px);max-width:100%;height:auto}`.
//! * `@media(max-height:660px){.oauth-display-panel{padding:14px;border-radius:18px}.oauth-display-qr-wrap{margin:10px auto;min-width:min(43vh,72vw);min-height:min(43vh,72vw)}#oauthdisplay-qr{width:min(47vh,72vw,460px)}}`
//!
//! Paint order is DOM order (the scrim is the root's own background, then the panel and its
//! children), and every item carries the V2 owner key of the element it paints.
use std::sync::Arc;

use crate::data::oauthqr::Display;
use crate::render::scene::{Item, Kind};
use crate::render::{Replay, Scene};
use crate::visual::styles::StyleTable;

use super::keys::seg;
use super::map_geom::wrap_lines;
use super::popups::simplepop_style::{font, four, mk_style, run, Tokens};
use super::Builder;

/// The panel's copy that never changes (`index.html:175`) and the two state-driven lines.
const TITLE: &str = "Connect Google Calendar";
/// `var(--sans)` resolves to Libre Franklin on every shipped profile (`base.css:45`).
const SANS: &str = "Libre Franklin";

pub struct Build {
    pub items: Vec<Arc<Item>>,
    /// The panel border box, screen space — the surface's own extent.
    pub panel: [f64; 4],
}

fn clamp(lo: f64, pct: f64, hi: f64, w: f64) -> f64 {
    (w * pct / 100.0).clamp(lo, hi)
}

/// WebKit's HINTED advance sum: each glyph's shaped advance rounds to a whole px (`text-width-and-
/// collation.md`: Libre Franklin snaps to 1/64 px for BODY text, but every centred run at these
/// sizes lands on whole-px pen positions, so the rounded sum is what centring must use).
fn hinted(rp: &mut Replay, text: &str, px: f64, weight: u32) -> f64 {
    // The kiosk's T2 seam shapes text UNhinted; WebKit lays these runs out with FreeType-HINTED pens,
    // which on this unit are ~2.4 % wider than the shaped sum at dashboard sizes: the 18 px
    // connection line's ink is 347.14 px against a shaped 339.35, and the 1024 h2 (30.72 px) is
    // 388 px against 379.5. K is that measured advance inflation — the one calibrated constant in
    // this painter; it never touches a box or a line height, only centring and wrap decisions.
    // The 38 px h2 is the exception (shaped 469.45 vs captured 471.1 = 0.36 %), so the inflation is
    // a SMALL-SIZE effect only.
    let k = if px > 35.0 { 1.0 } else { 1.025 };
    rp.measure_cached(text, SANS, weight, px as f32, 0.0).width as f64 * k
}

/// Paint the whole overlay for one presentation. `label` is the live countdown text
/// (`This connection expires in M:SS.`), which the frame loop re-shapes every second.
pub fn build(display: &Display, label: &str, vp: (f64, f64), styles: &StyleTable, rp: &mut Replay) -> Build {
    let (w, h) = vp;
    let tk = Tokens::of(styles);
    // `var(--bg)` is the page background; `Tokens` carries the surface palette, not this one.
    let bg = styles.vars.get("--bg").cloned().unwrap_or_else(|| "rgb(10, 10, 13)".to_string());
    let small = h <= 660.0;
    let mut b = Builder::new(w, h);
    let outer_pad = clamp(12.0, 2.0, 28.0, w);

    // --- #oauthdisplay: the fixed scrim (its own padding box; the panel is centred by the grid).
    let root = seg("div", &[], Some("oauthdisplay"), 0);
    let scrim = mk_style("rgba(0,0,0,0.72)", [0.0; 4], four(""), [0.0; 4], "", font(SANS, 16.0, "400", 16.0));
    b.push_box([0.0, 0.0, w, h], &scrim, &root);

    // --- .oauth-display-panel: width min(760px, 100% of the padded viewport), border-box.
    let panel_w = 760.0_f64.min(w - 2.0 * outer_pad);
    let ppad = if small { 14.0 } else { clamp(16.0, 2.8, 28.0, w) };
    let prad = if small { 18.0 } else { 22.0 };
    let inner_w = panel_w - 2.0 * ppad - 2.0; // border-box minus padding minus the 1 px borders

    let h2_px = clamp(24.0, 3.0, 38.0, w);
    let h2_lh = (h2_px * 1.1).floor();
    let p_px = clamp(14.0, 1.7, 18.0, w);
    let p_lh = (p_px * 1.35).floor();
    let fb_px = clamp(12.0, 1.35, 15.0, w);
    let fb_lh = (fb_px * 1.35).floor();

    // `max-width:58ch` — `ch` is the advance of "0" in the element's own font.
    // `max-width:58ch` (`oauth-display.css:6`) — the CAPTURE says `ch` resolves against the `p`
    // RULE's font-size (`clamp(14px,1.7vw,18px)`), NOT the `!important` font-size the fallback
    // longhand later overrides to `clamp(12px,1.35vw,15px)`: at 1920 the fallback's first line is
    // 637.3 px wide, i.e. 58 x the 18 px digit advance, and 58 x the 15 px one could never hold it.
    // `max-width:58ch` (`oauth-display.css:6`) with 1ch = the "0" advance of the FALLBACK's own
    // size. The two captures BRACKET the constant exactly:
    //   1920 (fb 15 px):    the capture's first line is "…, copy the" (91 chars, shaped 636.75 px)
    //                       and fits, so 58ch >= 636.75  ⇒ 1ch >= 0.7322 em;
    //   1024 (fb 13.824 px): the capture breaks BEFORE "the" (87 chars, shaped 561.92 fits; the
    //                       91-char candidate at 586.83 does NOT), so 58ch < 586.83 ⇒ < 0.7322 em.
    // Two different em constants for one CSS value is the HINTED-vs-shaped gap again (WebKit's 15 px
    // pens are 0.3 % wider than T2's), and it only decides one word on the narrow tier, so each tier
    // carries the measured value: 0.7322 em above 660 px height, 0.7125 em under it.
    let ch_em = if small { 0.71250 } else { 0.73220 };
    let ch = fb_px * ch_em;
    let p_w = (58.0 * ch).min(inner_w);
    let fb_w = (58.0 * ch).min(inner_w);

    // The two state-driven lines, wrapped at their own max-width (WebKit breaks at the shaped width).
    let connection = display.meta.title_line();
    let fallback = display.meta.fallback();
    // WRAP decisions use the UNinflated shaped width: the budget here is a CSS LENGTH (`58ch`),
    // which WebKit compares against its own layout width, so the hinted-vs-shaped gap that centring
    // has to absorb does not belong in this comparison (`hinted`'s K note).
    let mut m1 = |s: &str| rp.measure_cached(s, SANS, 600, p_px as f32, 0.0).width as f64;
    let conn_lines = wrap_lines(&connection, p_w, &mut m1);
    let mut m2 = |s: &str| rp.measure_cached(s, SANS, 600, fb_px as f32, 0.0).width as f64;
    let fb_lines = wrap_lines(&fallback, fb_w, &mut m2);

    // --- the QR box: fit-content = the image's used width, floored by min-width (CONTENT box).
    let qr_pad = clamp(12.0, 1.6, 18.0, w);
    let (qr_min, qr_margin, qr_img) = if small {
        ((0.43 * h).min(0.72 * w), 10.0, (0.47 * h).min(0.72 * w).min(460.0))
    } else {
        ((0.40 * h).min(0.70 * w), clamp(14.0, 2.0, 22.0, w), (0.52 * h).min(0.70 * w).min(560.0))
    };
    let (img_w, img_h) = match &display.qr {
        Some(px) => {
            let iw = qr_img.min(panel_w - 2.0 * ppad - 2.0 * qr_pad - 2.0);
            let ih = if px.width() > 0 { iw * px.height() as f64 / px.width() as f64 } else { 0.0 };
            (iw, ih)
        }
        None => (0.0, 0.0), // `<img hidden>` paints nothing; the wrap keeps its min size
    };
    let wrap_w = (img_w.max(qr_min)) + 2.0 * qr_pad;
    let wrap_h = (img_h.max(qr_min)) + 2.0 * qr_pad;

    // --- the panel's children stack (block flow, no margin collapsing through an overflow:auto BFC).
    let h2_top = ppad + 1.0;
    let conn_top = h2_top + h2_lh + 8.0;
    let wrap_top = conn_top + conn_lines.len() as f64 * p_lh + qr_margin;
    // Adjacent sibling margins COLLAPSE (`max(22,8)` at 1920, `max(10,8)` at 1024): the capture
    // puts the countdown line box exactly 22 / 10 px below the QR box.
    let cd_top = wrap_top + wrap_h + qr_margin;
    let fb_top = cd_top + p_lh + 8.0;
    let panel_h = fb_top + fb_lines.len() as f64 * fb_lh + ppad + 1.0;

    let px = ((w - panel_w) / 2.0).round();
    let py = ((h - panel_h) / 2.0).round();
    let key = seg("section", &["oauth-display-panel"], None, 0);
    // D52: the panel keeps the Balanced `0 22px 70px` halo (`oauth-display.css:6`); the Lite
    // `box-shadow:none` override is gone.
    let shadow = "0 22px 70px rgba(0,0,0,.42)";
    let panel = mk_style(&bg, [1.0; 4], four(&tk.line), [prad; 4], shadow, font(SANS, 16.0, "400", 16.0));
    b.push_box([px, py, panel_w, panel_h], &panel, &key);
    let cx = px + 1.0 + ppad; // the content box's left edge
    let mid = cx + inner_w / 2.0;

    // h2#oauthdisplay-title — centred, 800 weight, `--fg`.
    let h2_key = format!("{}~t0", seg("h2", &[], Some("oauthdisplay-title"), 0));
    let h2_w = hinted(rp, TITLE, h2_px, 800);
    run(&mut b, &h2_key, &tk.fg, SANS, h2_px, 800, h2_lh, mid - h2_w / 2.0, py + h2_top, TITLE, rp);

    // p#oauthdisplay-connection — `margin: 8px auto 0`, centred inside its own 58ch box.
    let conn_key = seg("p", &[], Some("oauthdisplay-connection"), 0);
    for (i, line) in conn_lines.iter().enumerate() {
        let lw = hinted(rp, line, p_px, 600);
        run(&mut b, &format!("{conn_key}~t{i}"), &tk.dim, SANS, p_px, 600, p_lh,
            mid - lw / 2.0, py + conn_top + i as f64 * p_lh, line, rp);
    }

    // div.oauth-display-qr-wrap + img#oauthdisplay-qr (always dark-on-white).
    let wrap_w0 = wrap_w.round();
    let wrap_x = (mid - wrap_w0 / 2.0).round();
    let wrap_key = seg("div", &["oauth-display-qr-wrap"], None, 0);
    let ws = mk_style("#ffffff", [0.0; 4], four(""), [14.0; 4], "0 2px 10px rgba(0,0,0,.24)", font(SANS, 16.0, "400", 16.0));
    b.push_box([wrap_x, py + wrap_top, wrap_w0, wrap_h.round()], &ws, &wrap_key);
    if let Some(px_map) = &display.qr {
        let iw = img_w.round();
        let ih = img_h.round();
        let ix = (mid - iw / 2.0).round();
        let iy = (py + wrap_top + qr_pad + (wrap_h - 2.0 * qr_pad - ih) / 2.0).round();
        let img_key = seg("img", &[], Some("oauthdisplay-qr"), 0);
        b.push_img([ix, iy, iw, ih], px_map.clone(), &img_key);
    }

    // p#oauthdisplay-countdown.oauth-display-countdown — 800 weight, `--fg`.
    // SAME-TAG sibling indexes are the capture's: connection `p[0]`, countdown `p[1]`, fallback `p[2]`.
    let cd_key = format!("{}~t0", seg("p", &["oauth-display-countdown"], Some("oauthdisplay-countdown"), 1));
    let cd_w = hinted(rp, label, p_px, 800);
    run(&mut b, &cd_key, &tk.fg, SANS, p_px, 800, p_lh, mid - cd_w / 2.0, py + cd_top, label, rp);

    // p#oauthdisplay-fallback.oauth-display-fallback — the smaller copy.
    let fb_key = seg("p", &["oauth-display-fallback"], Some("oauthdisplay-fallback"), 2);
    for (i, line) in fb_lines.iter().enumerate() {
        let lw = hinted(rp, line, fb_px, 600);
        run(&mut b, &format!("{fb_key}~t{i}"), &tk.dim, SANS, fb_px, 600, fb_lh,
            mid - lw / 2.0, py + fb_top + i as f64 * fb_lh, line, rp);
    }

    Build { items: b.finish("").items, panel: [px, py, panel_w, panel_h] }
}

/// The overlay's items over a base scene: the caller's frame composer appends them LAST (z 220 is
/// above every other layer), which is what `OverlaySlot::above` does.
pub fn over(base: &Scene, items: &[Arc<Item>]) -> Scene {
    let mut out = base.items.clone();
    out.extend(items.iter().cloned());
    base.with_items(out)
}

/// Is `it` an item this painter owns (used by the visual gate's owner-key join)?
pub fn owned(it: &Item) -> bool {
    it.owner.as_deref().is_some_and(|o| o.contains("oauthdisplay") || o.contains("oauth-display"))
        && !matches!(it.kind, Kind::Other)
}

/// Inspection: `(owner, [x, y, w, h])` of every BOX this painter emitted, in paint order.
pub fn boxes(items: &[Arc<Item>]) -> Vec<(String, [f64; 4])> {
    items.iter().filter_map(|it| match &it.kind {
        Kind::Box(b) => Some((it.owner.clone()?, [b.r[0] as f64, b.r[1] as f64, b.r[2] as f64, b.r[3] as f64])),
        _ => None,
    }).collect()
}

/// Inspection: `(owner, rect)` of the QR bitmap item (empty when the image has not arrived).
pub fn images(items: &[Arc<Item>]) -> Vec<(String, [f64; 4])> {
    items.iter().filter_map(|it| match &it.kind {
        Kind::Img(i) => Some((it.owner.clone()?, [i.r[0] as f64, i.r[1] as f64, i.r[2] as f64, i.r[3] as f64])),
        _ => None,
    }).collect()
}

/// Inspection: `(owner, string, first-glyph x, first-glyph y)` of every text run, in paint order.
pub fn texts(items: &[Arc<Item>]) -> Vec<(String, String, f64, f64)> {
    items.iter().filter_map(|it| match &it.kind {
        Kind::Text(t) => {
            let g0 = t.glyphs.first()?;
            Some((it.owner.clone()?, t.glyphs.iter().map(|g| g.0).collect::<String>(), g0.1 as f64, g0.2 as f64))
        }
        _ => None,
    }).collect()
}
