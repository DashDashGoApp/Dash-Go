//! The console's layout primitives. A page is a list of groups; a group is a box of rows; a row is
//! a title, a line of detail and its controls. Everything measures itself, so a page is written
//! once and lays out at 1920x1080 and 1024x600: controls that do not fit beside their text drop
//! under it, and choices that do not fit on one line wrap into a grid.
use std::rc::Rc;

use super::icons;
use super::ink::Ink;
use crate::scene_build::control::{font, style, Painter};
use crate::scene_build::control_set::OskField;
use crate::scene_build::control_wrap::wrap_text;
use crate::scene_build::Rect;

pub(crate) const SANS: &str = "Libre Franklin";
pub(crate) const MONO: &str = "DM Mono";
/// Every control's minimum touch height.
pub(crate) const TAP: f64 = 48.0;
pub(crate) const RAD: f64 = 12.0;

pub(crate) struct Cx<'c, 'p> {
    pub p: &'c mut Painter<'p>,
    pub ink: Rc<Ink>,
    pub x: f64,
    pub w: f64,
    pub y: f64,
    /// The 1024x600 tier.
    pub sm: bool,
    /// The tag whose second tap is being waited for.
    pub armed: Option<&'c str>,
    /// The live keyboard's field.
    pub osk: Option<&'c OskField>,
    pub root: String,
    pub n: usize,
}

impl Cx<'_, '_> {
    /// A build-unique owner key. Paint order is stable for one state, so the frame diff pairs items.
    fn key(&mut self, kind: &str) -> String {
        self.n += 1;
        format!("{}>{kind}[{}]", self.root, self.n)
    }

    pub fn bx(&mut self, r: Rect, bg: &str, border: &str, bw: f64, rad: f64) {
        let k = self.key("cx-box");
        self.p.boxy(r, &style(bg, "", bw, border, rad, "", border, font(SANS, 14.0, "400", 0.0)), &k);
    }

    pub fn fill(&mut self, r: Rect, bg: &str, rad: f64) {
        self.bx(r, bg, bg, 0.0, rad);
    }

    pub fn tw(&mut self, s: &str, px: f64, weight: u32) -> f64 {
        self.tw_in(s, SANS, px, weight)
    }

    pub fn tw_in(&mut self, s: &str, fam: &str, px: f64, weight: u32) -> f64 {
        self.p.rp.measure_cached(s, fam, weight, px as f32, 0.0).caret.last().copied().unwrap_or(0.0) as f64
    }

    /// One line of text in the line box `[x, y, w, lh]`, cut with an ellipsis when it does not fit.
    #[allow(clippy::too_many_arguments)]
    pub fn text_in(&mut self, fam: &str, x: f64, y: f64, w: f64, lh: f64, s: &str, px: f64, weight: u32, color: &str) -> f64 {
        if s.is_empty() || w <= 0.0 {
            return 0.0;
        }
        let full = self.tw_in(s, fam, px, weight);
        let (shown, tw) = if full <= w + 0.5 { (s.to_string(), full) } else { self.cut(s, fam, px, weight, w) };
        let k = self.key("cx-text");
        let st = style("transparent", "", 0.0, color, 0.0, "", color, font(fam, px, &weight.to_string(), 0.0));
        self.p.run([x, y, tw.max(1.0), lh], &shown, &st, &k);
        tw
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f64, y: f64, w: f64, lh: f64, s: &str, px: f64, weight: u32, color: &str) -> f64 {
        self.text_in(SANS, x, y, w, lh, s, px, weight, color)
    }

    fn cut(&mut self, s: &str, fam: &str, px: f64, weight: u32, w: f64) -> (String, f64) {
        let chars: Vec<char> = s.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi).div_ceil(2);
            let t: String = chars[..mid].iter().collect::<String>().trim_end().to_string() + "\u{2026}";
            if self.tw_in(&t, fam, px, weight) <= w { lo = mid } else { hi = mid - 1 }
        }
        let t = chars[..lo].iter().collect::<String>().trim_end().to_string() + "\u{2026}";
        let tw = self.tw_in(&t, fam, px, weight);
        (t, tw)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn mid(&mut self, fam: &str, r: Rect, s: &str, px: f64, weight: u32, color: &str) {
        let tw = self.tw_in(s, fam, px, weight).min(r[2]);
        self.text_in(fam, r[0] + (r[2] - tw) / 2.0, r[1], r[2].min(tw + 1.0), r[3], s, px, weight, color);
    }

    pub fn lines(&mut self, s: &str, px: f64, weight: u32, w: f64) -> Vec<String> {
        if s.is_empty() { Vec::new() } else { wrap_text(self.p, s, SANS, weight, px, w.max(20.0)) }
    }

    /// Wrapped text at `(x, y)`; returns its height.
    #[allow(clippy::too_many_arguments)]
    pub fn para(&mut self, x: f64, y: f64, w: f64, s: &str, px: f64, weight: u32, color: &str) -> f64 {
        let lh = line_h(px);
        let ls = self.lines(s, px, weight, w);
        for (i, l) in ls.iter().enumerate() {
            self.text(x, y + i as f64 * lh, w + 4.0, lh, l, px, weight, color);
        }
        ls.len() as f64 * lh
    }

    pub fn icon(&mut self, name: &str, x: f64, y: f64, size: f64, color: &str) {
        let svg = icons::svg(name, color);
        self.svg([x, y, size, size], &svg);
    }

    /// Integer origin: the renderer copies an unscaled raster at whole pixels.
    pub fn svg(&mut self, r: Rect, svg: &str) {
        if self.p.dry {
            return;
        }
        let k = self.key("cx-svg");
        self.p.b.push_svg([r[0].round(), r[1].round(), r[2], r[3]], svg, &k);
    }

    pub fn hit(&mut self, r: Rect, tag: &str) {
        self.p.hit(r, tag);
    }

    pub fn is_armed(&self, tag: &str) -> bool {
        self.armed == Some(tag)
    }

    // ---- page furniture -----------------------------------------------------------------------

    pub fn gap(&mut self, h: f64) {
        self.y += h;
    }

    pub fn h2(&mut self, s: &str) {
        let fg = self.ink.fg.clone();
        self.text(self.x, self.y, self.w, 28.0, s, 22.0, 800, &fg);
        self.y += 38.0;
    }

    pub fn lead(&mut self, s: &str) {
        let dim = self.ink.dim.clone();
        self.y += self.para(self.x, self.y, self.w.min(820.0), s, 16.0, 400, &dim) + 14.0;
    }

    /// A group heading with an optional quiet note beside it (under it when it does not fit).
    pub fn group(&mut self, title: &str, note: &str) {
        self.y += if self.sm { 16.0 } else { 20.0 };
        let (fg, dim) = (self.ink.fg.clone(), self.ink.dim.clone());
        let tw = self.text(self.x, self.y, self.w, 22.0, title, 16.0, 800, &fg);
        if !note.is_empty() {
            let nw = self.tw(note, 14.0, 400);
            if tw + 10.0 + nw <= self.w {
                self.text(self.x + tw + 10.0, self.y + 1.0, nw + 1.0, 22.0, note, 14.0, 400, &dim);
            } else {
                self.y += 24.0;
                self.y += self.para(self.x, self.y, self.w, note, 14.0, 400, &dim) - 20.0;
            }
        }
        self.y += 30.0;
    }

    /// Run `f` in the column `[x, w]` from the current top; returns the bottom it reached.
    pub fn col(&mut self, x: f64, w: f64, f: impl FnOnce(&mut Self)) -> f64 {
        let (ox, ow, oy) = (self.x, self.w, self.y);
        (self.x, self.w) = (x, w);
        f(self);
        let bottom = self.y;
        (self.x, self.w, self.y) = (ox, ow, oy);
        bottom
    }

    /// A text field. The live keyboard's text and caret replace the stored value while it is open.
    pub fn field(&mut self, r: Rect, tag: &str, value: &str, placeholder: &str) {
        let live = self.osk.filter(|o| o.tag == tag).map(|o| (o.text.clone(), o.caret));
        let ink = self.ink.clone();
        let border = if live.is_some() { &ink.accent } else { &ink.line };
        self.bx(r, &ink.raise, border, if live.is_some() { 2.0 } else { 1.0 }, 10.0);
        let (x, w) = (r[0] + 16.0, r[2] - 32.0);
        let text = live.as_ref().map(|l| l.0.as_str()).unwrap_or(value);
        // A long value shows the part the caret is in, not its beginning.
        let caret = live.as_ref().map(|l| l.1.min(text.chars().count()));
        let mut from = 0usize;
        if let Some(c) = caret {
            let head: Vec<char> = text.chars().take(c).collect();
            while from < head.len() && self.tw(&head[from..].iter().collect::<String>(), 17.0, 400) > w - 4.0 {
                from += 1;
            }
        }
        let shown: String = text.chars().skip(from).collect();
        if shown.is_empty() {
            self.text(x, r[1], w, r[3], placeholder, 17.0, 400, &ink.dim);
        } else {
            self.text(x, r[1], w, r[3], &shown, 17.0, 400, &ink.fg);
        }
        if let Some(c) = caret {
            let head: String = text.chars().skip(from).take(c - from).collect();
            let cx = x + self.tw(&head, 17.0, 400);
            self.fill([cx.round(), r[1] + (r[3] - 24.0) / 2.0, 2.0, 24.0], &ink.fg, 0.0);
        }
        self.hit(r, tag);
    }

    /// `label` above a full-width field at the cursor.
    pub fn labelled(&mut self, label: &str, tag: &str, value: &str, placeholder: &str) {
        let fg = self.ink.fg.clone();
        self.text(self.x, self.y, self.w, 22.0, label, 16.0, 800, &fg);
        self.y += 28.0;
        self.field([self.x, self.y, self.w, 52.0], tag, value, placeholder);
        self.y += 52.0 + 14.0;
    }

    /// A field with a button beside it: the add/search row.
    pub fn field_row(&mut self, tag: &str, value: &str, placeholder: &str, btns: Vec<super::rows::Ctl>) {
        let bw: f64 = btns.iter().map(|b| self.ctl_size(b, self.w).0 + 10.0).sum();
        let fw = self.w - bw;
        self.field([self.x, self.y, fw, 52.0], tag, value, placeholder);
        let (mut bx, y) = (self.x + fw + 10.0, self.y + 2.0);
        for b in &btns {
            let (w, h) = self.ctl_size(b, self.w);
            self.ctl(b, bx, y, w, h);
            bx += w + 10.0;
        }
        self.y += 52.0;
    }
}

pub(crate) fn line_h(px: f64) -> f64 {
    (px * 1.35).round()
}
