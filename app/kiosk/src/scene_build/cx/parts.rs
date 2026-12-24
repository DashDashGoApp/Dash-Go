//! Larger pieces several pages share: the state banner, gauges, tiles and the sample calendar.
use super::ctls::GAP;
use super::kit::{line_h, Cx, MONO, RAD, SANS, TAP};
use super::rows::{Ctl, Tone};

impl Cx<'_, '_> {
    /// The page's headline state, with its main actions.
    pub fn banner(&mut self, tone: Tone, icon: &str, title: &str, sub: &str, acts: &[Ctl]) {
        let ink = self.ink.clone();
        let (bg, bc, ic) = match tone {
            Tone::Ok => (&ink.sel, &ink.selb, &ink.accent),
            Tone::Bad => (&ink.bad, &ink.badb, &ink.sun),
            Tone::Warn => (&ink.warn, &ink.warnb, &ink.today),
            Tone::Quiet => (&ink.card, &ink.soft, &ink.dim),
        };
        let aw: f64 = acts.iter().map(|a| self.ctl_size(a, self.w).0 + GAP).sum();
        let full = self.w - 36.0 - 48.0;
        let under = !acts.is_empty() && full - aw < 230.0;
        let tw = if under || acts.is_empty() { full } else { full - aw - 6.0 };
        let (tl, sl) = (self.lines(title, 19.0, 800, tw).len() as f64 * line_h(19.0), self.lines(sub, 15.0, 400, tw).len() as f64 * line_h(15.0));
        let text_h = (tl + sl).max(32.0);
        let fh = if under { self.flow_h(acts, self.w - 36.0) + 12.0 } else { 0.0 };
        let h = 28.0 + if under { text_h + fh } else { text_h.max(if acts.is_empty() { 0.0 } else { TAP }) };
        self.bx([self.x, self.y, self.w, h], bg, bc, 1.0, RAD);
        let block = if under { text_h } else { h - 28.0 };
        let (x, y) = (self.x + 18.0, self.y + 14.0);
        self.icon(icon, x, y + (block - 32.0) / 2.0, 32.0, ic);
        let ty = y + (block - tl - sl) / 2.0;
        self.para(x + 48.0, ty, tw, title, 19.0, 800, &ink.fg);
        self.para(x + 48.0, ty + tl, tw, sub, 15.0, 400, &ink.dim);
        if under {
            self.flow_at(acts, x, y + text_h + 12.0, self.w - 36.0);
        } else if !acts.is_empty() {
            self.flow_at(acts, self.x + self.w - 18.0 - aw + GAP, y + (block - TAP) / 2.0, aw);
        }
        self.y += h;
    }

    /// Gauges in equal columns: `(icon, name, value, unit, percent full, tone)`. No percent = no bar.
    #[allow(clippy::type_complexity)]
    pub fn meters(&mut self, ms: &[(&str, String, String, String, Option<f64>, Tone)], cols: usize) {
        let ink = self.ink.clone();
        let cols = if self.sm { cols.min(2) } else { cols };
        let w = (self.w - 12.0 * (cols - 1) as f64) / cols as f64;
        let h = 116.0;
        for (i, (icon, name, value, unit, pct, tone)) in ms.iter().enumerate() {
            let (x, y) = (self.x + (i % cols) as f64 * (w + 12.0), self.y + (i / cols) as f64 * (h + 12.0));
            self.bx([x, y, w, h], &ink.card, &ink.soft, 1.0, RAD);
            self.icon(icon, x + 16.0, y + 13.0, 24.0, &ink.dim);
            self.text(x + 49.0, y + 14.0, w - 65.0, 22.0, name, 15.0, 400, &ink.dim);
            let vw = self.text_in(MONO, x + 16.0, y + 45.0, w - 32.0, 34.0, value, 25.0, 500, &ink.fg);
            self.text(x + 16.0 + vw + 7.0, y + 52.0, w - 39.0 - vw, 24.0, unit, 14.0, 400, &ink.dim);
            if let Some(p) = pct {
                self.bar([x + 16.0, y + 91.0, w - 32.0, 8.0], *p, *tone);
            }
        }
        self.y += ms.len().div_ceil(cols) as f64 * (h + 12.0) - 12.0;
    }

    /// A quiet label beside a full-width choice.
    pub fn choice(&mut self, label: &str, opts: Vec<super::rows::Opt>) {
        let dim = self.ink.dim.clone();
        let lw = if self.sm { 74.0 } else { 116.0 };
        let c = Ctl::Seg { opts, fill: true };
        let h = self.ctl_size(&c, self.w - lw).1;
        self.text(self.x, self.y, lw - 10.0, h, label, 16.0, 400, &dim);
        self.ctl(&c, self.x + lw, self.y, self.w - lw, h);
        self.y += h + 10.0;
    }

    /// Large icon buttons in one row.
    pub fn tiles(&mut self, ts: &[(&str, &str, &str)]) {
        let ink = self.ink.clone();
        let (gap, h, fs) = if self.sm { (8.0, 88.0, 13.0) } else { (12.0, 104.0, 16.0) };
        let w = (self.w - gap * (ts.len() - 1) as f64) / ts.len() as f64;
        for (i, (label, tag, icon)) in ts.iter().enumerate() {
            let r = [self.x + i as f64 * (w + gap), self.y, w, h];
            self.bx(r, &ink.raise, &ink.soft, 1.0, RAD);
            let ls = self.lines(label, fs, 600, w - 16.0);
            let th = ls.len() as f64 * line_h(fs);
            let y = r[1] + (h - 40.0 - th) / 2.0;
            self.icon(icon, r[0] + (w - 30.0) / 2.0, y, 30.0, &ink.accent);
            for (k, l) in ls.iter().enumerate() {
                self.mid(SANS, [r[0] + 6.0, y + 40.0 + k as f64 * line_h(fs), w - 12.0, line_h(fs)], l, fs, 600, &ink.fg);
            }
            self.hit(r, tag);
        }
        self.y += h;
    }

    /// A grid of day cells `[x, y, w, h]`; `mark(i)` = (is today, an icon to draw).
    pub fn days(&mut self, r: [f64; 4], rows: usize, first: usize, mark: impl Fn(usize) -> (bool, &'static str)) {
        let ink = self.ink.clone();
        let (cw, ch) = ((r[2] - 24.0) / 7.0, (r[3] - 4.0 * (rows - 1) as f64) / rows as f64);
        for i in 0..rows * 7 {
            let (x, y) = (r[0] + (i % 7) as f64 * (cw + 4.0), r[1] + (i / 7) as f64 * (ch + 4.0));
            let (today, icon) = mark(i);
            self.bx([x, y, cw, ch], &ink.card, if today { &ink.today } else { &ink.soft }, 1.0, 4.0);
            if ch >= 16.0 {
                self.text_in(MONO, x + 5.0, y + 2.0, cw - 8.0, 14.0, &(first + i).to_string(), 11.0, 500, if today { &ink.today } else { &ink.dim });
            }
            if !icon.is_empty() && ch >= 22.0 {
                self.icon(icon, x + cw - 20.0, y + ch - 19.0, 17.0, &ink.accent);
            }
        }
    }
}
