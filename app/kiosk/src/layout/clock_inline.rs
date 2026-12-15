//! G7 — WebKit's INLINE layout of the clock line, ported.
//!
//! 1.5.26 markup is `#clock > #fitclockinfo > #ctime > span.hm + sup.ss + span.ap`
//! (`app/ui/js/clock.js:32`); JS empties `.ss` when seconds are off and `.ap` in 24 h mode
//! (`app/ui/js/clock.js:43-49`, tick at `:107`). CSS that drives the geometry:
//! `app/ui/css/dashboard/sidebar-weather-messages.css:9` — `#ctime` size
//! `min(--dash-clock-time-size, (var(--sidebarwidth) - 40px) / 4.3)`, `line-height:1`,
//! `text-align` start (no centring), tabular-nums/tnum; `:13` — `#ctime .ss {
//! display:inline-block; min-width:2.05ch; text-align:right }`; `:14` — `#ctime sup,
//! #ctime .ap { font-size: min(var(--dash-clock-suffix-size), 0.36em);
//! vertical-align:super }`; `app/ui/css/dashboard/control-overlay.css:120` —
//! `#ctime .ap { font-size:0.34em; margin-left:8px; letter-spacing:0.06em }` (overrides the
//! `min(...,.36em)` size); `--dash-clock-suffix-size` is 28px on the kiosk tiers
//! (`app/ui/css/dashboard/base.css:67`, `app/ui/css/dashboard/responsive.css:50`).
//!
//! The rules below are what WebKitGTK 2.52.6 actually draws, validated to <= 0.05 px at the
//! 6 fixture cases (12 h + seconds, 24 h + seconds, seconds off — x 1920x1080 lite and
//! 1024x600 balanced) in `fixtures/layout/webkit_clock_geom_*.json`, synthetic pinned time,
//! captured by `tools/capture/capture_clock_geom.sh`. All rects are relative to the `#ctime`
//! line-box top (the font boxes overhang it: `hm` starts at a negative y). DM Mono 600 + tnum:
//! * integer font metrics (validated at fs 30/40/50/60/69.77/79.07/90/100 px):
//!   ascent `A(S) = round(0.9916 S)`, descent `D(S) = round(0.310 S)`, font box
//!   `H(S) = A + D`, and EVERY glyph advance in the tnum run is the integer
//!   `adv(S) = round(0.6 S)` (`12:34` measures 235 px @79.07 px, 210 px @69.77 px);
//! * baseline `B = A(fs) + floor((fs - H(fs)) / 2)` — line-height:1 half-leading,
//!   LayoutUnit floor-quantized;
//! * `span.hm` (inline, baseline-aligned): `[0, B - A(fs), adv(fs) * len, H(fs)]`;
//! * `sup.ss` (`vertical-align:super` lifts its baseline `fs/3 + 1` px above `B`; as an
//!   inline-block it carries its own line box, inner baseline
//!   `b2 = A(fs2) + floor((fs2 - H(fs2)) / 2)`):
//!   `[hm.right, B - lift - b2, max(adv(fs2) * len, 2.05 * adv(fs2)), fs2]` — the width floor
//!   is the `2.05ch` min-width, `ch` = the same quantized advance; right-aligned text inside;
//!   when EMPTY the box collapses to height 0 with its baseline at the box bottom
//!   (`y = B - lift`) and the min-width reservation stands;
//! * `span.ap` (inline, so the box top is the font-box top):
//!   `[ss.right + 8px, B - lift - A(fs3), (adv(fs3) + 0.06 * fs3) * len, H(fs3)]` —
//!   letter-spacing lands AFTER each glyph; empty (24 h) keeps the box with width 0;
//! * `fs2 = min(SUFFIX_CAP, 0.36 * fs)` (`:14`; the cap binds at 1920 lite: 28 < 28.465),
//!   `fs3 = 0.34 * fs` (`control-overlay.css:120`, uncapped).

/// `--dash-clock-suffix-size` on the kiosk's tiers (`base.css:67`, `responsive.css:50`).
pub const SUFFIX_CAP: f32 = 28.0;

/// The advance widths the line is laid out with, measured in the face that PAINTS the run
/// (FB1-A). The mono model below is only valid for the shipped `DM Mono` clock stack: a resolved
/// user stack (`clockTextFont: "readable"` -> DejaVu Sans on the dev device) has wider digits, and the
/// seconds box placed from `0.6em` lands on top of the last minute digit (the owner's
/// seconds-overlap bug). Every field is an ADVANCE SUM, not a box width.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockAdv {
    /// `span.hm`'s advance width: where the digit run's last glyph advance ends.
    pub hm_w: f32,
    /// `ch` at the seconds size: the advance of `0` in the resolved face at `fs2`
    /// (`.ss { min-width:2.05ch }`, `sidebar-weather-messages.css:13`).
    pub ss_ch: f32,
    /// One suffix glyph's advance at `fs3` (`span.ap`, `.34em`).
    pub ap_adv: f32,
}

/// The three inline pieces of `#ctime`, as `[x, y, w, h]` rects relative to the line-box top.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockPieces {
    pub hm: [f32; 4],
    pub ss: [f32; 4],
    pub ap: [f32; 4],
}

fn adv(s: f32) -> f32 { (s * 0.6).round() }
fn asc(s: f32) -> f32 { (s * 0.9916).round() }
fn desc(s: f32) -> f32 { (s * 0.310).round() }
fn box_h(s: f32) -> f32 { asc(s) + desc(s) }

/// The rects of `hm` / `ss` / `ap` for digit run `hm_len`, seconds run `ss_len` (0 = hidden)
/// and suffix run `ap_len` (0 = 24 h) at digit font size `fs` — see the module doc for the
/// WebKit rules and their CSS citations. Lengths are in characters: the run is tabular mono,
/// so glyph advances (and both boxes' widths) are `adv(fs)` per character.
pub fn clock_pieces(fs: f32, suffix_cap: f32, hm_len: usize, ss_len: usize, ap_len: usize) -> ClockPieces {
    let fs2 = suffix_cap.min(0.36 * fs);
    let fs3 = 0.34 * fs;
    let advs = ClockAdv { hm_w: adv(fs) * hm_len as f32, ss_ch: adv(fs2), ap_adv: adv(fs3) };
    clock_pieces_w(fs, suffix_cap, advs, ss_len, ap_len)
}

/// The same line laid out from MEASURED advances ([`ClockAdv`]): the vertical model (baseline,
/// super lift, font boxes) is unchanged — it is the mono face's integer metrics — while the
/// horizontal placement uses the widths the resolved face actually paints (FB1-A). `hm_w` shifts
/// `sup.ss`/`span.ap` to the digit run's real advance end; `ss_ch` sizes the `2.05ch` floor in
/// the seconds face, so the right-aligned seconds text cannot spill back over the minutes.
pub fn clock_pieces_w(fs: f32, suffix_cap: f32, advs: ClockAdv, ss_len: usize, ap_len: usize) -> ClockPieces {
    let (a1, h1) = (asc(fs), box_h(fs));
    let b = a1 + ((fs - h1) / 2.0).floor();
    let fs2 = suffix_cap.min(0.36 * fs);
    let fs3 = 0.34 * fs;
    let lift = fs / 3.0 + 1.0;
    let hm_w = advs.hm_w;
    let b2 = asc(fs2) + ((fs2 - box_h(fs2)) / 2.0).floor();
    let ss_w = (advs.ss_ch * ss_len as f32).max(2.05 * advs.ss_ch);
    let (ss_y, ss_h) = if ss_len == 0 { (b - lift, 0.0) } else { (b - lift - b2, fs2) };
    let a3 = asc(fs3);
    ClockPieces {
        hm: [0.0, b - a1, hm_w, h1],
        ss: [hm_w, ss_y, ss_w, ss_h],
        ap: [hm_w + ss_w + 8.0, b - lift - a3, (advs.ap_adv + 0.06 * fs3) * ap_len as f32, box_h(fs3)],
    }
}
