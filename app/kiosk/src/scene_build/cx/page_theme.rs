//! Display > Theme: a large preview of the picked theme beside every theme, one group at a time.
use super::ctls::GAP;
use super::ink::Ink;
use super::kit::{Cx, MONO, RAD, SANS};
use super::rows::{btn, opt, row, switch, Ctl};
use crate::scene_build::control::ControlSpec;
use crate::scene_build::control_disp_thememeta::{theme_info, THEME_GROUP_ORDER};
use crate::scene_build::control_display::DisplayModel;
use crate::scene_build::Rect;

pub(crate) fn theme(cx: &mut Cx<'_, '_>, s: &ControlSpec) {
    cx.h2("Theme");
    let Some(d) = s.display.filter(|d| !d.themes.is_empty()) else {
        cx.lead("Reading themes\u{2026}");
        return;
    };
    let chosen = if d.chosen.is_empty() { d.current } else { d.chosen };
    if cx.sm {
        picked(cx, d, chosen);
        cx.gap(18.0);
        gallery(cx, s, d, chosen);
        return;
    }
    let (x, w) = (cx.x, cx.w);
    let a = cx.col(x, 430.0, |cx| picked(cx, d, chosen));
    let b = cx.col(x + 452.0, w - 452.0, |cx| gallery(cx, s, d, chosen));
    cx.y = a.max(b);
}

fn picked(cx: &mut Cx<'_, '_>, d: &DisplayModel, chosen: &str) {
    preview(cx, chosen);
    let (name, same) = (theme_info(chosen).0, chosen == d.current);
    let ink = cx.ink.clone();
    cx.gap(14.0);
    cx.text(cx.x, cx.y, cx.w, 30.0, &name, 22.0, 800, &ink.fg);
    cx.gap(32.0);
    let note = if same { "This is the active theme.".to_string() } else { format!("Preview only. The dashboard still uses {}.", theme_info(d.current).0) };
    cx.y += cx.para(cx.x, cx.y, cx.w, &note, 16.0, 400, &ink.dim) + 12.0;
    let act = if same { btn("Active", "theme:act:0").icon("ok").off(true) } else { btn(&format!("Apply {name}"), "theme:act:0").icon("ok").primary() };
    cx.flow(&[act]);
    cx.gap(16.0);
    let base = if chosen == d.base { vec![] } else { vec![btn(&format!("Use {name}"), "theme:act:2")] };
    cx.rows(vec![
        row("Seasonal rotation", "Holiday themes on their dates", vec![switch(d.seasonal, "theme:act:1")]),
        row("Between holidays", theme_info(d.base).0, base),
    ]);
}

/// A small dashboard in the theme's own colours.
fn preview(cx: &mut Cx<'_, '_>, slug: &str) {
    let t = Ink::of(slug);
    let r = [cx.x, cx.y, cx.w, 242.0];
    cx.bx(r, &t.bg, &cx.ink.line.clone(), 1.0, RAD);
    let side = 104.0;
    let marks = [&t.accent, &t.sat, &t.sun, &t.today];
    let (gw, gh) = (r[2] - side - 20.0, r[3] - 20.0);
    let (cw, ch) = ((gw - 18.0) / 7.0, (gh - 9.0) / 4.0);
    for i in 0..28usize {
        let (x, y) = (r[0] + 10.0 + (i % 7) as f64 * (cw + 3.0), r[1] + 10.0 + (i / 7) as f64 * (ch + 3.0));
        cx.bx([x, y, cw, ch], &t.card, if i == 9 { &t.today } else { &t.soft }, 1.0, 3.0);
        cx.text_in(MONO, x + 4.0, y + 3.0, cw - 6.0, 12.0, &(i + 1).to_string(), 9.0, 500, &t.dim);
        if i % 3 == 0 {
            cx.fill([x + 4.0, y + 18.0, cw - 8.0, 5.0], marks[i % 4], 2.0);
        }
        if i % 7 == 4 {
            cx.fill([x + 4.0, y + 26.0, cw - 8.0, 5.0], marks[(i + 2) % 4], 2.0);
        }
    }
    let x = r[0] + r[2] - side;
    cx.fill([x, r[1] + 1.0, 1.0, r[3] - 2.0], &t.soft, 0.0);
    for (dy, fam, s, px, weight, col) in [(10.0, MONO, "10:24", 20.0, 500, &t.fg), (36.0, SANS, "Wed, Dec 23", 10.0, 400, &t.dim), (60.0, MONO, "41\u{b0}", 20.0, 500, &t.today), (86.0, SANS, "Partly cloudy", 10.0, 400, &t.dim)] {
        cx.text_in(fam, x + 10.0, r[1] + dy, side - 14.0, px * 1.3, s, px, weight, col);
    }
    for (i, c) in marks.into_iter().enumerate() {
        cx.fill([x + 10.0, r[1] + 116.0 + 12.0 * i as f64, side - 20.0, 5.0], c, 2.0);
    }
    cx.y += r[3];
}

fn gallery(cx: &mut Cx<'_, '_>, s: &ControlSpec, d: &DisplayModel, chosen: &str) {
    let mut groups: Vec<&str> = THEME_GROUP_ORDER.to_vec();
    groups.push("Other");
    let count = |g: &str| d.themes.iter().filter(|t| theme_info(t).1 == g).count();
    groups.retain(|g| count(g) > 0);
    let group = if s.ui.theme_group.is_empty() { theme_info(chosen).1 } else { s.ui.theme_group.clone() };
    let chips: Vec<Ctl> = groups
        .iter()
        .map(|g| Ctl::Pill(opt(&format!("{g} {}", count(g)), format!("ui:group:{g}"), *g == group)))
        .collect();
    cx.flow(&chips);
    cx.gap(14.0);
    let list: Vec<&String> = d.themes.iter().filter(|t| theme_info(t).1 == group).collect();
    let cols = if cx.sm { 3 } else { 4 };
    let w = (cx.w - GAP * (cols - 1) as f64) / cols as f64;
    let h = 86.0;
    for (i, t) in list.iter().enumerate() {
        let r = [cx.x + (i % cols) as f64 * (w + GAP), cx.y + (i / cols) as f64 * (h + GAP), w, h];
        swatch(cx, r, t, *t == chosen, *t == d.current);
    }
    cx.y += list.len().div_ceil(cols) as f64 * (h + GAP) - GAP;
}

fn swatch(cx: &mut Cx<'_, '_>, r: Rect, slug: &str, on: bool, active: bool) {
    let ink = cx.ink.clone();
    let t = Ink::of(slug);
    cx.bx(r, &ink.bg, if on { &ink.accent } else { &ink.soft }, if on { 2.0 } else { 1.0 }, 10.0);
    let a = [r[0] + 6.0, r[1] + 6.0, r[2] - 12.0, 44.0];
    cx.bx(a, &t.bg, &ink.soft, 1.0, 6.0);
    let aw = cx.tw("Aa", 17.0, 800);
    let x0 = a[0] + (a[2] - aw - 4.0 * 18.0) / 2.0;
    cx.text(x0, a[1], aw + 1.0, a[3], "Aa", 17.0, 800, &t.fg);
    for (i, c) in [&t.accent, &t.today, &t.sat, &t.sun].into_iter().enumerate() {
        cx.fill([x0 + aw + 7.0 + 18.0 * i as f64, a[1] + 16.0, 11.0, 11.0], c, 5.5);
    }
    let tw = if active { r[2] - 42.0 } else { r[2] - 18.0 };
    cx.text(r[0] + 9.0, r[1] + 54.0, tw, 24.0, &theme_info(slug).0, 14.0, 600, &ink.fg);
    if active {
        cx.icon("ok", r[0] + r[2] - 28.0, r[1] + 57.0, 18.0, &ink.accent);
    }
    cx.hit(r, &format!("theme:pick:{slug}"));
}
