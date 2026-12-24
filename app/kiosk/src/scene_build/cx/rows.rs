//! Rows and the controls they carry: buttons, two-tap buttons, switches, choices, steppers, chips.
use super::ctls::GAP;
use super::kit::{line_h, Cx, MONO, RAD, SANS};
use crate::scene_build::Rect;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Kind {
    Plain,
    Primary,
    Quiet,
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Tone {
    Ok,
    Warn,
    Bad,
    Quiet,
}

#[derive(Clone, Debug)]
pub(crate) struct Opt {
    pub label: String,
    pub tag: String,
    pub on: bool,
}

pub(crate) fn opt(label: &str, tag: impl Into<String>, on: bool) -> Opt {
    Opt { label: label.into(), tag: tag.into(), on }
}

#[derive(Clone, Debug)]
pub(crate) enum Ctl {
    /// `confirm` = the label shown while the second tap is awaited. The tap itself is held back by
    /// `kiosk::apps::control_confirm`, which must list the tag.
    Btn { label: String, tag: String, kind: Kind, icon: &'static str, confirm: Option<String>, off: bool },
    Switch { on: bool, tag: String },
    /// `fill` = take the whole width in equal parts.
    Seg { opts: Vec<Opt>, fill: bool },
    /// A `None` tag is a stepper at its limit.
    Step { value: String, less: Option<String>, more: Option<String>, edit: Option<String> },
    /// One rounded filter button.
    Pill(Opt),
    Chip { text: String, tone: Tone },
    Text(String),
    Bar { pct: f64, tone: Tone },
}

pub(crate) fn btn(label: &str, tag: impl Into<String>) -> Ctl {
    Ctl::Btn { label: label.into(), tag: tag.into(), kind: Kind::Plain, icon: "", confirm: None, off: false }
}

pub(crate) fn chip(text: impl Into<String>, tone: Tone) -> Ctl {
    Ctl::Chip { text: text.into(), tone }
}

pub(crate) fn switch(on: bool, tag: impl Into<String>) -> Ctl {
    Ctl::Switch { on, tag: tag.into() }
}

impl Ctl {
    pub fn kind(mut self, k: Kind) -> Ctl {
        if let Ctl::Btn { kind, .. } = &mut self { *kind = k }
        self
    }
    pub fn primary(self) -> Ctl { self.kind(Kind::Primary) }
    pub fn quiet(self) -> Ctl { self.kind(Kind::Quiet) }
    pub fn icon(mut self, i: &'static str) -> Ctl {
        if let Ctl::Btn { icon, .. } = &mut self { *icon = i }
        self
    }
    /// Two taps, keeping the button's own look until the first.
    pub fn confirm(mut self, armed: &str) -> Ctl {
        if let Ctl::Btn { confirm, .. } = &mut self { *confirm = Some(armed.into()) }
        self
    }
    /// Two taps and a destructive look.
    pub fn danger(self, armed: &str) -> Ctl { self.kind(Kind::Danger).confirm(armed) }
    pub fn off(mut self, v: bool) -> Ctl {
        if let Ctl::Btn { off, .. } = &mut self { *off = v }
        self
    }
}

#[derive(Clone, Debug)]
pub(crate) enum Lead {
    None,
    Icon(&'static str),
    Dot(String),
    /// `(month, day)`.
    Date(String, String),
    Avatar(String),
}

pub(crate) enum Row<'r> {
    Line { lead: Lead, title: String, sub: String, ctl: Vec<Ctl>, tag: Option<String> },
    /// Controls (or a note) on a line of their own.
    Sub(Vec<Ctl>),
    /// `(label, value)` pairs in columns.
    Pairs(Vec<(String, String)>),
    #[allow(clippy::type_complexity)]
    Draw(f64, Box<dyn FnOnce(&mut Cx<'_, '_>, Rect) + 'r>),
}

pub(crate) fn row<'r>(title: impl Into<String>, sub: impl Into<String>, ctl: Vec<Ctl>) -> Row<'r> {
    Row::Line { lead: Lead::None, title: title.into(), sub: sub.into(), ctl, tag: None }
}

impl Row<'_> {
    pub fn lead(mut self, l: Lead) -> Self {
        if let Row::Line { lead, .. } = &mut self { *lead = l }
        self
    }
    /// The whole row is one tap target.
    pub fn tap(mut self, t: impl Into<String>) -> Self {
        if let Row::Line { tag, .. } = &mut self { *tag = Some(t.into()) }
        self
    }
}

impl Cx<'_, '_> {
    fn lead_w(&mut self, l: &Lead) -> f64 {
        match l {
            Lead::None => 0.0,
            Lead::Icon(_) => 24.0 + 16.0,
            Lead::Dot(_) => 12.0 + 16.0,
            Lead::Date(..) => 58.0 + 16.0,
            Lead::Avatar(_) => 44.0 + 16.0,
        }
    }

    fn lead_paint(&mut self, l: &Lead, x: f64, y: f64, h: f64) {
        let ink = self.ink.clone();
        match l {
            Lead::None => {}
            Lead::Icon(n) => self.icon(n, x, y + (h - 24.0) / 2.0, 24.0, &ink.dim),
            Lead::Dot(c) => self.fill([x, y + (h - 12.0) / 2.0, 12.0, 12.0], c, 6.0),
            Lead::Date(m, d) => {
                let r = [x, y + (h - 54.0) / 2.0, 58.0, 54.0];
                self.bx(r, &ink.raise, &ink.soft, 1.0, 9.0);
                self.mid(SANS, [r[0], r[1] + 7.0, r[2], 16.0], m, 12.0, 600, &ink.accent);
                self.mid(SANS, [r[0], r[1] + 23.0, r[2], 24.0], d, 20.0, 800, &ink.fg);
            }
            Lead::Avatar(n) => {
                let r = [x, y + (h - 44.0) / 2.0, 44.0, 44.0];
                self.bx(r, &ink.sel, &ink.selb, 1.0, 22.0);
                self.mid(SANS, r, n, 18.0, 800, &ink.fg);
            }
        }
    }

    /// `(height, controls sit under the text)`.
    fn row_plan(&mut self, r: &Row, w: f64) -> (f64, bool) {
        match r {
            Row::Line { lead, title, sub, ctl, .. } => {
                let avail = w - self.lead_w(lead);
                let cw = if ctl.is_empty() { 0.0 } else { ctl.iter().map(|c| self.ctl_size(c, avail).0 + GAP).sum::<f64>() + 6.0 };
                let min_tx = if self.sm { 180.0 } else { 260.0 };
                let need = self.tw(title, 17.0, 600).min(min_tx);
                let under = cw > 0.0 && avail - cw < need.max(120.0);
                let tw = if under { avail } else { avail - cw };
                let th = self.lines(title, 17.0, 600, tw).len().max(1) as f64 * line_h(17.0) + self.lines(sub, 14.0, 400, tw).len() as f64 * line_h(14.0);
                if under {
                    (th + 18.0 + 10.0 + self.flow_h(ctl, w), true)
                } else {
                    let ch = ctl.iter().map(|c| self.ctl_size(c, avail).1).fold(0.0, f64::max);
                    (66.0f64.max(th + 18.0).max(ch + 16.0), false)
                }
            }
            Row::Sub(cs) => (self.flow_h(cs, w) + 24.0, false),
            Row::Pairs(ps) => {
                let cols = if self.sm { 2 } else { 3 };
                (ps.len().div_ceil(cols) as f64 * 38.0 + 12.0, false)
            }
            Row::Draw(h, _) => (*h, false),
        }
    }

    /// The box every group's rows live in.
    pub fn rows(&mut self, rows: Vec<Row<'_>>) {
        let (x, w) = (self.x + 16.0, self.w - 32.0);
        let plan: Vec<(f64, bool)> = rows.iter().map(|r| self.row_plan(r, w)).collect();
        let total: f64 = plan.iter().map(|p| p.0).sum::<f64>() + 2.0;
        let ink = self.ink.clone();
        self.bx([self.x, self.y, self.w, total], &ink.card, &ink.soft, 1.0, RAD);
        let mut y = self.y + 1.0;
        for (i, (r, (h, under))) in rows.into_iter().zip(plan).enumerate() {
            if i > 0 {
                self.fill([self.x + 1.0, y, self.w - 2.0, 1.0], &ink.soft, 0.0);
            }
            self.row_paint(r, x, y, w, h, under);
            y += h;
        }
        self.y += total;
    }

    fn row_paint(&mut self, r: Row<'_>, x: f64, y: f64, w: f64, h: f64, under: bool) {
        let ink = self.ink.clone();
        match r {
            Row::Line { lead, title, sub, ctl, tag } => {
                if let Some(t) = &tag {
                    self.hit([x - 15.0, y, w + 30.0, h], t);
                }
                let lw = self.lead_w(&lead);
                let cw = if ctl.is_empty() { 0.0 } else { ctl.iter().map(|c| self.ctl_size(c, w - lw).0 + GAP).sum::<f64>() + 6.0 };
                let tw = if under { w - lw } else { w - lw - cw };
                let (tl, sl) = (self.lines(&title, 17.0, 600, tw).len().max(1) as f64 * line_h(17.0), self.lines(&sub, 14.0, 400, tw).len() as f64 * line_h(14.0));
                let block = if under { tl + sl + 18.0 } else { h };
                self.lead_paint(&lead, x, y, block);
                let ty = y + (block - tl - sl) / 2.0;
                self.para(x + lw, ty, tw, &title, 17.0, 600, &ink.fg);
                self.para(x + lw, ty + tl, tw, &sub, 14.0, 400, &ink.dim);
                if under {
                    self.flow_at(&ctl, x, y + block, w);
                } else {
                    let mut cx = x + w - cw + 6.0 + GAP;
                    for c in &ctl {
                        let (bw, bh) = self.ctl_size(c, w - lw);
                        self.ctl(c, cx, y + (h - bh) / 2.0, bw, bh);
                        cx += bw + GAP;
                    }
                }
            }
            Row::Sub(cs) => {
                self.flow_at(&cs, x, y + 12.0, w);
            }
            Row::Pairs(ps) => {
                let cols = if self.sm { 2 } else { 3 };
                let cw = (w - 28.0 * (cols - 1) as f64) / cols as f64;
                for (i, (k, v)) in ps.iter().enumerate() {
                    let (cx, cy) = (x + (i % cols) as f64 * (cw + 28.0), y + 6.0 + (i / cols) as f64 * 38.0);
                    let vw = self.tw_in(v, MONO, 15.0, 500).min(cw * 0.62);
                    self.text(cx, cy, cw - vw - 12.0, 38.0, k, 15.0, 400, &ink.dim);
                    self.text_in(MONO, cx + cw - vw, cy, vw + 1.0, 38.0, v, 15.0, 500, &ink.fg);
                }
            }
            Row::Draw(_, f) => f(self, [x, y, w, h]),
        }
    }
}
