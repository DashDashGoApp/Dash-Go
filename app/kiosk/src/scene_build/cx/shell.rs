//! The console's frame: the top bar, the section rail, the page list and the scrolling page.
use std::rc::Rc;

use super::ink::Ink;
use super::kit::{line_h, Cx};
use super::status::status;
use crate::kiosk::apps::control_tabs::Tab;
use crate::kiosk::apps::control_ui::pages;
use crate::scene_build::control::{ControlSpec, Painter};
use crate::scene_build::Rect;

pub(crate) struct Frame {
    pub close: Rect,
    pub page: Rect,
    pub content_h: f64,
}

fn tab_icon(t: Tab) -> &'static str {
    match t {
        Tab::Overview => "home",
        Tab::Display => "display",
        Tab::Calendars => "cal",
        Tab::Content => "msg",
        Tab::Settings => "gear",
        Tab::System => "sys",
    }
}

fn tab_name(t: Tab) -> &'static str {
    match t {
        Tab::Overview => "Overview",
        Tab::Display => "Display",
        Tab::Calendars => "Calendars",
        Tab::Content => "Messages",
        Tab::Settings => "Settings",
        Tab::System => "System",
    }
}

/// The narrow layout, for panels that cannot hold the rail, the list and a readable page.
pub(crate) fn small(panel: Rect) -> bool {
    panel[2] < 1200.0
}

fn cx<'c, 'p>(p: &'c mut Painter<'p>, s: &'c ControlSpec, ink: &Rc<Ink>, r: Rect, sm: bool, root: &str) -> Cx<'c, 'p> {
    let armed = s.ui.armed.as_ref().map(|(t, _)| t.as_str());
    let osk = s.settings_page.and_then(|v| v.osk).or(s.content.and_then(|c| c.osk.as_ref())).or(s.hsc_edit.and_then(|e| e.osk));
    Cx { p, ink: ink.clone(), x: r[0], w: r[2], y: r[1], sm, armed, osk, root: root.into(), n: 0 }
}

pub(crate) fn paint(p: &mut Painter, s: &ControlSpec, panel: Rect, root: &str) -> Frame {
    let ink = Rc::new(Ink::of(s.theme));
    let sm = small(panel);
    let (top_h, rail_w, list_w) = if sm { (56.0, 76.0, 206.0) } else { (72.0, 104.0, 300.0) };
    let (x0, y0, w0, h0) = (panel[0] + 1.0, panel[1] + 1.0, panel[2] - 2.0, panel[3] - 2.0);
    let solo = pages(s.tab).len() == 1;
    let list_w = if solo { 0.0 } else { list_w };
    let close;
    {
        let mut c = cx(p, s, &ink, [x0, y0, w0, h0], sm, &format!("{root}>cx-frame"));
        close = top(&mut c, s, [x0, y0, w0, top_h], solo);
        rail(&mut c, s, [x0, y0 + top_h, rail_w, h0 - top_h]);
        if !solo {
            list(&mut c, s, [x0 + rail_w, y0 + top_h, list_w, h0 - top_h]);
        }
    }
    let left = rail_w + list_w;
    let page = [x0 + left, y0 + top_h, w0 - left, h0 - top_h];
    let (px, pt, pb) = if sm { (16.0, 14.0, 18.0) } else { (28.0, 22.0, 26.0) };
    let inner = [page[0] + px, page[1] + pt - s.scroll, page[2] - 2.0 * px, 0.0];
    p.b.push_clip_port(page);
    p.clip = Some(page);
    p.b.set_scroll(s.scroll);
    let bottom = {
        let mut c = cx(p, s, &ink, inner, sm, &format!("{root}>cx-{}", s.tab.slug()));
        super::page(&mut c, s);
        c.y
    };
    p.clip = None;
    p.b.pop_clip();
    Frame { close, page, content_h: bottom + s.scroll - page[1] + pb }
}

fn top(c: &mut Cx<'_, '_>, s: &ControlSpec, r: Rect, solo: bool) -> Rect {
    let ink = c.ink.clone();
    c.fill([r[0], r[1] + r[3] - 1.0, r[2], 1.0], &ink.soft, 0.0);
    let (pad, px) = if c.sm { (18.0, 19.0) } else { (28.0, 22.0) };
    let title = if solo { "Dashboard Control" } else { tab_name(s.tab) };
    let tw = c.text(r[0] + pad, r[1], r[2] * 0.4, r[3], title, px, 800, &ink.fg);
    let close = [r[0] + r[2] - 14.0 - 52.0, r[1] + (r[3] - 52.0) / 2.0, 52.0, 52.0];
    c.icon("x", close[0] + 14.0, close[1] + 14.0, 24.0, &ink.dim);
    c.hit(close, "close");
    let armed = c.armed.is_some();
    let msg = if armed { "Tap again within 5 seconds to confirm" } else { s.msg };
    if !msg.is_empty() {
        let left = r[0] + pad + tw + 28.0;
        let avail = close[0] - 16.0 - left;
        let mut ls = c.lines(msg, 15.0, 400, avail);
        let max = ((r[3] - 8.0) / line_h(15.0)).floor() as usize;
        // What does not fit joins the last line, which ends in an ellipsis.
        if ls.len() > max {
            let rest = ls.split_off(max - 1).join(" ");
            ls.push(rest);
        }
        let h = ls.len() as f64 * line_h(15.0);
        let col = if armed { &ink.today } else { &ink.dim };
        for (i, l) in ls.iter().enumerate() {
            let lw = c.tw(l, 15.0, 400).min(avail);
            c.text(close[0] - 16.0 - lw, r[1] + (r[3] - h) / 2.0 + i as f64 * line_h(15.0), avail, line_h(15.0), l, 15.0, 400, col);
        }
    }
    close
}

fn rail(c: &mut Cx<'_, '_>, s: &ControlSpec, r: Rect) {
    let ink = c.ink.clone();
    c.fill([r[0] + r[2] - 1.0, r[1], 1.0, r[3]], &ink.soft, 0.0);
    let (px, py, h, gap, fs) = if c.sm { (5.0, 6.0, 76.0, 2.0, 12.5) } else { (8.0, 10.0, 78.0, 4.0, 14.0) };
    for (i, t) in Tab::ALL.iter().enumerate() {
        let b = [r[0] + px, r[1] + py + i as f64 * (h + gap), r[2] - 2.0 * px - 1.0, h];
        let on = *t == s.tab;
        if on {
            c.fill(b, &ink.sel, 12.0);
        }
        c.icon(tab_icon(*t), b[0] + (b[2] - 24.0) / 2.0, b[1] + h / 2.0 - 24.0, 24.0, if on { &ink.accent } else { &ink.dim });
        c.mid(super::kit::SANS, [b[0], b[1] + h / 2.0 + 5.0, b[2], 20.0], tab_name(*t), fs, 600, if on { &ink.fg } else { &ink.dim });
        c.hit(b, &format!("tab:{}", t.slug()));
    }
}

fn list(c: &mut Cx<'_, '_>, s: &ControlSpec, r: Rect) {
    let ink = c.ink.clone();
    c.fill([r[0] + r[2] - 1.0, r[1], 1.0, r[3]], &ink.soft, 0.0);
    let (pad, ip, h, t, d) = if c.sm { (6.0, 10.0, 58.0, 15.0, 13.0) } else { (10.0, 14.0, 70.0, 17.0, 14.0) };
    for (i, pg) in pages(s.tab).iter().enumerate() {
        let b = [r[0] + pad, r[1] + pad + i as f64 * (h + 2.0), r[2] - 2.0 * pad - 1.0, h];
        if i == s.ui.page {
            c.fill(b, &ink.sel, 12.0);
        }
        let (st, warn) = status(s, pg.slug);
        let total = line_h(t) + if st.is_empty() { 0.0 } else { line_h(d) };
        let y = b[1] + (h - total) / 2.0;
        let w = b[2] - 2.0 * ip;
        c.text(b[0] + ip, y, w, line_h(t), pg.title, t, 600, &ink.fg);
        c.text(b[0] + ip, y + line_h(t), w, line_h(d), &st, d, 400, if warn { &ink.today } else { &ink.dim });
        c.hit(b, &format!("nav:{}/{}", s.tab.slug(), pg.slug));
    }
}
