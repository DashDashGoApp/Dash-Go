//! `dtApplyCardColor` (`event-popup.js:238-251`) — the calendar-colour tint every day-popup card
//! carries, in both the tier the card is painted on and the theme's light/dark half.
//!
//! 1.5.26 writes three INLINE declarations on the card element and one custom property:
//!
//! ```js
//! card.style.setProperty("--dt-cal-color", color);   // :242
//! card.style.borderLeftColor = color;                // :243
//! card.style.backgroundColor = …;                    // :246 (lite) / :249 (base)
//! card.style.borderColor     = …;                    // :247 (lite) / :250 (base)
//! ```
//!
//! `--dt-cal-color` is set but NO stylesheet consumes it (`git grep dt-cal-color v1.5.26 --
//! app/ui/css` finds nothing): the tint is entirely the inline style, so the two branches below are
//! the whole rule. The colour itself is `dtEventColor` (`:229`): `ev.cal.color || "var(--accent)"`.
//!
//! * BASE tier (`:249-250`, `dtColorToRgba` `:149-152`): the colour's own channels with alpha
//!   0.15/0.17 (bg) and 0.34 (border) — and, when the value does not PARSE (the `var(--accent)`
//!   fallback), the literal `rgba(127,214,168,0.14)` / `rgba(127,214,168,0.30)`.
//! * LITE tier (`:245-247`, `dtOpaque` `:141-143`): an OPAQUE `rgb()` of the colour blended over
//!   the PANEL base — flat software paint, no translucent stack. The panel base is
//!   `dtPanelBaseRGB` (`:144-148`): `--panel` composited over `--bg`. Here an unparsable colour
//!   falls back to the RESOLVED `--accent` (`paint.accentRGB`, `:236`), not the literal green.
//!
//! Alphas (`:239-241`): bg 0.15 (list, dark) / 0.13 (list, light) / 0.17 (timeline + all-day,
//! dark) / 0.14 (light); border 0.34 dark / 0.42 light. "Light" is `dtIsLightTheme` (`:225-228`):
//! `data-theme` in paper / softmorning / daylight.
//!
//! Verified channel-for-channel against the committed WebKit frames: the lite list card on
//! `#7fd6a8` is `rgb(33, 46, 41)` / `rgb(54, 83, 70)` (`scenes/daylist_1920x1080.json`), the lite
//! timeline card `rgb(35, 50, 44)` / `rgb(54, 83, 70)` (`scenes/day_1920x1080.json`) and the
//! balanced timeline card `rgba(127, 214, 168, 0.17)` / `rgba(127, 214, 168, 0.34)`
//! (`scenes/day_1024x600.json`) — `tests/popup_tint.rs` pins the arithmetic, `tests/
//! popup_tint_capture.rs` the colours of a two-calendar day popup.
use crate::visual::varcolor;

use super::popup_day::Tokens;

/// The three `dtApplyCardColor` call sites: `dtBuildTimelineCard` (`day-popup.js:46`, kind
/// `"timeline"`), `dtBuildListCard` (`event-popup.js:281`, `"list"`) and `dtBuildAllDayCard`
/// (`:270`, `"allday"`). Only the LIST alpha differs.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Timeline,
    List,
    AllDay,
}

/// What `dtApplyCardColor` leaves on the card: `background-color`, `border-color` and — for the
/// `.dt-card-dot` of `dtCalendarMeta` (`event-popup.js:257`) — the raw calendar colour.
///
/// NOTE the ORDER of the declarations: `:243` sets `borderLeftColor` first, then `:247`/`:250` set
/// the `border-color` SHORTHAND, which rewrites all four longhands — so the 6 px left edge ends up
/// in the blended border colour, not in the raw one. The committed frames prove it: a `#e0524f`
/// list card on the lite tier paints `bc [87,38,39] x4` (`scenes/daycolors_1920x1080.json`).
pub(super) struct Tint {
    pub bg: String,
    pub border: String,
    /// `dtEventColor(ev)` — the dot's background.
    pub dot: String,
}

/// `dtParseColor(...).rgb` (`event-popup.js:126-140`) as 8-bit channels: `#rgb`, `#rrggbb`,
/// `rgb()`/`rgba()`; `None` for anything else (`var(--accent)` included).
fn channels(s: &str) -> Option<[i64; 3]> {
    let q = varcolor::parse(s)?.quantised();
    Some([q[0] as i64, q[1] as i64, q[2] as i64])
}

/// `dtBlendRGB` (`:141-143`): `Math.round(fg*a + bg*(1-a))` per channel.
fn over(fg: [i64; 3], bg: [i64; 3], a: f64) -> [i64; 3] {
    std::array::from_fn(|i| (fg[i] as f64 * a + bg[i] as f64 * (1.0 - a)).round() as i64)
}

fn rgb(c: [i64; 3]) -> String {
    format!("rgb({}, {}, {})", c[0], c[1], c[2])
}

fn rgba(c: [i64; 3], a: f64) -> String {
    format!("rgba({}, {}, {}, {})", c[0], c[1], c[2], a)
}

/// `#pop{background:linear-gradient(var(--panel),var(--panel)),var(--bg)}` flattened for painting —
/// idempotent on an already-flattened (opaque) `--panel`; a RAW translucent one would show through.
pub(super) fn flat_panel(bg: &str, panel: &str) -> String { let [r, g, b] = panel_base(bg, panel); format!("rgb({r}, {g}, {b})") }

/// `dtPanelBaseRGB(style)` (`event-popup.js:144-148`): `--panel` over `--bg`. `--bg` falls back to
/// `[20,32,41]` and a MISSING `--panel` to `--bg`, exactly as the JS does.
pub(super) fn panel_base(bg: &str, panel: &str) -> [i64; 3] {
    let base = channels(bg).unwrap_or([20, 32, 41]);
    match varcolor::parse(panel) {
        Some(p) => {
            let q = p.quantised();
            over([q[0] as i64, q[1] as i64, q[2] as i64], base, p.a as f64)
        }
        None => base,
    }
}

/// The painted tint for a card of `kind` on calendar colour `cal` (empty = no calendar colour).
/// D52: the Balanced branch only — translucent `dtColorToRgba` alphas over the panel, and the
/// literal-green fallback for a colour that does not parse. The Lite branch (an OPAQUE blend of
/// `accentRGB` into `--panel`, `event-popup.js:246-247`) is gone.
pub(super) fn tint(cal: &str, kind: Kind, tk: &Tokens) -> Tint {
    // `ev.cal.color || "var(--accent)"` (`:229`): a row with no colour passes the VAR REFERENCE
    // through, which `dtParseColor` cannot read, so it takes the literal-green fallback.
    let raw = cal.trim();
    let own = if raw.is_empty() { None } else { channels(raw) };
    let accent = channels(&tk.accent).unwrap_or([127, 214, 168]);
    // `dot.style.backgroundColor = dtEventColor(ev)`: the element resolves `var(--accent)`, so a row
    // without a colour gets the accent dot.
    let dot = own.map(rgb).unwrap_or_else(|| rgb(accent));
    let light = tk.light;
    let bg_a = match kind {
        Kind::List => if light { 0.13 } else { 0.15 },
        _ => if light { 0.14 } else { 0.17 },
    };
    let bd_a = if light { 0.42 } else { 0.34 };
    let (bg, border) = match own {
        Some(c) => (rgba(c, bg_a), rgba(c, bd_a)),
        // `dtColorToRgba`'s non-parsing fallback (`:149-152`) — the literal green, NOT the accent.
        None => {
            let a = |v: f64| if v > 0.25 { 0.30 } else { 0.14 };
            (format!("rgba(127, 214, 168, {})", a(bg_a)), format!("rgba(127, 214, 168, {})", a(bd_a)))
        }
    };
    Tint { bg, border, dot }
}
