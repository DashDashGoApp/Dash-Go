//! C7a: the family-board footer alert (`js/family-board-footer.js:6-27`) — the mode decision
//! (`familyBoardFooterMode`) and the render chrome it produces (root hidden/class/dataset, lane
//! classes, the bounded urgent label, aria). Inputs are the measured seam: the summary fields
//! plus the #compliment lane width and whether the health pill (`#stale.show`) is visible.
//! Replay gate: `fixtures/layout/family_footer.json` (recorder preset `family-footer`).
use super::tier::js_number;
use serde_json::{Value, json};

/// The seams `familyBoardFooterMode`/`Render` read. `display_mode`/`urgent`/`show` are the raw
/// summary JSON values so the JS coercions (`||"none"`, `Number()`, truthiness) replay exactly.
pub struct FooterSeam<'a> {
    pub present: bool, // the summary object itself (null summary is a real case)
    pub display_mode: &'a Value,
    pub urgent: &'a Value,
    pub show: &'a Value,
    pub lane_present: bool, // #compliment (width 0 when missing)
    pub lane_width: f64, // getBoundingClientRect().width
    pub health_visible: bool, // #stale?.classList.contains("show")
}

/// JS truthiness over the recorded JSON domain (bools, strings, numbers, null).
fn js_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => {
            let x = n.as_f64().unwrap_or(f64::NAN);
            x != 0.0 && !x.is_nan()
        }
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// The three states `familyBoardFooterMode` can produce (`:6-17`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// `none` — the root keeps `hidden`; nothing paints and the lane is un-reflowed.
    None,
    /// `alert` — the 52x52 `!` badge (`#familyboardfooter.mode-alert`).
    Alert,
    /// `message` — the grid card (`#familyboardfooter.mode-message`).
    Message,
}

impl Mode {
    /// The mode string the JS writes into `className`/`dataset.mode` (`:26`).
    pub fn key(self) -> &'static str {
        match self {
            Mode::None => "none",
            Mode::Alert => "alert",
            Mode::Message => "message",
        }
    }
    pub fn shows(self) -> bool { self != Mode::None }
}

/// `familyBoardFooterMode(summary)` (`:6-17`): none/alert/message. The 760 vs 500 lane-width
/// thresholds degrade a `message` to a touch-safe `!` while the Clock/App lane (and possibly the
/// operational health pill) share the footer row.
pub fn footer_mode(s: &FooterSeam) -> &'static str {
    mode(s).key()
}

/// [`footer_mode`] as the typed state the scene builder switches on (same branches, same coerces).
pub fn mode(s: &FooterSeam) -> Mode {
    // intended = String(summary && summary.displayMode || "none")
    let intended_owned;
    let intended: &str = if !s.present || !js_truthy(s.display_mode) {
        "none"
    } else {
        intended_owned = s.display_mode.as_str().map(str::to_string).unwrap_or_else(|| js_num_label(js_number(s.display_mode)));
        &intended_owned
    };
    let urgent_n = js_number(s.urgent);
    if !s.present || !js_truthy(s.show) || urgent_n == 0.0 || urgent_n.is_nan() || (intended != "alert" && intended != "message") {
        return Mode::None;
    }
    if intended != "message" {
        return Mode::Alert;
    }
    let width = if s.lane_present { s.lane_width } else { 0.0 };
    let limit = if s.health_visible { 760.0 } else { 500.0 };
    if width > 0.0 && width < limit { Mode::Alert } else { Mode::Message }
}

/// `String(n)` for the JS `Math.max(1, Number(urgentCount)||1)` result (recorded values are
/// small; V8 prints integral doubles without a fraction, like Rust's f64 Display).
fn js_num_label(n: f64) -> String {
    format!("{}", n)
}

/// The observed render chrome (`:23-38`): mode echo, lane classes, root hidden/class/dataset/aria
/// and the child spans — compared value-for-value against the recorded fixture.
pub fn footer_render(s: &FooterSeam) -> Value {
    let mode = footer_mode(s);
    let (kids, aria) = if mode == "none" {
        (Vec::new(), "Open Family Message Board".to_string())
    } else {
        // urgentCount = Math.max(1, Number(summary.urgentCount) || 1)
        let raw = js_number(s.urgent);
        let n = 1.0f64.max(if raw == 0.0 || raw.is_nan() { 1.0 } else { raw });
        let label = format!("{} urgent {}", js_num_label(n), if n == 1.0 { "note" } else { "notes" });
        if mode == "alert" {
            (vec![json!({ "cls": "family-board-footer-mark", "text": "!" })], format!("Open Family Message Board: {label}."))
        } else {
            // note is always absent in the generated grid -> text "" and the aria trailing space.
            let extra = if n > 1.0 { format!("+{} urgent", js_num_label(n - 1.0)) } else { String::new() };
            (
                vec![
                    json!({ "cls": "family-board-footer-label", "text": "! Urgent" }),
                    json!({ "cls": "family-board-footer-extra", "text": extra }),
                    json!({ "cls": "family-board-footer-text", "text": "" }),
                ],
                format!("Open Family Message Board: {label}. "),
            )
        }
    };
    json!({
        "mode": mode,
        "lane": if s.lane_present { json!({ "alert": mode != "none", "message": mode == "message" }) } else { Value::Null },
        "root": { "hidden": mode == "none", "cls": format!("family-board-footer mode-{mode}"), "dm": mode, "aria": aria },
        "kids": kids,
    })
}

// ---- FX68: the PAINT geometry this module's mode decision feeds --------------------------------
//
// Sources (tag v1.5.26): `app/ui/css/dashboard/family-board-footer.css` (the whole file is 28
// lines) and the two committed WebKit display lists that paint the element —
// `fixtures/visual/scenes/family_{1920x1080,1024x600}.json` (the "message" card at both tiers;
// `chalk_*` carries the same element). No `#familyboardfooter` style-table entry exists (the
// dashboard captures were taken with the footer hidden), so every value below is transcribed from
// the CSS and cross-checked against those display lists — they are the capture evidence for this
// element, and the numbers in `tests/famfooter_paint.rs` are read off them.
//
// Measured (WebKit): 1920x1080 card `[535, 986.5, 620, 64]`, label line box `y=995.5 h=17`,
// text line box `y=1015.5 h=25`; 1024x600 card `[289, 517.5, 356, 54]`, label `y=524.5`, text
// `y=544.5 h=19`.

/// `#familyboardfooter{border:1px solid var(--line)}` (`:3`).
pub const BORDER: f64 = 1.0;
/// `#familyboardfooter{border-radius:14px}` (`:3`) — unchanged by the media block.
pub const RADIUS: f64 = 14.0;
/// The grid's ROW gap: `gap:3px 10px` (`:7`) / `gap:3px 7px` (`:26`).
pub const ROW_GAP: f64 = 3.0;
/// `.family-board-footer-label{font-size:14px;line-height:1.2;letter-spacing:.035em;
/// font-weight:850;text-transform:uppercase}` (`:8`).
pub const LABEL_FS: f64 = 14.0;
pub const LABEL_LH: f64 = 16.8;
/// `.family-board-footer-label{letter-spacing:.035em}` (`:8`) — 0.49 px at the 14 px size.
pub const LABEL_LS_EM: f64 = 0.035;
/// The label row's contribution to the card's height. WebKit's own grid resolves the `auto` row to
/// `floor(14 * 1.2) = 16` (the two capture heights only close with 16 — see `card_h`).
pub const LABEL_ROW: f64 = 16.0;
/// The second grid row's top, measured from the label's: `16.8 + 3 = 19.8`, snapped up to the
/// display list's 0.5 px grid = 20 in BOTH captures.
pub const ROW2_PITCH: f64 = 20.0;
/// `.family-board-footer-extra{font-size:14px;line-height:1.2;font-weight:800}` (`:9`).
pub const EXTRA_FS: f64 = 14.0;
/// `.family-board-footer-mark{font-size:31px;line-height:1;font-weight:900}` (`:6`).
pub const MARK_FS: f64 = 31.0;
pub const MARK_LH: f64 = 31.0;
/// `-webkit-line-clamp:3` (`:13`).
pub const TEXT_CLAMP: usize = 3;
/// `#familyboardfooter.mode-message{max-height:calc(100% - 12px)}` (`:7`).
pub const MAX_H_INSET: f64 = 12.0;
/// `.family-board-footer-text{font-weight:750}` (`:13`).
pub const TEXT_WEIGHT: u32 = 750;

/// The footer's resolved box/token table — one per CSS media branch (`@media(max-width:1100px)`,
/// `:23-28`). The branch keys on the VIEWPORT width, never the fit tier: the CSS has no
/// `[data-fit]` rule for this element, so lite and full profiles paint it identically.
#[derive(Clone, Copy, Debug)]
pub struct Geom {
    pub compact: bool,
    /// `#familyboardfooter{margin-left:14px}` (`:3`) / `8px` (`:24`).
    pub margin_l: f64,
    /// `padding:9px 11px` (`:7`) / `7px 9px` (`:26`).
    pub pad_y: f64,
    pub pad_x: f64,
    /// `grid-template-columns` column gap: `10px` (`:7`) / `7px` (`:26`).
    pub gap_x: f64,
    /// `mode-alert{width:52px;height:52px}` (`:5`) / `flex-basis:48px;width:48px;height:48px` (`:25`).
    pub alert_side: f64,
    /// `mode-message{max-width:620px}` (`:7`) / `max-width:360px` (`:26`).
    pub msg_max_w: f64,
    /// `mode-message{flex:1 1 clamp(280px,42vw,620px)}` (`:7`) / `flex-basis:min(44%,360px)` (`:26`).
    pub msg_basis: f64,
    /// `.family-board-footer-text{font-size:clamp(18px,1.9vh,26px);line-height:1.22}` (`:13`) /
    /// `clamp(16px,2.4vh,20px);line-height:1.24` (`:27`).
    pub text_fs: f64,
    pub text_lh_mul: f64,
    /// `#compliment.has-family-board-message #comptext{padding-inline:14px}` (`:21`) / `8px` (`:28`).
    pub comptext_pad_x: f64,
    /// `#compliment.has-family-board-message #comptext{flex-basis:120px}` (`:28`) — the compact
    /// cap; above the media query the basis is `clamp(130px,25vw,360px)` (`:21`).
    pub comptext_msg_w: f64,
}

/// The footer's resolved geometry at a viewport (`vh` only reaches the text size).
pub fn geom(vw: f64, vh: f64) -> Geom {
    let compact = vw <= 1100.0;
    if compact {
        Geom {
            compact,
            margin_l: 8.0,
            pad_y: 7.0,
            pad_x: 9.0,
            gap_x: 7.0,
            alert_side: 48.0,
            msg_max_w: 360.0,
            msg_basis: (0.44 * (vw - 2.0 * 36.0)).min(360.0),
            text_fs: (0.024 * vh).clamp(16.0, 20.0),
            text_lh_mul: 1.24,
            comptext_pad_x: 8.0,
            comptext_msg_w: 120.0,
        }
    } else {
        Geom {
            compact,
            margin_l: 14.0,
            pad_y: 9.0,
            pad_x: 11.0,
            gap_x: 10.0,
            alert_side: 52.0,
            msg_max_w: 620.0,
            msg_basis: (0.42 * vw).clamp(280.0, 620.0),
            text_fs: (0.019 * vh).clamp(18.0, 26.0),
            text_lh_mul: 1.22,
            comptext_pad_x: 14.0,
            comptext_msg_w: (0.25 * vw).clamp(130.0, 360.0).min(360.0),
        }
    }
}

impl Geom {
    /// The card's border-box height for `lines` wrapped text lines (`grid-template-rows:auto
    /// minmax(0,1fr)`, so the text row is content-sized; `auto` height container). Fitted to both
    /// captures: `2*9 + 2 + 16 + 3 + 1*25.03 = 64.03 -> 64` at 1920x1080 and
    /// `2*7 + 2 + 16 + 3 + 1*19.84 = 54.84 -> 54` at 1024x600, then capped by
    /// `max-height:calc(100% - 12px)`.
    pub fn card_h(&self, lines: usize, lane_h: f64) -> f64 {
        let body = (lines.min(TEXT_CLAMP)) as f64 * self.text_fs * self.text_lh_mul;
        let h = (2.0 * self.pad_y + 2.0 * BORDER + LABEL_ROW + ROW_GAP + body).floor();
        h.min((lane_h - MAX_H_INSET).max(1.0))
    }
}
