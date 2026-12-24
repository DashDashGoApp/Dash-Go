//! Sizing and painting the controls a row carries.
use super::kit::{Cx, MONO, SANS, TAP};
use super::rows::{Ctl, Kind, Opt, Tone};
use crate::scene_build::Rect;

pub(crate) const GAP: f64 = 10.0;
const SEG_H: f64 = 44.0;

impl Cx<'_, '_> {
    fn seg_cells(&mut self, opts: &[Opt]) -> (Vec<f64>, f64) {
        let pad = if self.sm { 22.0 } else { 32.0 };
        let ws: Vec<f64> = opts.iter().map(|o| (self.tw(&o.label, 15.0, 600) + pad).max(TAP).ceil()).collect();
        let max = ws.iter().copied().fold(0.0, f64::max);
        (ws, max)
    }

    /// `(columns, equal cells)` for a choice in `maxw`.
    fn seg_grid(&mut self, opts: &[Opt], fill: bool, maxw: f64) -> (usize, bool, f64) {
        let (ws, max) = self.seg_cells(opts);
        let n = opts.len().max(1);
        let natural = ws.iter().sum::<f64>() + 3.0 * (n + 1) as f64 + 2.0;
        if !fill && natural <= maxw {
            return (n, false, natural);
        }
        let cols = (((maxw - 5.0) / (max + 3.0)).floor() as usize).clamp(1, n);
        (cols, true, maxw)
    }

    pub fn ctl_size(&mut self, c: &Ctl, maxw: f64) -> (f64, f64) {
        match c {
            Ctl::Btn { label, tag, icon, confirm, kind, .. } => {
                let armed = self.is_armed(tag);
                let text = if armed { confirm.as_deref().unwrap_or(label) } else { label };
                let pad = if *kind == Kind::Quiet { 24.0 } else { 36.0 };
                let iw = if icon.is_empty() { 0.0 } else if text.is_empty() { 20.0 } else { 29.0 };
                ((self.tw(text, 16.0, 600) + pad + iw).ceil().max(TAP).min(maxw), TAP)
            }
            Ctl::Switch { .. } => (66.0, TAP),
            Ctl::Seg { opts, fill } => {
                let (cols, _, w) = self.seg_grid(opts, *fill, maxw);
                let rows = opts.len().div_ceil(cols) as f64;
                (w, rows * (SEG_H + 3.0) + 5.0)
            }
            Ctl::Step { value, .. } => (110.0 + (self.tw_in(value, MONO, 17.0, 500) + 20.0).max(92.0).ceil(), TAP + 2.0),
            Ctl::Pill(o) => ((self.tw(&o.label, 15.0, 600) + 28.0).ceil(), 44.0),
            Ctl::Chip { text, .. } => ((self.tw(text, 14.0, 600) + 26.0).ceil().min(maxw), 24.0),
            Ctl::Text(t) => (self.tw(t, 14.0, 400).ceil().min(maxw), 24.0),
            Ctl::Bar { .. } => (110.0, 24.0),
        }
    }

    pub fn ctl(&mut self, c: &Ctl, x: f64, y: f64, w: f64, h: f64) {
        let ink = self.ink.clone();
        match c {
            Ctl::Btn { label, tag, kind, icon, confirm, off } => {
                let armed = confirm.is_some() && self.is_armed(tag);
                let text = if armed { confirm.as_deref().unwrap_or(label) } else { label };
                let (bg, bc, fg) = match (armed, kind) {
                    (true, _) => (&ink.bad, &ink.sun, &ink.fg),
                    (_, Kind::Primary) => (&ink.sel, &ink.selb, &ink.fg),
                    (_, Kind::Danger) => (&ink.raise, &ink.badb, &ink.sun),
                    (_, Kind::Quiet) => (&ink.card, &ink.card, &ink.dim),
                    _ => (&ink.raise, &ink.line, &ink.fg),
                };
                let r = [x, y, w, h];
                if *off {
                    self.bx(r, &ink.card, &ink.soft, 1.0, 10.0);
                } else if armed || *kind != Kind::Quiet {
                    self.bx(r, bg, bc, 1.0, 10.0);
                }
                let fg = if *off { &ink.dim } else { fg };
                let iw = if icon.is_empty() { 0.0 } else if text.is_empty() { 20.0 } else { 29.0 };
                let tw = self.tw(text, 16.0, 600).min(w - iw - 12.0);
                let ix = x + (w - tw - iw) / 2.0;
                if !icon.is_empty() {
                    self.icon(icon, ix, y + (h - 20.0) / 2.0, 20.0, fg);
                }
                self.text(ix + iw, y, tw + 1.0, h, text, 16.0, 600, fg);
                if !*off {
                    self.hit(r, tag);
                }
            }
            Ctl::Switch { on, tag } => {
                let t = [x + 4.0, y + (h - 34.0) / 2.0, 58.0, 34.0];
                let (bg, bc, knob) = if *on { (&ink.accent, &ink.accent, &ink.bg) } else { (&ink.raise, &ink.line, &ink.dim) };
                self.bx(t, bg, bc, 1.0, 17.0);
                let kx = if *on { t[0] + 28.0 } else { t[0] + 4.0 };
                self.fill([kx, t[1] + 4.0, 26.0, 26.0], knob, 13.0);
                self.hit([x, y, w, h], tag);
            }
            Ctl::Seg { opts, fill } => self.seg(opts, *fill, x, y, w, h),
            Ctl::Step { value, less, more, edit } => {
                self.bx([x, y, w, h], &ink.raise, &ink.line, 1.0, 10.0);
                for (icon, tag, bx) in [("minus", less, x), ("plus", more, x + w - 54.0)] {
                    let col = if tag.is_some() { &ink.fg } else { &ink.line };
                    self.icon(icon, bx + 17.0, y + (h - 20.0) / 2.0, 20.0, col);
                    if let Some(t) = tag {
                        self.hit([bx, y, 54.0, h], t);
                    }
                }
                self.mid(MONO, [x + 55.0, y, w - 110.0, h], value, 17.0, 500, &ink.fg);
                if let Some(t) = edit {
                    self.hit([x + 55.0, y, w - 110.0, h], t);
                }
            }
            Ctl::Pill(o) => {
                let (bg, bc, fg) = if o.on { (&ink.sel, &ink.selb, &ink.fg) } else { (&ink.bg, &ink.soft, &ink.dim) };
                self.bx([x, y, w, h], bg, bc, 1.0, 22.0);
                self.mid(SANS, [x, y, w, h], &o.label, 15.0, 600, fg);
                self.hit([x, y, w, h], &o.tag);
            }
            Ctl::Chip { text, tone } => {
                let (icon, ic, tc) = match tone {
                    Tone::Ok => ("ok", &ink.accent, &ink.dim),
                    Tone::Warn => ("warn", &ink.today, &ink.today),
                    Tone::Bad => ("bad", &ink.sun, &ink.sun),
                    Tone::Quiet => ("minus", &ink.dim, &ink.dim),
                };
                self.icon(icon, x, y + (h - 18.0) / 2.0, 18.0, ic);
                self.text(x + 25.0, y, w - 25.0, h, text, 14.0, 600, tc);
            }
            Ctl::Text(t) => {
                self.text(x, y, w, h, t, 14.0, 400, &ink.dim);
            }
            Ctl::Bar { pct, tone } => self.bar([x, y + (h - 8.0) / 2.0, w, 8.0], *pct, *tone),
        }
    }

    pub fn bar(&mut self, r: Rect, pct: f64, tone: Tone) {
        let ink = self.ink.clone();
        self.fill(r, &ink.track, 4.0);
        let c = match tone { Tone::Warn => &ink.today, Tone::Bad => &ink.sun, _ => &ink.accent };
        let w = r[2] * pct.clamp(0.0, 100.0) / 100.0;
        if w >= 1.0 {
            self.fill([r[0], r[1], w.max(r[3]), r[3]], c, 4.0);
        }
    }

    fn seg(&mut self, opts: &[Opt], fill: bool, x: f64, y: f64, w: f64, h: f64) {
        let ink = self.ink.clone();
        self.bx([x, y, w, h], &ink.raise, &ink.line, 1.0, 10.0);
        let (cols, equal, _) = self.seg_grid(opts, fill, w);
        let (ws, _) = self.seg_cells(opts);
        let ew = (w - 5.0 - 3.0 * cols as f64) / cols as f64;
        let mut cx = x + 4.0;
        for (i, o) in opts.iter().enumerate() {
            if i > 0 && i % cols == 0 {
                cx = x + 4.0;
            }
            let cw = if equal { ew } else { ws[i] };
            let r = [cx, y + 4.0 + (i / cols) as f64 * (SEG_H + 3.0), cw, SEG_H - 2.0];
            if o.on {
                self.bx(r, &ink.sel, &ink.selb, 1.0, 7.0);
            }
            self.mid(SANS, [r[0] + 4.0, r[1], r[2] - 8.0, r[3]], &o.label, 15.0, 600, if o.on { &ink.fg } else { &ink.dim });
            self.hit(r, &o.tag);
            cx += cw + 3.0;
        }
    }

    /// Break controls into lines no wider than `w`: `(control index, x offset, y offset, w, h)`.
    fn flow_plan(&mut self, cs: &[Ctl], w: f64) -> (Vec<(usize, Rect)>, f64) {
        let mut out: Vec<(usize, Rect)> = Vec::new();
        let (mut x, mut y, mut lh, mut first) = (0.0, 0.0, 0.0f64, 0usize);
        let center = |out: &mut Vec<(usize, Rect)>, from: usize, lh: f64| {
            for (_, r) in out[from..].iter_mut() {
                r[1] += (lh - r[3]) / 2.0;
            }
        };
        for (i, c) in cs.iter().enumerate() {
            let (cw, ch) = self.ctl_size(c, w);
            if x > 0.0 && x + cw > w + 0.5 {
                center(&mut out, first, lh);
                first = out.len();
                y += lh + GAP;
                (x, lh) = (0.0, 0.0);
            }
            out.push((i, [x, y, cw, ch]));
            x += cw + GAP;
            lh = lh.max(ch);
        }
        center(&mut out, first, lh);
        (out, y + lh)
    }

    pub fn flow_h(&mut self, cs: &[Ctl], w: f64) -> f64 {
        self.flow_plan(cs, w).1
    }

    pub fn flow_at(&mut self, cs: &[Ctl], x: f64, y: f64, w: f64) -> f64 {
        let (plan, h) = self.flow_plan(cs, w);
        for (i, r) in plan {
            self.ctl(&cs[i], x + r[0], y + r[1], r[2], r[3]);
        }
        h
    }

    /// Controls at the cursor, straight on the page.
    pub fn flow(&mut self, cs: &[Ctl]) {
        self.y += self.flow_at(cs, self.x, self.y, self.w);
    }
}
