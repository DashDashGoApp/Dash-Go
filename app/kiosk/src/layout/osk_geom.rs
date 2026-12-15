//! `osk_geom` — the body-mounted `#osk` keyboard's CSS BOX geometry, ported op-for-op from the
//! cascade the live app resolves (not the CSS source order): panel box, every `.oskrow`, every
//! `.oskkey`, the `.oskhint` line box, the `--osk-h` measured-height anchor and what that anchor
//! pushes (host `padding-bottom`). Gate: `tests/layout_osk_geom.rs` against
//! `fixtures/layout/webkit_osk_geom_<W>x<H>_<profile>.json`, captured in WebKitGTK 2.52.6 by
//! `tools/capture/wk_osk_geom.py` + `osk_geom_driver.js` (two byte-identical passes per case).
//!
//! Row *content* (which keys, labels, classes, hint string) is not duplicated here — it comes from
//! [`super::osk_rows::osk_tree`] (C8a), so content and geometry cannot drift apart.
//!
//! ## Cascade actually applied (bundle order from `app/ui/css/bundle.manifest.json`: dashboard
//! bundle first, then the lazily-injected Control bundle as `ui/control-layout.css`)
//! | property | winner | dead (beaten by a later rule of equal-or-higher specificity) |
//! |---|---|---|
//! | `#osk` placement | `control/message-scroll-feed.css:35-42` `left:50%;right:auto;transform:translateX(-50%)` | `control/messages-osk.css:30-32` `left:0;right:0` (survives only under the capture override) |
//! | `#osk` width | `message-scroll-feed.css:38` `width:min(1040px,calc(100vw - 32px))` | `control/message-forms.css:97-100` `width:100vw;max-width:none` |
//! | `#osk` padding | `message-scroll-feed.css:42` `12px 14px max(12px,env(safe-area-inset-bottom))` | `messages-osk.css:36` `10px 18px …` |
//! | `#osk` border | `messages-osk.css:37-40` 1px top only (`border-left/right/bottom:0`) | `dashboard/control-overlay.css:76` `margin-top:8px` (inert: fixed + `bottom:0`, auto height) |
//! | `.oskrow` | `message-scroll-feed.css:44-50` `gap:8px;margin-bottom:8px` + `:last-child{margin-bottom:0}` | `control-overlay.css:78` `gap:5px;margin-bottom:5px`; `message-forms.css:102-104` `gap/margin-bottom:clamp(4px,.55vw/.55vh,8px)` |
//! | `.osknumrow` | `control/theme-weather.css:57` `max-width:420px;margin-inline:auto` | — |
//! | `.oskkey` | `message-scroll-feed.css:51-57` `flex:1 1 0;min-width:0;min-height:clamp(52px,6vh,64px);font-size:clamp(18px,1.4vw,22px);padding:0 6px` | `control-overlay.css:79-83` `flex:0 0 auto;min-width:44px;min-height:var(--ctrl-tap-min);font-size:18px`; `message-forms.css:106-109`; **`message-forms.css:116-119` `@media(min-width:1280px){#osk .oskkey{min-width:46px;min-height:48px;font-size:18px} #osk .oskkey.wide{min-width:88px}}` is dead at EVERY captured tier — including the 1920-wide base tier it was written for** |
//! | `.oskkey.wide` | `message-scroll-feed.css:58-62` `flex:1.6 1 0;min-width:0`, plus `messages-osk.css:168` `.oskrow.osk-actions .oskkey.wide{min-width:70px}` (higher specificity; 60px under `@media(max-width:760px)`, `messages-osk.css:172`) | `control-overlay.css:85` `min-width:76px;font-size:14px`; `message-forms.css:111-113` `min-width:clamp(62px,7vw,92px)` |
//! | `.oskkey.space` | the item's own `flex:5 1 0` (`message-scroll-feed.css:63-64`) under a `max-width` CAP (`SPACE_MAX_W`, Q42)** | `message-forms.css:115` `max-width:360px` and `control-overlay.css:86` `max-width:280px` — both dead in 1.5.26 (the later `max-width:none`, `:65`, wins at equal specificity) |
//! | `.oskhint` | `control/theme-weather.css:56` `font-size:12px;font-weight:800;margin-top:6px;text-align:center` | — |
//!
//! `#mapkeyboard` (`dashboard/popups-alerts-maps.css:118-132`, markup `app/index.html:164`, filled
//! by `app/ui/js/map-keyboard-controls.js`) is a SECOND keyboard with the same flex values but no
//! `.osk-actions` floors — a different host, deliberately outside this model's scope.
//!
//! ## The 2.52.6 quirks this ports (each measured in the pinned container, not inferred)
//! 1. **`flex-basis: 0` + `box-sizing: border-box` distributes the CONTENT box.** With
//!    `*{box-sizing:border-box}` (`dashboard/base.css:100`) and `flex:G 1 0`, WebKit adds each
//!    item's padding+border back on top of its grown content share:
//!    `w_i = extra_i + G_i * (free - Σ extra_j) / Σ G_j`, `extra = padding-inline + border-inline`
//!    = 14px per key (6+6 padding, 1+1 border). Grow-proportional alone is wrong: at 1024x600 the
//!    actions row measures 117.390625px / 337.078125px, not 113.723077 / 355.384615. Measured with
//!    a 13-row flex sweep (grow 0.5..10, floors binding and not) — every row matched bit-exactly.
//!    (Those are 1.5.26's numbers as captured; Q42's cap then freezes the space key at
//!    [`SPACE_MAX_W`] and hands the surplus to the wides — 128.796875px there.)
//! 2. **`min-width` floors freeze and redistribute** (CSS Flexbox §9.2 maximise-flows): a floored
//!    key freezes at its floor and the rest re-share `(free - Σ frozen - Σ extra_free) / Σ G_free`;
//!    an item is never squeezed below its own padding+border (content size ≥ 0). Verified with
//!    binding floors (130px on the five actions wides → 130px × 5 + 26px space key).
//! 3. **Widths round to the nearest LayoutUnit (1/64 px), halves up**, so a row can over-cover its
//!    container by up to n/64 px (964.031250px observed) — every edge therefore stays in
//!    LayoutUnits, never in CSS px.
//! 4. **`--osk-h` is `Math.ceil(rect.height)` with `|| 300`** (`app/ui/js/shared-osk.js:179-185`),
//!    written to `<html>` inside a `requestAnimationFrame`, and hosts consume it as an integer-px
//!    `calc()` term (`messages-osk.css:12` `+24px`, `popups-alerts-maps.css:2` `+18px`).
//! 5. `mode="number"` (five real call sites) is NOT a numeric mode (`shared-osk.js:120`) — it
//!    renders the full text keyboard; `mode="numbers"` gets the pad WITHOUT `.osknumrow`
//!    (`shared-osk.js:142`), so it is full width instead of the 420px centred pad.

use serde_json::Value;

use super::launcher::RectL;
use super::osk_rows::osk_tree;
use super::sidebar_geom::{clamp_vw, js_round, lu};

/// WebKit LayoutUnit: 1/64 CSS px (`LayoutUnit.h` at webkitgtk-2.52.6).
pub const LPU: i64 = 64;

// ---- panel: message-scroll-feed.css:35-42 over messages-osk.css:28-44 -------------------------
pub const PANEL_MAX_W: f64 = 1040.0;
pub const PANEL_VIEWPORT_INSET: f64 = 32.0;
pub const PANEL_PAD_X: f64 = 14.0;
pub const PANEL_PAD_Y: f64 = 12.0;
pub const PANEL_BORDER_TOP: f64 = 1.0;

// ---- rows: message-scroll-feed.css:44-50 ------------------------------------------------------
pub const ROW_GAP: f64 = 8.0;
pub const ROW_MARGIN: f64 = 8.0;
pub const ROW_GAP_SMALL: f64 = 4.0; // messages-osk.css:171, @media(max-width:760px)
pub const SMALL_MEDIA: f64 = 760.0;
pub const NUMROW_MAX_W: f64 = 420.0; // theme-weather.css:57

// ---- keys: message-scroll-feed.css:51-66, messages-osk.css:168/172 ---------------------------
pub const KEY_PAD_X: f64 = 6.0;
pub const KEY_BORDER: f64 = 1.0;
pub const KEY_MIN_H: [f64; 3] = [52.0, 6.0, 64.0]; // clamp(52px, 6vh, 64px)
pub const GROW_KEY: f64 = 1.0;
pub const GROW_WIDE: f64 = 1.6;
pub const GROW_SPACE: f64 = 5.0;
pub const WIDE_MIN_W: f64 = 70.0;
pub const WIDE_MIN_W_SMALL: f64 = 60.0;
/// `.oskkey.space` max width. Q42 (owner D52): 1.5.26 declares a cap twice — `max-width:360px`
/// (`control/message-forms.css:115`, `#osk .oskkey.space`) and `max-width:280px`
/// (`dashboard/control-overlay.css:86`, `.oskkey.space`) — and then re-declares
/// `max-width:none` at equal specificity LATER in the bundle (`control/message-scroll-feed.css:65`),
/// so the space key grew to 355.53 / 337.08 / 241.69 px on the three captured tiers and never
/// capped. The cap restored here is the one that actually caps on those tiers: the key's grow
/// share (5 of 13) already lands under 360 px everywhere (`355.53 <= 360`), so 360 would be a
/// no-op; 280 binds at 1920 and 1024 and leaves the 756-tier (241.69 px) untouched. The freed
/// width is re-shared by the flexbox max-violation rule, i.e. to the five `.wide` keys (grow 1.6).
pub const SPACE_MAX_W: f64 = 280.0;

// ---- hint (theme-weather.css:56) and the --osk-h consumers -----------------------------------
pub const HINT_MARGIN_TOP: f64 = 6.0;
pub const OSK_H_FALLBACK: i64 = 300; // shared-osk.js:182 `|| 300`
pub const CTRL_PAGE_PAD_ADD: i64 = 24 * LPU; // messages-osk.css:12
pub const POPBODY_PAD_ADD: i64 = 18 * LPU; // popups-alerts-maps.css:2

pub use super::osk_flex::{flex_widths, flex_widths_capped, q42_row_conserved, q42_row_delta};


/// CSS px -> LayoutUnits, WebKit rounding for the grow distribution (nearest, halves up).
#[inline]
pub fn lu_px(v: f64) -> i64 {
    js_round(v * LPU as f64) as i64
}

/// One key's border-box geometry plus the content that names it.
#[derive(Debug, Clone)]
pub struct KeyBox {
    pub label: String,
    pub cls: String,
    pub rect: RectL,
}

#[derive(Debug, Clone)]
pub struct RowBox {
    pub cls: String,
    pub rect: RectL,
    pub keys: Vec<KeyBox>,
}

/// Font-metric seam: the `line-height:normal` line box (px) of each font-size lane, measured by
/// the caller (`Replay::measure` → `sidebar_geom::normal_box`). Row heights are min-height-driven
/// at every captured tier, so `0.0` reproduces them exactly; the seam only lifts a row above its
/// `clamp(52px,6vh,64px)` floor if a lane ever grew past it, and it is what makes the `.oskhint`
/// box text-driven (gated inside 2 px, not exact).
#[derive(Debug, Clone, Copy, Default)]
pub struct OskFont {
    pub key_line: f64,
    pub wide_line: f64,
    pub hint_line: f64,
}

/// The `line-height:normal` box for the app's UI face (`--sans` = Libre Franklin, `base.css:45`)
/// at the three responsive sizes the keyboard uses (`message-scroll-feed.css:55/61`,
/// `theme-weather.css:56`). `measure` receives the resolved px size and returns the line box.
pub fn font_lanes(vw: f64, mut measure: impl FnMut(f64) -> f64) -> OskFont {
    OskFont {
        key_line: measure(clamp_vw(vw, 1.4, 18.0, 22.0)),
        wide_line: measure(clamp_vw(vw, 1.05, 14.0, 18.0)),
        hint_line: measure(12.0),
    }
}

#[derive(Debug, Clone)]
pub struct OskHostPush {
    pub sel: &'static str,
    pub pad_bottom_lu: i64,
}

#[derive(Debug, Clone)]
pub struct OskGeom {
    /// Panel as the capture (and `fixtures/visual/scenes/osk_*`) frame sees it: the V3 override
    /// pins `html>body>#osk.show` to `left:0;right:0;bottom:0;margin:0`, and the app cascade's
    /// `translateX(-50%)` still applies on top — hence the negative x.
    pub panel: RectL,
    /// The same panel under the app cascade alone (`left:50%` + `translateX(-50%)`, `bottom:0`).
    pub panel_app: RectL,
    pub rows: Vec<RowBox>,
    pub hint: Option<RectL>,
    /// `Math.ceil(panel height)`, the value `measureOSK` writes to `--osk-h`.
    pub osk_h_px: i64,
    pub osk_h_css_lu: i64,
    pub hosts: Vec<OskHostPush>,
}

fn has_cls(cls: &str, want: &str) -> bool {
    cls.split_whitespace().any(|c| c == want)
}


/// Full keyboard geometry. `layer`/`shift`/`caps` are the module state the app actually reached
/// (`shared-osk.js` `_oskLayer`/`_oskShift`/`_oskCapsLock`), not what the mode asked for.
pub fn layout_osk(
    vw: f64,
    vh: f64,
    mode: &str,
    layer: &str,
    shift: bool,
    caps: bool,
    submit_label: &str,
    font: &OskFont,
) -> OskGeom {
    let tree = osk_tree(mode, layer, shift, caps, submit_label);
    layout_osk_from(&tree, vw, vh, font)
}

/// [`layout_osk`] over an ALREADY-RESOLVED row tree. The live keyboard (`osk_live`) hands in the
/// tree its own state produced — which for a multi-line field carries the D25-F1 `↵` key — and the
/// box maths below is the same code path the frozen fixtures gate, so the two cannot drift.
pub fn layout_osk_from(tree: &Value, vw: f64, vh: f64, font: &OskFont) -> OskGeom {
    layout_osk_capped(tree, vw, vh, font, SPACE_MAX_W)
}

/// [`layout_osk_from`] with the `.oskkey.space` cap supplied: [`SPACE_MAX_W`] in the product, and
/// `f64::INFINITY` for a gate replaying a 1.5.26 capture, where the cap never applied (Q42).
pub fn layout_osk_capped(tree: &Value, vw: f64, vh: f64, font: &OskFont, space_max: f64) -> OskGeom {
    let small = vw <= SMALL_MEDIA;
    let panel_w = lu_px(lu(vw - PANEL_VIEWPORT_INSET).min(PANEL_MAX_W));
    let pad_x = lu_px(PANEL_PAD_X);
    let content_w = panel_w - 2 * pad_x;
    let min_key_h = KEY_MIN_H[0].max(lu(vh * KEY_MIN_H[1] / 100.0)).min(KEY_MIN_H[2]);

    let rows_in = tree["rows"].as_array().cloned().unwrap_or_default();
    let has_hint = tree["hint"].is_string();

    let mut rows: Vec<RowBox> = Vec::with_capacity(rows_in.len());
    // panel content box top: 1px top border + 12px padding-top (the border box is bottom-pinned)
    let mut y = lu_px(PANEL_BORDER_TOP + PANEL_PAD_Y);
    for (ri, row) in rows_in.iter().enumerate() {
        let cls = row["c"].as_str().unwrap_or("oskrow").to_string();
        let keys_in = row["k"].as_array().cloned().unwrap_or_default();
        let n = keys_in.len();
        let actions = has_cls(&cls, "osk-actions");
        let numrow = has_cls(&cls, "osknumrow");
        let gap = if actions && small { ROW_GAP_SMALL } else { ROW_GAP };
        let row_w = if numrow { content_w.min(lu_px(NUMROW_MAX_W)) } else { content_w };
        let free = (row_w - gap_lu(gap) * (n.saturating_sub(1)) as i64) as f64 / LPU as f64;

        let grows: Vec<f64> = keys_in
            .iter()
            .map(|k| {
                let c = k[1].as_str().unwrap_or("");
                if has_cls(c, "space") {
                    GROW_SPACE
                } else if has_cls(c, "wide") {
                    GROW_WIDE
                } else {
                    GROW_KEY
                }
            })
            .collect();
        let extra: Vec<f64> = vec![2.0 * (KEY_PAD_X + KEY_BORDER); n];
        let floors: Vec<f64> = keys_in
            .iter()
            .map(|k| {
                if actions && has_cls(k[1].as_str().unwrap_or(""), "wide") {
                    if small { WIDE_MIN_W_SMALL } else { WIDE_MIN_W }
                } else {
                    0.0
                }
            })
            .collect();
        // Q42 (owner D52): the space key's `max-width` (see `SPACE_MAX_W`).
        let caps: Vec<f64> = keys_in
            .iter()
            .map(|k| if has_cls(k[1].as_str().unwrap_or(""), "space") { space_max } else { f64::INFINITY })
            .collect();
        let widths = flex_widths_capped(free, &grows, &extra, &floors, &caps);

        // cross size: tallest hypothetical key (min-height is shared by every key)
        let mut row_h_px = min_key_h;
        for k in &keys_in {
            let line = if has_cls(k[1].as_str().unwrap_or(""), "wide") { font.wide_line } else { font.key_line };
            row_h_px = row_h_px.max(2.0 * KEY_BORDER + line);
        }
        let row_h = lu_px(row_h_px);

        let used: i64 = widths.iter().sum::<i64>() + gap_lu(gap) * (n.saturating_sub(1)) as i64;
        // Quirk 3 shows up here: the LU-rounded items over-cover the row by up to n/64 px, and
        // `justify-content:center` centres the OVERFLOWING group (LayoutUnit division, sign kept):
        // a 10-key row at 1024x600 sits at row.x - 1/64px. No overflow-safe clamping in 2.52.6.
        let center = (row_w - used) / 2;
        // margin-inline:auto for .osknumrow centres the 420px pad (LayoutUnit division truncates)
        // .osknumrow's margin-inline:auto offset centres the 420px pad inside the content box
        let mut x = (content_w - row_w) / 2 + center;
        let mut keys: Vec<KeyBox> = Vec::with_capacity(n);
        for (ki, k) in keys_in.iter().enumerate() {
            let w = widths[ki];
            keys.push(KeyBox {
                label: k[0].as_str().unwrap_or("").to_string(),
                cls: k[1].as_str().unwrap_or("oskkey").to_string(),
                rect: RectL { x, y, w, h: row_h },
            });
            x += w + gap_lu(gap);
        }
        rows.push(RowBox { cls, rect: RectL { x: (content_w - row_w) / 2, y, w: row_w, h: row_h }, keys });
        y += row_h;
        // `#osk .oskrow:last-child{margin-bottom:0}` (message-scroll-feed.css:50) also clears the
        // last row when the .oskhint sibling follows — the fixture row pitch proves it, and
        // tests/layout_osk_geom.rs asserts the pitch per row.
        if ri + 1 < rows_in.len() {
            y += lu_px(ROW_MARGIN);
        }
    }

    let mut hint = None;
    if has_hint && font.hint_line > 0.0 {
        let hy = y + lu_px(HINT_MARGIN_TOP);
        let hh = lu_px(font.hint_line);
        hint = Some(RectL { x: 0, y: hy, w: content_w, h: hh });
        y = hy + hh;
    }
    let panel_h = y + lu_px(PANEL_PAD_Y); // padding-bottom closes the border box

    // measureOSK: --osk-h = ceil(height) || 300 on <html> (shared-osk.js:179-185)
    let osk_h_px = if panel_h <= 0 { OSK_H_FALLBACK } else { (panel_h + LPU - 1) / LPU };

    // both x origins: the capture override pins left:0, the app cascade uses left:50%; the
    // translateX(-50%) from message-scroll-feed.css:37 applies in both.
    let half = panel_w / 2;
    let bottom = lu_px(vh) - panel_h;
    let panel = RectL { x: -half, y: bottom, w: panel_w, h: panel_h };
    let panel_app = RectL { x: lu_px(lu(vw / 2.0)) - half, y: bottom, w: panel_w, h: panel_h };
    // rows/keys/hint are emitted in the pinned (fixture + visual-scene) frame, in the same
    // absolute viewport coordinates the capture dumps: panel origin + the 14px inline padding.
    let dx = panel.x + pad_x;
    let dy = panel.y;
    for r in rows.iter_mut() {
        r.rect.x += dx;
        r.rect.y += dy;
        for k in r.keys.iter_mut() {
            k.rect.x += dx;
            k.rect.y += dy;
        }
    }
    if let Some(h) = hint.as_mut() {
        h.x += dx;
        h.y += dy;
    }

    let hosts = vec![
        OskHostPush { sel: "#ctrlpage-content.ctrlpage.show.osk-open", pad_bottom_lu: osk_h_px * LPU + CTRL_PAGE_PAD_ADD },
        OskHostPush { sel: "#popbody.osk-open", pad_bottom_lu: osk_h_px * LPU + POPBODY_PAD_ADD },
    ];
    OskGeom { panel, panel_app, rows, hint, osk_h_px, osk_h_css_lu: osk_h_px * LPU, hosts }
}

#[inline]
fn gap_lu(gap: f64) -> i64 {
    lu_px(gap)
}

/// `--osk-h` before the keyboard has ever been measured (`var(--osk-h,300px)`).
pub fn host_pad_fallback(add_lu: i64) -> i64 {
    OSK_H_FALLBACK * LPU + add_lu
}

pub fn row_is_actions(row: &RowBox) -> bool {
    has_cls(&row.cls, "osk-actions")
}

pub fn count_keys(geom: &OskGeom) -> usize {
    geom.rows.iter().map(|r| r.keys.len()).sum()
}

pub fn geom_to_json(geom: &OskGeom) -> Value {
    serde_json::json!({
        "panel": [geom.panel.x, geom.panel.y, geom.panel.w, geom.panel.h],
        "panelApp": [geom.panel_app.x, geom.panel_app.y, geom.panel_app.w, geom.panel_app.h],
        "oskH": geom.osk_h_px,
        "rows": geom.rows.iter().map(|r| serde_json::json!({
            "c": r.cls,
            "rect": [r.rect.x, r.rect.y, r.rect.w, r.rect.h],
            "keys": r.keys.iter().map(|k| serde_json::json!(
                [k.label, k.cls, [k.rect.x, k.rect.y, k.rect.w, k.rect.h]])).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "hint": geom.hint.map(|h| serde_json::json!([h.x, h.y, h.w, h.h])),
        "hosts": geom.hosts.iter().map(|h| serde_json::json!([h.sel, h.pad_bottom_lu])).collect::<Vec<_>>(),
    })
}