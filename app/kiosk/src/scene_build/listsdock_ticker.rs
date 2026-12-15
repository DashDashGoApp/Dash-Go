//! T5 — the Lists-dock ticker's TEXT and MARQUEE maths, split out of `listsdock.rs` (size guard).
//!
//! `lists-dock.js:275-295` builds the ticker's inner text as the joined `title · task` list
//! (`layout::lists_ticker::ticker_render`), and the CSS paints it with `white-space:nowrap`
//! (`lists-dock.css:51`) — so every whitespace RUN collapses to one space before shaping. The
//! separator in the JS is `"  •  "` (two spaces each side); what WebKit paints (and what the
//! `dock` capture's glyph runs witness) is `" • "`.
//!
//! Marquee: `.listsdock-ticker.is-moving .listsdock-ticker-track{animation:listsdock-ticker-crawl
//! var(--listsdock-ticker-seconds,42s) linear infinite}` with
//! `@keyframes listsdock-ticker-crawl{from{transform:translate3d(0,0,0)}to{transform:translate3d(-50%,0,0)}}`
//! (`lists-dock.css:52,56`). `-50%` is 50 % of the TRACK's width (two copies), i.e. exactly one
//! copy's advance. [`crawl_offset`] is that position as a pure function of time: the renderer can
//! sample it per frame without re-measuring anything.
use serde_json::Value;

use crate::layout::lists_ticker::ticker_render;

/// The joined, whitespace-collapsed ticker text (`lists-dock.js:277` + `white-space:nowrap`).
pub fn text(summary: &Value) -> String {
    let raw = ticker_render(summary);
    let joined = raw.get("text").and_then(Value::as_str).unwrap_or("");
    collapse(joined)
}

/// `white-space:normal|nowrap` whitespace collapsing: every run of the CSS white-space
/// characters paints one space. (The JS already trimmed each item and never emits a leading or
/// trailing run, so no `trim` is needed — but the collapse is applied to the WHOLE string, so a
/// stray edge run would paint nothing anyway.)
pub fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut run = false;
    for c in s.chars() {
        if c.is_whitespace() {
            run = true;
        } else {
            if run && !out.is_empty() {
                out.push(' ');
            }
            run = false;
            out.push(c);
        }
    }
    out
}

/// The animated offset of the ticker track at `t` seconds after the animation started, for a
/// track `track_w` px wide and an animation duration of `seconds`.
///
/// The keyframes go 0 -> -50 % linearly and loop, so the offset is
/// `-track_w/2 * ((t / seconds) mod 1)`. (The track holds TWO copies, so one copy's advance is
/// `track_w/2` and the loop is seamless.) A non-positive/non-finite duration paints nothing
/// moving (CSS treats an invalid duration as `0s`, which the browser then freezes at the "to"
/// keyframe — we return the wrapped position consistently instead and let the caller decide).
pub fn crawl_offset(track_w: f64, seconds: f64, t: f64) -> f64 {
    if !(track_w.is_finite() && seconds.is_finite() && t.is_finite()) || seconds <= 0.0 {
        return 0.0;
    }
    let phase = (t / seconds).rem_euclid(1.0);
    -(track_w / 2.0) * phase
}

/// `dashboardListsDockMeasureTicker`'s decision (`lists-dock.js:296-303`, ported in
/// `layout::lists_ticker::measure_ticker`): the ticker moves when `ceil(copy_scroll_width)+48`
/// exceeds the viewport's inner width. Exposed so the scene build can say whether the painted
/// frame is the resting one.
pub fn is_moving(copy_scroll_w: f64, viewport_client_w: f64) -> bool {
    (copy_scroll_w.ceil() + 48.0) > viewport_client_w
}
