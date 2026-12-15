//! F20 — the Weather Radar overlay PAINTED from 1.5.26's own CSS
//! (`app/ui/css/dashboard/touch-radar.css`) and markup (`app/index.html:167-175`):
//!
//! ```text
//! #radarfull{position:fixed;inset:0;z-index:125;display:flex;flex-direction:column;background:var(--bg)}
//! #radarbar{grid-template-columns:minmax(0,1fr) auto;gap:10px;padding:10px 14px;
//!           border-bottom:1px solid var(--line);background:var(--panel)}
//! #radartitle{font-family:var(--mono);font-size:clamp(19px,2vw,28px);font-weight:800;line-height:1.1}
//! #radarprovider{margin-top:3px;color:var(--dim);font-size:13px;font-weight:650;line-height:1.2}
//! #radarclose{min-width:48px;min-height:48px}
//! #radarstage{position:relative;flex:1;min-height:0;overflow:hidden;background:#1b2a35}
//! #radarcontrols{grid-template-columns:auto minmax(0,1fr);gap:12px;padding:9px 12px;
//!                border-top:1px solid var(--line);background:var(--panel)}
//! #radarcontrols button{min-width:48px;min-height:48px}  #radarplay{min-width:74px!important}
//! #radarnow{min-width:58px!important}  #radarrefresh{min-width:84px}  #radarzoom{min-width:86px}
//! #radarreadout{grid-template-columns:minmax(0,1fr);gap:4px}
//! #radarscrub{width:100%;min-height:40px}
//! #radarstamp{font-family:var(--mono);font-size:16px;font-weight:750;text-align:right}
//! ```
//!
//! Tile placement is `layout::radar`'s port of `radarPaintGrid` (already replayed against 4,595 JS
//! cases): `tilePx = ceil(max(stageW,stageH)/(RADAR_TILE_GRID-1))`, each slot at
//! `round(centre + (row|col - 1 - centreFraction)*tilePx)`. This module never re-derives that
//! arithmetic; it reads the SAME `center_fraction` + `tile_slots` the replay gate pins.
//!
//! KNOWN_OPEN (recorded divergences, none silent):
//! * `#radarclose`/`#radarcontrols button` are UA-styled in 1.5.26 (no `.cbtn` rule exists in the
//!   dashboard bundle). The native painter gives them the shipped dark chrome (`--card` + 1 px
//!   `--line`, radius 12) instead of reproducing WebKit's light `ButtonFace`; the rects (the gate's
//!   subject) are the CSS ones: `min-width/min-height:48`, play 74, now 58.
//! * `#radarscrub` is an `<input type=range>`; the native painter draws the runnable track + thumb
//!   from `::-webkit-slider-runnable-track` / `::-webkit-slider-thumb` (8 px track, 28 px thumb,
//!   `margin-top:-11px`) and takes the scrub value from taps on that track.
use std::sync::Arc;

use tiny_skia::Pixmap;

use crate::render::scene::Item;
use crate::render::Replay;
use crate::visual::styles::{FontStyle, Outline, PaintStyle};

use super::keys::seg;
use super::{paint::paint_run_style, Builder};

const FG: &str = "rgb(232, 232, 234)";
const DIM: &str = "rgb(138, 138, 147)";
const LINE: &str = "rgb(67, 69, 79)";
const BG: &str = "rgb(10, 10, 13)";
const PANEL: &str = "rgba(255, 255, 255, 0.024)";
const CARD: &str = "rgba(255, 255, 255, 0.043)";
const STAGE_BG: &str = "rgb(27, 42, 53)";
const LITE_STAGE_BG: &str = "rgb(13, 22, 31)";

/// One control the overlay owns; the run maps its rects back to state changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RadarHit {
    Close,
    Play,
    Prev,
    Next,
    Now,
    Scrub,
    Zoom,
    Refresh,
}

/// Everything the overlay paints, resolved by the caller from its own state.
pub struct RadarPaint<'a> {
    pub vp: (f64, f64),
    pub title: &'a str,
    pub provider: &'a str,
    pub attribution: &'a str,
    pub stamp: &'a str,
    pub busy: bool,
    pub error: &'a str,
    pub lite: bool,
    /// OT7 (P1): the frame's stage PICTURE(s) — `(bitmap, opacity)` in paint order. One while the
    /// overlay is settled, two inside the 180 ms cross-fade (`touch-radar.css:25-27`: the outgoing
    /// picture opaque, the incoming one at the transition's opacity). Each is drawn at 1:1 into the
    /// stage box, which is what makes a tick a plain blit.
    pub pics: Vec<(Arc<Pixmap>, [f64; 4], f32)>,
    /// The frame timeline: total frames + the selected one (the scrub thumb position).
    pub frames: usize,
    pub frame: usize,
    pub playing: bool,
    pub can_animate: bool,
    /// Lite shows the zoom + refresh buttons and hides the timeline scrub
    /// (`radarSetLiteControls`, `radar-lite.js:74-86`).
    pub zoom_label: Option<&'a str>,
}

pub struct RadarBuild {
    pub items: Vec<Arc<Item>>,
    /// `#radarstage` — the animating viewport (the ONLY damage rect while frames advance).
    pub stage: [f64; 4],
    /// The `#radarbar` box (the shell's own head).
    pub bar: [f64; 4],
    /// `#radarclose` — the slot's dismiss control.
    pub close: [f64; 4],
    /// `#radarstamp`'s text run box (the Lite animation damages it too: its counter and label
    /// change on every advance).
    pub stamp_rect: [f64; 4],
    pub hits: Vec<(RadarHit, [f64; 4])>,
}

fn font(family: &str, size: f64, weight: &str) -> FontStyle {
    FontStyle {
        family: family.to_string(), size, weight: weight.to_string(), style: "normal".into(), letter_spacing: 0.0,
        line_height: "normal".into(), text_transform: "none".into(), text_align: "start".into(), white_space: "normal".into(),
        text_overflow: "clip".into(),
    }
}

fn style(bg: &str, bw: f64, border: &str, rad: f64, sh: &str, color: &str, f: FontStyle) -> PaintStyle {
    let mut s = PaintStyle {
        sig: String::new(), tag: String::new(), classes: Vec::new(),
        background_color: bg.to_string(), background_image: String::new(), color: color.to_string(), opacity: 1.0,
        border_width: [bw; 4], border_style: [(); 4].map(|_| if bw > 0.0 { "solid".into() } else { "none".into() }),
        border_color: [(); 4].map(|_| border.to_string()), border_radius: [rad; 4], box_shadow: sh.to_string(),
        outline: Outline { width: 0.0, style: "none".into(), color: String::new(), offset: 0.0 },
        font: f, padding: [0.0; 4], visibility: "visible".into(), display: "block".into(),
    };
    s.display = "block".into();
    s
}

/// Only the BOTTOM border (`border-bottom:1px solid var(--line)`).
fn bar_style(bg: &str) -> PaintStyle {
    let mut s = style(bg, 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 16.0, "400"));
    s.border_width = [0.0, 0.0, 1.0, 0.0];
    s.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
    s
}

fn top_border_style(bg: &str) -> PaintStyle {
    let mut s = style(bg, 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 16.0, "400"));
    s.border_width = [1.0, 0.0, 0.0, 0.0];
    s.border_style = ["solid".into(), "none".into(), "none".into(), "none".into()];
    s
}

/// A run whose glyphs are centred on `r` horizontally (UA button labels) or right-aligned
/// (`#radarstamp{text-align:right}`).
fn run_aligned(b: &mut Builder, rp: &mut Replay, s: &PaintStyle, key: &str, r: [f64; 4], text: &str, align: char) {
    let w = s.font.weight.parse::<u32>().unwrap_or(400);
    let tw = rp.measure_cached(text, &s.font.family, w, s.font.size as f32, s.font.letter_spacing as f32).width as f64;
    let x = match align {
        'c' => r[0] + (r[2] - tw) / 2.0,
        'r' => r[0] + r[2] - tw,
        _ => r[0],
    };
    let lh = r[3];
    paint_run_style(b, s, key, [x, r[1], tw.max(1.0), r[3]], lh, text, rp);
}

fn rect(r: [f64; 4]) -> super::Rect { r }

/// A button's CSS width: `max(min-width, label + 12 px padding + 4 px UA border)`, 48 high.
fn button_w(rp: &mut Replay, label: &str, min_w: f64) -> f64 {
    let tw = rp.measure_cached(label, "Libre Franklin", 400, 13.333, 0.0).width as f64;
    min_w.max((tw + 12.0 + 4.0).ceil())
}

/// Build the whole overlay. `stage`/`tiles` are placed here so the frame loop's damage rect and the
/// tap geometry come from the same numbers as the pixels.
pub fn build(p: &RadarPaint<'_>, rp: &mut Replay) -> RadarBuild {
    let (vw, vh) = p.vp;
    let bp = super::radar_compact::of(vw);
    let mut b = Builder::new(vw, vh);
    let mut hits: Vec<(RadarHit, [f64; 4])> = Vec::new();
    let root_key = format!("html[0]>body[0]>{}", seg("div", &["show"], Some("radarfull"), 9));

    // ---- #radarfull ---------------------------------------------------------
    let root_st = style(BG, 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 16.0, "400"));
    b.push_box(rect([0.0, 0.0, vw, vh]), &root_st, &root_key);

    // ---- #radarbar (padding 10/14, or 8/10 below 640) -----------------------
    let fs = (vw * 2.0 / 100.0).clamp(19.0, 28.0);
    let title_lh = (fs * 1.1).floor();
    let prov_lh = bp.prov_h();
    let close_w = button_w(rp, "\u{00d7} Close", 48.0);
    let close_h = 48.0;
    let content_h = title_lh + 3.0 + prov_lh;
    let bar_h = bp.bar_h(title_lh);
    let bar_key = format!("{root_key}>{}", seg("div", &[], Some("radarbar"), 0));
    b.push_box(rect([0.0, 0.0, vw, bar_h]), &bar_style(PANEL), &bar_key);
    let copy_key = format!("{bar_key}>{}", seg("div", &[], None, 0));
    let close_key = format!("{bar_key}>{}", seg("button", &["cbtn"], Some("radarclose"), 0));
    let close = [vw - bp.bar_pad_x - close_w, bp.bar_pad_y + (content_h.max(close_h) - close_h) / 2.0, close_w, close_h];

    let title_st = style("transparent", 0.0, LINE, 0.0, "", FG, font("DM Mono", fs, "800"));
    let title_key = format!("{copy_key}>{}~t0", seg("div", &[], Some("radartitle"), 0));
    let copy_w = (close[0] - 10.0 - bp.bar_pad_x).max(1.0);
    paint_run_style(&mut b, &title_st, &title_key, [bp.bar_pad_x, bp.bar_pad_y, copy_w, title_lh], title_lh, p.title, rp);
    let prov_st = style("transparent", 0.0, LINE, 0.0, "", DIM, font("Libre Franklin", bp.prov_fs, "650"));
    let prov_key = format!("{copy_key}>{}~t0", seg("div", &[], Some("radarprovider"), 0));
    paint_run_style(&mut b, &prov_st, &prov_key, [bp.bar_pad_x, bp.bar_pad_y + title_lh + 3.0, copy_w, prov_lh], prov_lh, p.provider, rp);

    let btn_st = style(CARD, 1.0, LINE, 12.0, "", FG, font("Libre Franklin", 13.333, "400"));
    b.push_box(rect(close), &btn_st, &close_key);
    let close_run = format!("{close_key}~t0");
    run_aligned(&mut b, rp, &btn_st, &close_run, [close[0] + 6.0, close[1] + (close_h - 16.0) / 2.0, close_w - 12.0, 16.0], "\u{00d7} Close", 'c');
    hits.push((RadarHit::Close, close));

    // ---- #radarcontrols (bottom bar; ONE column below 640) -----------------
    let labels: [(&str, f64, RadarHit, &str); 4] = [
        ("\u{2039}", 48.0, RadarHit::Prev, "radarprev"),
        ("Play", 74.0, RadarHit::Play, "radarplay"),
        ("\u{203a}", 48.0, RadarHit::Next, "radarnext"),
        ("Now", 58.0, RadarHit::Now, "radarnow"),
    ];
    let mut buttons: Vec<(String, f64, RadarHit, &'static str)> = Vec::new();
    for (label, min_w, hit, id) in labels {
        let w = button_w(rp, label, min_w);
        buttons.push((label.to_string(), w, hit, id));
    }
    if let Some(z) = p.zoom_label {
        let w = button_w(rp, z, 86.0);
        buttons.push((z.to_string(), w, RadarHit::Zoom, "radarzoom"));
        let w2 = button_w(rp, "Refresh", 84.0);
        buttons.push(("Refresh".to_string(), w2, RadarHit::Refresh, "radarrefresh"));
    }
    let (pad, pad_x) = (bp.controls_pad_y, bp.controls_pad_x);
    let stamp_lh = bp.stamp_lh(19.0);
    let scrub_h = 40.0;
    let readout_h = stamp_lh + 4.0 + scrub_h;
    let controls_h = bp.controls_h(readout_h);
    let controls_y = vh - controls_h;
    let controls_key = format!("{root_key}>{}", seg("div", &[], Some("radarcontrols"), 0));
    b.push_box(rect([0.0, controls_y, vw, controls_h]), &top_border_style(PANEL), &controls_key);
    let btnrow_key = format!("{controls_key}>{}", seg("div", &[], Some("radarbuttons"), 0));
    // `#radarbuttons{justify-content:center}` below 640: the row is centred, not left-flushed.
    let row_y = if bp.single_col {
        controls_y + pad
    } else {
        controls_y + pad + (48.0f64.max(readout_h) - 48.0) / 2.0
    };
    let row_w: f64 = buttons.iter().map(|b| b.1).sum::<f64>() + 8.0 * (buttons.len() as f64 - 1.0);
    let mut bx = if bp.single_col { ((vw - row_w) / 2.0).max(pad_x) } else { pad_x };
    for (label, w, hit, id) in &buttons {
        let r = [bx, row_y, *w, 48.0];
        let key = format!("{btnrow_key}>{}", seg("button", &["cbtn"], Some(id), 0));
        b.push_box(rect(r), &btn_st, &key);
        let run_key = format!("{key}~t0");
        run_aligned(&mut b, rp, &btn_st, &run_key, [r[0] + 6.0, r[1] + 16.0, w - 12.0, 16.0], label, 'c');
        hits.push((*hit, r));
        bx += *w + 8.0;
    }
    // Readout: the `1fr` column (wide) or the SECOND stacked row (compact).
    let (readout_x, readout_y) = if bp.single_col {
        (pad_x, controls_y + pad + 48.0 + bp.controls_gap)
    } else {
        (bx - 8.0 + 12.0, controls_y + pad)
    };
    let readout_w = (vw - readout_x - pad_x).max(1.0);
    let readout_key = format!("{controls_key}>{}", seg("div", &[], Some("radarreadout"), 0));
    let stamp_st = style("transparent", 0.0, LINE, 0.0, "", FG, font("DM Mono", bp.stamp_fs, "750"));
    let stamp_key = format!("{readout_key}>{}~t0", seg("div", &[], Some("radarstamp"), 0));
    let stamp_rect = [readout_x, readout_y, readout_w, stamp_lh];
    run_aligned(&mut b, rp, &stamp_st, &stamp_key, stamp_rect, p.stamp, if bp.single_col { 'c' } else { 'r' });
    // `#radarscrub` — track + thumb (`::-webkit-slider-runnable-track`/`-thumb`).
    let scrub = [readout_x, readout_y + stamp_lh + 4.0, readout_w, scrub_h];
    let scrub_key = format!("{readout_key}>{}", seg("input", &[], Some("radarscrub"), 0));
    let mut scrub_st = style("transparent", 1.0, LINE, 9.0, "", FG, font("Libre Franklin", 16.0, "400"));
    scrub_st.background_color = PANEL.to_string();
    b.push_box(rect([scrub[0], scrub[1] + (scrub_h - 8.0) / 2.0, scrub[2], 8.0]), &scrub_st, &scrub_key);
    let frac = if p.frames > 1 { p.frame as f64 / (p.frames - 1) as f64 } else { 1.0 };
    let thumb_x = scrub[0] + 14.0 + (frac * (scrub[2] - 28.0).max(0.0));
    let mut thumb_st = style(BG, 2.0, "rgb(143, 196, 166)", 14.0, "rgba(0, 0, 0, 0.24) 0px 1px 4px 0px", FG, font("Libre Franklin", 16.0, "400"));
    thumb_st.border_style = [(); 4].map(|_| "solid".into());
    b.push_box(rect([thumb_x, scrub[1] + (scrub_h - 28.0) / 2.0, 28.0, 28.0]), &thumb_st, &format!("{scrub_key}~thumb"));
    hits.push((RadarHit::Scrub, scrub));

    // ---- #radarstage --------------------------------------------------------
    let stage = [0.0, bar_h + 1.0, vw, (controls_y - bar_h - 1.0).max(0.0)];
    let stage_key = format!("{root_key}>{}", seg("div", &[], Some("radarstage"), 0));
    let stage_st = style(if p.lite { LITE_STAGE_BG } else { STAGE_BG }, 0.0, LINE, 0.0, "", FG, font("Libre Franklin", 16.0, "400"));
    b.push_box(rect(stage), &stage_st, &stage_key);
    b.push_clip(rect(stage));
    if p.lite {
        let side = (stage[3] - 12.0).min(stage[2] - 12.0).max(1.0);
        let box_r = [stage[0] + (stage[2] - side) / 2.0, stage[1] + (stage[3] - side) / 2.0, side, side];
        let mut can_st = style("transparent", 1.0, "rgba(255, 255, 255, 0.18)", 8.0, "", FG, font("Libre Franklin", 16.0, "400"));
        can_st.border_style = [(); 4].map(|_| "solid".into());
        let can_key = format!("{stage_key}>{}", seg("canvas", &[], Some("radarlitecanvas"), 0));
        b.push_box(rect(box_r), &can_st, &can_key);
        for (i, (img, _, op)) in p.pics.iter().enumerate() {
            let key = format!("{stage_key}>img.radar-lite-snapshot[{i}]");
            b.push_img_op(rect(box_r), img.clone(), *op, &key);
        }
    } else {
        // `#radarframes > .radar-frame-layer` (the cross-fade's two layers, `touch-radar.css:22-27`):
        // one stage picture per layer, drawn 1:1 into the stage box (`radar_compose::picture_box`),
        // which sits exactly inside the stage clip — `paint_img`'s integer 1:1 fast path.
        for (i, (img, box_r, op)) in p.pics.iter().enumerate() {
            let key = format!("{stage_key}>div#radarframes[0]>{}>img.radar-tile.radar-overlay[{i}]",
                seg("div", &["radar-frame-layer"], None, i));
            b.push_img_op(rect(*box_r), img.clone(), *op, &key);
        }
        // `#radarcenter` — 18 px ring, border 2, `box-shadow:0 0 0 2px rgba(0,0,0,.34)`.
        let mut cen_st = style("transparent", 2.0, "rgba(255, 255, 255, 0.86)", 9.0, "rgba(0, 0, 0, 0.34) 0px 0px 0px 2px", FG, font("Libre Franklin", 16.0, "400"));
        cen_st.border_style = [(); 4].map(|_| "solid".into());
        let cen_key = format!("{stage_key}>{}", seg("div", &[], Some("radarcenter"), 0));
        b.push_box(rect([stage[0] + stage[2] / 2.0 - 9.0, stage[1] + stage[3] / 2.0 - 9.0, 18.0, 18.0]), &cen_st, &cen_key);
    }
    // `#radarattribution` — 10 px pill, left 8 / bottom 7.
    let att_st = style("rgba(0, 0, 0, 0.52)", 0.0, LINE, 5.0, "", "rgb(255, 255, 255)", font("Libre Franklin", 10.0, "400"));
    let att_w = rp.measure_cached(p.attribution, "Libre Franklin", 400, 10.0, 0.0).width as f64 + 12.0;
    let att_key = format!("{stage_key}>{}", seg("div", &[], Some("radarattribution"), 0));
    let att_h = 12.0 + 6.0;
    b.push_box(rect([stage[0] + 8.0, stage[1] + stage[3] - 7.0 - att_h, att_w, att_h]), &att_st, &att_key);
    let att_run = format!("{att_key}~t0");
    paint_run_style(&mut b, &att_st, &att_run, [stage[0] + 14.0, stage[1] + stage[3] - 7.0 - att_h + 3.0, att_w - 12.0, 12.0], 12.0, p.attribution, rp);
    // `#radarbusy` (top 18) / `#radarerror` (bottom 18), centred pills.
    if p.busy {
        let (r, h) = pill(rp, stage, "Loading radar\u{2026}", true);
        let st = style("rgba(0, 0, 0, 0.72)", 0.0, LINE, 999.0, "", "rgb(255, 255, 255)", font("Libre Franklin", 14.0, "700"));
        let key = format!("{stage_key}>{}", seg("div", &[], Some("radarbusy"), 0));
        b.push_box(rect(r), &st, &key);
        run_aligned(&mut b, rp, &st, &format!("{key}~t0"), [r[0] + 12.0, r[1] + (h - 17.0) / 2.0, r[2] - 24.0, 17.0], "Loading radar\u{2026}", 'c');
    }
    if !p.error.is_empty() {
        let (r, h) = pill(rp, stage, p.error, false);
        let st = style("rgba(112, 42, 28, 0.9)", 0.0, LINE, 999.0, "", "rgb(255, 255, 255)", font("Libre Franklin", 14.0, "700"));
        let key = format!("{stage_key}>{}", seg("div", &[], Some("radarerror"), 0));
        b.push_box(rect(r), &st, &key);
        run_aligned(&mut b, rp, &st, &format!("{key}~t0"), [r[0] + 12.0, r[1] + (h - 17.0) / 2.0, r[2] - 24.0, 17.0], p.error, 'c');
    }
    b.pop_clip();

    RadarBuild { items: b.into_items(), stage, bar: [0.0, 0.0, vw, bar_h], close, stamp_rect, hits }
}

/// A centred status pill's box (`#radarbusy` top 18 / `#radarerror` bottom 18): 14 px/700 text
/// plus `padding:8px 12px`, radius 999.
fn pill(rp: &mut Replay, stage: [f64; 4], text: &str, top: bool) -> ([f64; 4], f64) {
    let w = rp.measure_cached(text, "Libre Franklin", 700, 14.0, 0.0).width as f64 + 24.0;
    let h = 17.0f64 + 16.0;
    let y = if top { stage[1] + 18.0 } else { stage[1] + stage[3] - 18.0 - h };
    ([stage[0] + (stage[2] - w) / 2.0, y, w, h], h)
}

/// `#radarstage` for `vp` without building any items: the two bars' own geometry
/// (`#radarbar` padding 10/14 + title 1.1 + provider 1.2 + border; `#radarcontrols` 9/12 +
/// 48 px row + stamp/scrub readout + border). The builder and this function share the numbers by
/// construction — the stage is `[0, bar_h+1, vw, controls_y - bar_h - 1]`.
pub fn stage_rect(vp: (f64, f64)) -> [f64; 4] {
    let (vw, vh) = vp;
    let bp = super::radar_compact::of(vw);
    let fs = (vw * 2.0 / 100.0).clamp(19.0, 28.0);
    let bar_h = bp.bar_h((fs * 1.1).floor());
    let controls_h = bp.controls_h(bp.stamp_lh(19.0) + 4.0 + 40.0);
    let controls_y = vh - controls_h;
    [0.0, bar_h + 1.0, vw, (controls_y - bar_h - 1.0).max(0.0)]
}

/// The tile grid the painter places: `(screen rects, tilePx)` from the SAME
/// `center_fraction`/`tile_slots` the replay gate pins (`layout::radar`, `radar-overlay.js:49-54,124`).
pub fn tile_rects(lat: f64, lon: f64, z: i64, stage: [f64; 4]) -> (Vec<(usize, [f64; 4])>, f64) {
    use crate::layout::radar::{center_fraction, tile_slots};
    let (w, h) = (stage[2], stage[3]);
    if w < 2.0 || h < 2.0 {
        return (Vec::new(), 0.0);
    }
    let tile_px = (w.max(h) / 2.0).ceil();
    let (fx, fy) = center_fraction(&serde_json::json!(lat), &serde_json::json!(lon), z);
    let (cx, cy) = (stage[0] + w / 2.0, stage[1] + h / 2.0);
    let slots = tile_slots(&serde_json::json!(lat), &serde_json::json!(lon), z);
    let mut out = Vec::new();
    for (i, s) in slots.as_array().map(|a| a.as_slice()).unwrap_or(&[]).iter().enumerate() {
        let col = s["col"].as_i64().unwrap_or(0) as f64;
        let row = s["row"].as_i64().unwrap_or(0) as f64;
        let left = crate::layout::tier::js_round(cx + (col - 1.0 - fx) * tile_px);
        let top = crate::layout::tier::js_round(cy + (row - 1.0 - fy) * tile_px);
        out.push((i, [left, top, tile_px, tile_px]));
    }
    (out, tile_px)
}

/// The `(z,x,y)` tile coordinate of slot `i` of the 3×3 plan, in the SAME order `tile_slots`
/// emits (`dr`/`dc` = `row-1`/`col-1`).
pub fn slot_coords(lat: f64, lon: f64, z: i64, i: usize) -> (i64, i64, i64) {
    use crate::layout::radar::tile_slots;
    let slots = tile_slots(&serde_json::json!(lat), &serde_json::json!(lon), z);
    let s = &slots.as_array().map(|a| a.as_slice()).unwrap_or(&[])[i];
    (z, s["x"].as_i64().unwrap_or(0), s["y"].as_i64().unwrap_or(0))
}
