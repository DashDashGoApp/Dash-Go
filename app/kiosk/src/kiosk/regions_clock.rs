//! The clock piece of `regions` — split out verbatim (no-behaviour move) by the
//! 2026-12-08 soak fixround: `regions.rs` hit the 400-line size guard at 419 with the
//! wx14 strip-layer fix (7018d226); `tests/size_guard.rs` says split, do not raise.
//! `regions` re-exports `Clock` and `clock_runs`, so every `regions::Clock` /
//! `regions::clock_runs` path is unchanged.
use serde_json::{Value, json};
use std::sync::Arc;

use crate::render::scene::Kind;
use crate::render::{Item, Scene};
use crate::time::tz::Zone;
use crate::layout::clock_inline::{clock_pieces, clock_pieces_w, ClockAdv, ClockPieces, SUFFIX_CAP};

use super::rect_damage;

/// The clock's three runs: `(hm, ss, ap)` — the `span.hm` + `sup.ss` + `span.ap` INLINE pieces
/// of 1.5.26's markup (app/ui/js/clock.js:32). `h24` empties `ap` and `show_secs` off empties
/// `ss` (app/ui/js/clock.js:43-49); each piece keeps its own box and font size — the AM/PM run
/// never rides inside another run's text (`layout::clock_inline`).
pub fn clock_runs(zone: &Zone, epoch: i64, h24: bool, show_secs: bool) -> (String, String, String) {
    let t = zone.local(epoch);
    let ss = if show_secs { format!("{:02}", t.sec) } else { String::new() };
    if h24 {
        return (format!("{:02}:{:02}", t.hour, t.min), ss, String::new());
    }
    let (h, ap) = match t.hour % 12 { 0 => (12, "PM"), h => (h, if t.hour < 12 { "AM" } else { "PM" }) };
    (format!("{h}:{:02}", t.min), ss, ap.to_string())
}

/// The clock: the built (or captured) `span.hm` text item, replaced each minute by a live
/// `Value` item drawn into the same box.
pub struct Clock {
    /// index of the clock text item in the base scene
    pub idx: usize,
    pub rect: [f32; 4],
    /// the digit run's font size (the seconds box scales off it, `.36em`)
    pub px: f32,
    /// right edge of the DIGIT run inside `rect` (x + per-glyph advance × digit count). The built
    /// `span.hm` text on a 12-hour clock reads `7:22 PM`, so the item's own right edge sits past
    /// the `PM`; the seconds box belongs right after the digits, not after the suffix.
    pub run_x1: f32,
    /// the leading digit/colon glyph count of the built run (the AM/PM suffix is not part of it)
    pub digits: usize,
    /// the AM/PM glyph count the built run carries (0 in 24 h) — the `span.ap` reservation
    pub ap_len: usize,
    /// the digit run's ADVANCE width (leading digits + colon) and one digit's advance at `px`,
    /// both as the resolved face paints them. FB1-A: `sup.ss` sits at the digit run's real
    /// advance end — the mono `0.6em` model under-measures a wider user clock face (readable ->
    /// DejaVu Sans) and put the seconds on top of the last minute digit.
    pub hm_w: f32,
    pub digit_w: f32,
    /// the built run's advances ARE the mono model's (`round(0.6em)` per glyph), i.e. the shipped
    /// DM Mono stack at a weight it has a face for — then `clock_pieces` is exact and is used as-is
    pub mono: bool,
    /// the source run's font, size and colour, as the one-item list we re-parse per tick
    pub template: Value,
}

fn rgb(c: [f32; 4]) -> String {
    format!("rgba({}, {}, {}, {})", c[0].round() as i32, c[1].round() as i32, c[2].round() as i32, c[3])
}

impl Clock {
    /// Find the `span.hm` run in a scene (works for a live build and for the capture).
    pub fn detect_scene(sc: &Scene) -> Option<Clock> {
        let (idx, it) = sc.items.iter().enumerate()
            .find(|(_, it)| it.owner.as_deref().is_some_and(|o| o.contains("span.hm")) && matches!(it.kind, Kind::Text(_)))?;
        let Kind::Text(t) = &it.kind else { return None };
        if t.glyphs.is_empty() { return None; }
        let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
        for g in &t.glyphs {
            x0 = x0.min(g.1); y0 = y0.min(g.2); x1 = x1.max(g.1 + g.3); y1 = y1.max(g.2 + g.4);
        }
        let rect = [x0, y0, x1, y1];
        // Mono/tabular: every glyph box carries the ADVANCE, so the digit run ends at
        // x0 + advance × (leading digits and colons). `PM`/`AM` are the trailing glyphs.
        let adv = t.glyphs.first().map(|g| g.3).unwrap_or(0.0);
        let digits = t.glyphs.iter().take_while(|g| g.0.is_ascii_digit() || g.0 == ':').count();
        let run_x1 = if adv > 0.0 && digits > 0 { x0 + adv * digits as f32 } else { x1 };
        let ap_len = t.glyphs[digits..].iter().filter(|g| !g.0.is_whitespace()).count();
        let hm_w = t.glyphs.iter().take(digits).map(|g| g.3).sum::<f32>();
        // The mono model is exact iff the run was painted with `round(0.6em)` glyph advances —
        // that is a fact about the painted run, not about the family string (a synthesized-bold
        // DM Mono paints wider than the model, and the capture serializes the name differently).
        let mono = (clock_pieces(t.px, SUFFIX_CAP, digits, 2, ap_len).hm[2] - hm_w).abs() < 0.01;
        let template = json!({
            "k": "v", "op": 1.0, "r": [rect[0], rect[1], rect[2] - rect[0], rect[3] - rect[1]],
            "ff": t.stack, "fw": t.weight.to_string(), "fs": t.px, "ls": t.ls,
            "c": rgb(t.c), "owner": "clock:live",
        });
        Some(Clock { idx, rect, px: t.px, run_x1, digits, ap_len, hm_w, digit_w: adv, mono, template })
    }

    /// `raw` is kept for the call sites that only have the capture JSON.
    pub fn detect(_raw: &Value, base: &Scene) -> Option<Clock> {
        Self::detect_scene(base)
    }

    /// The `#ctime` line's inline pieces at the run's size, per WebKit's rules
    /// (`layout::clock_inline`, proven to <= 1 px against `fixtures/layout/webkit_clock_geom_*.json`).
    /// The model is relative to the line-box top; `rect` is the built run's glyph box, whose top
    /// sits at the model's `hm` font-box top, so every piece rides off it by `-hm.y`.
    fn pieces(&self) -> ClockPieces {
        if self.mono {
            return clock_pieces(self.px, SUFFIX_CAP, self.digits, 2, self.ap_len);
        }
        // FB1-A: any other resolved stack lays the line out from its own painted advances.
        let (fs2, fs3) = (SUFFIX_CAP.min(0.36 * self.px), 0.34 * self.px);
        let ratio = if self.px > 0.0 { self.digit_w / self.px } else { 0.6 };
        let advs = ClockAdv { hm_w: self.hm_w, ss_ch: ratio * fs2, ap_adv: ratio * fs3 };
        clock_pieces_w(self.px, SUFFIX_CAP, advs, 2, self.ap_len)
    }

    /// The seconds box as `[x, y, w, h]`: the `sup.ss` inline-block sits at the digit run's
    /// integer-advance edge, lifted `fs/3 + 1` px by `vertical-align:super`, `min-width:2.05ch`
    /// and right-aligned (sidebar-weather-messages.css:13-14).
    pub fn sup_rect(&self) -> [f32; 4] {
        let p = self.pieces();
        [self.rect[0] + p.ss[0], self.rect[1] - p.hm[1] + p.ss[1], p.ss[2], p.ss[3]]
    }

    /// The AM/PM box: `.34em`, `letter-spacing:.06em`, 8 px after `.ss`, same super lift
    /// (control-overlay.css:120). Width 0 in 24 h (clock.js empties it).
    pub fn ap_rect(&self) -> [f32; 4] {
        let p = self.pieces();
        [self.rect[0] + p.ap[0], self.rect[1] - p.hm[1] + p.ap[1], p.ap[2], p.ap[3]]
    }

    /// The damage one clock tick repaints: the `HH:MM` digit box, plus the seconds box when
    /// seconds are shown. The seconds glyphs live OUTSIDE `rect`, so a tick that damaged only
    /// `rect` presented the same pixels every second and left the seconds frozen on screen
    /// (F2b's the dev device bug); the seconds box is padded because `vertical-align:super` is
    /// modelled from the CSS, not measured, and a value run can overshoot its rect by a pixel.
    ///
    /// FX91: the conservative form (every run assumed to have moved) that the geometry tests pin;
    /// the loop asks [`tick_damage_runs`](Self::tick_damage_runs) with what actually changed.
    pub fn tick_damage(&self, show_secs: bool, vp: [i32; 2]) -> Vec<[i32; 4]> {
        self.tick_damage_runs(true, show_secs, self.ap_rect()[2] > 0.0, vp)
    }

    /// FX91: the damage for the runs whose TEXT actually moved this tick — the `HH:MM` digit box
    /// when `hm`, the seconds box when `ss`, the AM/PM box when `ap`. Every box is a superset of
    /// its run's ink and each run's item is a pure function of its text (the tick rebuilds it from
    /// the same template), so a run whose text did not move cannot have changed a pixel: not
    /// damaging its box presents exactly the pixels a repaint of it would have produced.
    pub fn tick_damage_runs(&self, hm: bool, ss: bool, ap: bool, vp: [i32; 2]) -> Vec<[i32; 4]> {
        let mut out: Vec<[i32; 4]> = Vec::new();
        if hm {
            out.extend(rect_damage(self.rect, vp));
        }
        if ss {
            // FX2/D48: the seconds glyphs now ride up to the `HH:MM` cap top, i.e. above
            // `sup_rect`'s top — damage from the digit box's top down to the seconds box bottom.
            let s = self.sup_rect();
            let s = [s[0] - 2.0, s[1].min(self.rect[1]) - 2.0, s[0] + s[2] + 2.0, s[1] + s[3] + 2.0];
            out.extend(rect_damage(s, vp));
        }
        if ap {
            let a = self.ap_rect();
            if a[2] > 0.0 {
                let a = [a[0] - 2.0, a[1] - 2.0, a[0] + a[2] + 2.0, a[1] + a[3] + 2.0];
                out.extend(rect_damage(a, vp));
            }
        }
        out
    }

    /// The `sup.ss` value item for `text` (the seconds run): same face at `min(cap, .36em)`,
    /// right-aligned inside the `2.05ch` box (`.ss { text-align:right }`).
    pub fn sec_item(&self, text: &str) -> Arc<Item> {
        let mut v = self.template.clone();
        let r = self.sup_rect();
        let fs2 = SUFFIX_CAP.min(0.36 * self.px);
        v["r"] = json!([r[0], r[1], r[2], r[3]]);
        v["fs"] = json!(fs2);
        // FX2 / owner ruling D48: the seconds' digit tops level with the `HH:MM` digit tops (a
        // deliberate change from 1.5.26's `vertical-align:super`, which sat them ~17 px lower on
        // the dev device). The painter places the run's cap top at the cap top of the `HH:MM` value
        // item (`self.template`'s box and size), so the size stays `min(cap,.36em)`.
        let hm = &self.template["r"];
        let (hy, hh) = (hm[1].as_f64().unwrap_or(0.0), hm[3].as_f64().unwrap_or(0.0));
        v["ta"] = json!(format!("right|cap:{hy},{hh},{}", self.px));
        v["owner"] = Value::String("clock:live:ss".into());
        v["text"] = Value::String(text.to_string());
        Scene::from_json(&json!({ "items": [v] })).items[0].clone()
    }

    /// The `span.ap` value item for `text` (`AM`/`PM`): `.34em`, `letter-spacing:.06em`, at
    /// WebKit's suffix box (control-overlay.css:120).
    pub fn ap_item(&self, text: &str) -> Arc<Item> {
        let mut v = self.template.clone();
        let r = self.ap_rect();
        let fs3 = 0.34 * self.px;
        v["r"] = json!([r[0], r[1], r[2], r[3]]);
        v["fs"] = json!(fs3);
        v["ls"] = json!(0.06 * fs3);
        v["owner"] = Value::String("clock:live:ap".into());
        v["text"] = Value::String(text.to_string());
        Scene::from_json(&json!({ "items": [v] })).items[0].clone()
    }

    /// The clock item for `text` (`HH:MM`), parsed fresh: the value painter measures and
    /// places the run itself, so a new string needs no glyph boxes.
    pub fn item(&self, text: &str) -> Arc<Item> {
        let mut v = self.template.clone();
        v["text"] = Value::String(text.to_string());
        Scene::from_json(&json!({ "items": [v] })).items[0].clone()
    }
}
