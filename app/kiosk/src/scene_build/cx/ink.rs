//! The console's colours, resolved ONCE per build from the active theme. Every value is opaque
//! (translucent theme panels are composited over `--bg` first), so text contrast can be computed
//! instead of hoped for, and the SVG icons take the same strings the boxes do.
use crate::scene_build::{aa_dimmer, contrast};
use crate::visual::palette::Palette;
use crate::visual::varcolor::{mix, Rgba};

#[derive(Clone, Debug)]
pub(crate) struct Ink {
    pub bg: String,
    pub fg: String,
    /// Secondary text, lifted to AA on the box fill.
    pub dim: String,
    pub line: String,
    pub soft: String,
    /// A row box's fill.
    pub card: String,
    /// A resting control's fill.
    pub raise: String,
    /// Selected / primary, and its border.
    pub sel: String,
    pub selb: String,
    /// Any control while a finger is on it.
    pub press: String,
    pub accent: String,
    /// Attention text and icons, lifted to AA.
    pub today: String,
    /// Destructive text and icons, lifted to AA.
    pub sun: String,
    pub sat: String,
    pub warn: String,
    pub warnb: String,
    pub bad: String,
    pub badb: String,
    /// An empty meter or timeline track.
    pub track: String,
}

fn over(c: Rgba, bg: Rgba) -> Rgba {
    let a = c.a;
    Rgba::legacy(c.r * a + bg.r * (1.0 - a), c.g * a + bg.g * (1.0 - a), c.b * a + bg.b * (1.0 - a), 1.0)
}

fn css(c: Rgba) -> String {
    let [r, g, b, _] = c.quantised();
    format!("rgb({r}, {g}, {b})")
}

/// `pct`% of `a` over `b`, both already opaque.
fn blend(a: Rgba, pct: f64, b: Rgba) -> Rgba {
    let m = mix(a, pct, b);
    Rgba::legacy(m.r, m.g, m.b, 1.0)
}

impl Ink {
    pub(crate) fn of(theme: &str) -> Ink {
        let p = Palette::from_theme(theme);
        let bg = over(p.bg(), Rgba::legacy(0.0, 0.0, 0.0, 1.0));
        let o = |c: Rgba| over(c, bg);
        let (fg, line, accent, sun, today) = (o(p.fg()), o(p.line()), o(p.accent()), o(p.sun()), o(p.today()));
        let card = o(p.panel());
        let raise = blend(fg, 6.0, bg);
        // Text is lifted against the LIGHTEST-contrast surface it can sit on: the raised control.
        let lift = |c: Rgba| {
            let a = aa_dimmer(c, raise, bg);
            if contrast(a, card) >= contrast(c, card) { a } else { aa_dimmer(c, card, bg) }
        };
        Ink {
            bg: css(bg),
            fg: css(fg),
            dim: css(lift(o(p.dim()))),
            line: css(line),
            soft: css(o(p.line_soft())),
            card: css(card),
            raise: css(raise),
            sel: css(blend(accent, 18.0, bg)),
            selb: css(blend(accent, 60.0, line)),
            press: css(blend(accent, 38.0, bg)),
            accent: css(accent),
            today: css(lift(today)),
            sun: css(lift(sun)),
            sat: css(o(p.sat())),
            warn: css(blend(today, 12.0, bg)),
            warnb: css(blend(today, 50.0, line)),
            bad: css(blend(sun, 13.0, bg)),
            badb: css(blend(sun, 50.0, line)),
            track: css(blend(fg, 12.0, bg)),
        }
    }

    /// The fills a pressable control can rest on: what `control_press` may replace.
    pub(crate) fn pressable(&self) -> [&str; 3] {
        [&self.raise, &self.sel, &self.bad]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visual::varcolor::parse;

    /// Every shipped theme keeps the console's secondary, attention and destructive text readable
    /// on both surfaces it is painted on. 4.5:1 is WCAG AA for body text.
    #[test]
    fn secondary_text_is_readable_in_every_theme() {
        let mut bad = Vec::new();
        for t in crate::visual::themes_gen::theme_names() {
            let i = Ink::of(t);
            let c = |s: &str| parse(s).unwrap();
            for (n, ink) in [("dim", &i.dim), ("today", &i.today), ("sun", &i.sun)] {
                for (s, on) in [("card", &i.card), ("raise", &i.raise)] {
                    let r = contrast(c(ink), c(on));
                    if r < 4.5 {
                        bad.push(format!("{t}: {n} on {s} {r:.2}"));
                    }
                }
            }
        }
        assert!(bad.is_empty(), "{}", bad.join("\n"));
    }
}
