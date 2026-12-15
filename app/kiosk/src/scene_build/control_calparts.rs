//! F22g — the Calendars page's shared WIDGETS, measured from the `controlcals` capture
//! (`fixtures/visual/scenes/controlcals_1920x1080.json` — the real 1.5.26 page in WebKitGTK
//! 2.52.6) and the frozen CSS.
//!
//! * `ctrlCalendarManagerAction` (`control-calendars.js:26-31`) → `button.cbtn.actionbtn` with
//!   `span.bt` + `span.bd`; `ctrlCalendarManagerConfirmAction` (`:32-46`) adds
//!   `danger requiresconfirm`;
//! * `ctrlCalendarManagerBadges` (`:210-217`) → `div.calmanager-badges` + `span.calmanager-badge`;
//! * `cbtn(label,cls,fn)` → a plain `button.cbtn` whose label is a TEXT NODE.
//!
//! MEASURED:
//! * action button `min-height:64` (`tokens.css:14`), `padding:12`, `.bt` 16px/1.15 in a **26** px
//!   line box, `.bd` 13px/1.3 at **+41** from the button's top, one `.bd` line = 16 px → 70 px tall
//!   with one description line, 86 with two (`#ctrl .ctrlpage .cbtn.actionbtn`,
//!   `layout.css:188-192`, the bundle's LAST rule — it beats `consistency.css:290`'s 15px `.bt`
//!   because both are one id + three classes + element and layout.css loads later);
//! * badge `border:1px;padding:4px 7px;font:800 10px/1 var(--mono);letter-spacing:.035em`
//!   (`calendar-manager-visibility.css:7`): 20 px tall, width = the mono text + 16. DM Mono's 10 px
//!   advance is 6.0 px and the capture's badges are exactly `chars x 6.35` (`Shown` = 31.75 → 47.75).
use super::control::{font, fr_tracks, style, Painter, CARD};
use super::keys::seg;
use super::Rect;

/// `.bd`'s used line box: `floor(13 * 1.3)` (`layout.css:190`).
pub const BD_LH: f64 = 16.0;
/// The button's top -> the `.bd`'s first line (measured 733 -> 774 on every two-column button).
pub const BD_TOP: f64 = 41.0;
/// `.bt`'s used line box: the 17 px button strut's normal line height (measured 26).
pub const BT_LH: f64 = 26.0;
/// `.bd`'s `margin-top` (`layout.css:191`).
pub const BD_GAP: f64 = 4.0;
/// MEASURED advance correction: WebKit's hinted pen on Libre Franklin is ~2.7 % wider than
/// `Replay::measure`'s shaped advance (the same seam `control_disp_ui::ADV` records).
pub const ADV: f64 = 0.973;

/// What a `caction`'s class list says about its paint.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// `cbtn actionbtn`
    Plain,
    /// `cbtn actionbtn primary`
    Primary,
    /// `cbtn actionbtn danger requiresconfirm`
    Danger,
}

/// One `div`/`p`/`span` element key (`parent>seg[..]`).
pub fn key(parent: &str, tag: &str, cls: &[&str], idx: usize) -> String {
    format!("{parent}>{}", seg(tag, cls, None, idx))
}

/// The wrapped lines 1.5.26's inline flow produces for `text` in `avail` (see [`ADV`]).
pub fn lines_of(p: &mut Painter, text: &str, px: f64, weight: u32, avail: f64) -> Vec<String> {
    super::control_overview::wrap_text(p, text, "Libre Franklin", weight, px, avail * ADV)
}

/// One `span.calmanager-badge`'s width: its UPPERCASE mono text + 14 padding + 2 border.
pub fn badge_w(label: &str) -> f64 {
    label.chars().count() as f64 * 6.35 + 16.0
}

/// One `span.calmanager-badge` (`calendar-manager-visibility.css:7-11`), 20 px tall.
pub fn badge(p: &mut Painter, parent: &str, idx: usize, label: &str, cls: &str, x: f64, y: f64) {
    let tok = p.t.clone();
    let k = key(parent, "span", &["calmanager-badge", cls], idx);
    // `calendar-manager-visibility.css:5-9`, one row per class: the base badge is a
    // `--line-soft` ring with NO fill and `--dim` text; `shown`/`healthy` take the ok state pair,
    // `hidden`/`readonly` the quiet fill, `attention` the warn pair, `twoway` the accent pair.
    let (bg, bc, fgc) = match cls {
        "shown" | "healthy" => (tok.state_ok_bg.as_str(), tok.state_ok_border.as_str(), tok.fg.as_str()),
        "hidden" | "readonly" => (tok.fill_quiet.as_str(), tok.line_soft.as_str(), tok.dim.as_str()),
        "attention" => (tok.state_warn_bg.as_str(), tok.state_warn_border.as_str(), tok.fg.as_str()),
        "twoway" => (tok.badge_twoway_bg.as_str(), tok.badge_twoway_border.as_str(), tok.fg.as_str()),
        _ => ("transparent", tok.line_soft.as_str(), tok.dim.as_str()),
    };
    let mut st = style(bg, "", 1.0, bc, 999.0, "", fgc, font("DM Mono", 10.0, "800", 0.035 * 10.0));
    st.font.text_transform = "uppercase".into();
    let w = badge_w(label);
    p.boxy([x, y, w, 20.0], &st, &k);
    // MEASURED: the badge's ink sits 3 px below its border box (`font:800 10px/1` + `padding:4px`).
    let gh = glyph_h(p, "DM Mono", 800, 10.0);
    p.run([x + 8.0, y + 3.0, w - 16.0, gh], label, &st, &format!("{k}~t0"));
}

/// One `button.cbtn.actionbtn` (`layout.css:188-192`) with its two label runs and its hit target.
#[allow(clippy::too_many_arguments)]
pub fn act(p: &mut Painter, parent: &str, idx: usize, tag: &str, kind: Kind, bt: &str, bd: &str, r: Rect) {
    let tok = p.t.clone();
    let classes: &[&str] = match kind {
        Kind::Plain => &["cbtn", "actionbtn"],
        Kind::Primary => &["cbtn", "actionbtn", "primary"],
        Kind::Danger => &["cbtn", "actionbtn", "danger", "requiresconfirm"],
    };
    let k = key(parent, "button", classes, idx);
    // D52 — the BALANCED cascade, the same pair `control_painter::cbtn_paint` resolves (it
    // re-resolves any `button.cbtn` this literal paints, so the two can never drift): plain
    // `--ctrl-fill`, `.primary` `--ctrl-accent-bg`, `.danger`/`.requiresconfirm` `--ctrl-danger-bg`.
    let (bg, bc, fgc) = match kind {
        Kind::Plain => (tok.fill.as_str(), tok.line_soft.as_str(), tok.fg.as_str()),
        Kind::Primary => (tok.accent_bg.as_str(), tok.accent_border.as_str(), tok.fg.as_str()),
        Kind::Danger => (tok.danger_bg.as_str(), tok.danger_border.as_str(), tok.danger_fg.as_str()),
    };
    let st = style(bg, "", 1.0, bc, 10.0, "", fgc, font("Libre Franklin", 17.0, "400", 0.0));
    p.boxy(r, &st, &k);
    let bt_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", fgc, font("Libre Franklin", 16.0, "850", 0.0));
    let bk = key(&k, "span", &["bt"], 0);
    let gh = glyph_h(p, "Libre Franklin", 850, 16.0);
    p.run([r[0] + 13.0, r[1] + 12.0, r[2] - 26.0, gh], bt, &bt_st, &format!("{bk}~t0"));
    if !bd.is_empty() {
        let bd_st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
        let dk = key(&k, "span", &["bd"], 1);
        let d_gh = glyph_h(p, "Libre Franklin", 400, 13.0);
        let mut ly = r[1] + BD_TOP;
        for line in lines_of(p, bd, 13.0, 400, r[2] - 26.0) {
            p.run([r[0] + 13.0, ly, r[2] - 26.0, d_gh], &line, &bd_st, &format!("{dk}~t0"));
            ly += BD_LH;
        }
    }
    p.hit(r, tag);
}

/// An action button's height at `w` (`min-height:64`, `.bt` 26, `.bd` at 16 per line).
pub fn act_h(p: &mut Painter, bd: &str, w: f64) -> f64 {
    let n = if bd.is_empty() { 0.0 } else { lines_of(p, bd, 13.0, 400, w - 26.0).len().max(1) as f64 };
    (12.0 + BT_LH + if bd.is_empty() { 0.0 } else { BD_GAP } + n * BD_LH + 12.0).max(64.0)
}

/// `(ascent + descent)` of one run — the rect height that puts the glyph on the rect's top.
///
/// FX43: through [`Replay::measure_cached`] — this probe is the same `"Hxg"` for a handful of
/// (face, weight, px) triples and every Calendar-Manager action button asks it twice per build (the
/// dry pass and the paint pass), so the uncached shape was pure repeat work. Same numbers by
/// construction (`measure_cached` is the documented deterministic memo of `measure`).
pub fn glyph_h(p: &mut Painter, family: &str, weight: u32, px: f64) -> f64 {
    let m = p.rp.measure_cached("Hxg", family, weight, px as f32, 0.0);
    (m.ascent + m.descent) as f64
}

/// The track list of an `auto-fit,minmax(min(100%,220px),1fr)` grid (`layout.css:222`) with `n`
/// items: WebKit creates `floor((w+gap)/(220+gap))` tracks, collapses the empty ones, and the
/// filled tracks are `fr` shares of `w` (`#ctrlcals .calmanager-actions` measures 2 x 562 at 1132,
/// 4 x 269.5 at 1102).
pub fn tracks(w: f64, n: usize, gap: f64) -> Vec<f64> {
    // `.calmanager-top-actions` / `.calmanager-actions` are on `layout.css:216-226`'s 220 px rule and
    // are NOT among the grids the compact tier re-minimums (`:264-267` lists actiongroup / setting /
    // ctrl only) — MEASURED at 1024x600: the manager's action rows keep three tracks of 260/102.
    let cols = crate::scene_build::control_tier::auto_fit(w, n, 220.0, gap);
    fr_tracks(w - gap * (cols - 1) as f64, cols)
}

/// One wrapped text block (`p`, `div.calmanager-note`, `div.calmanager-detail`): every line a run on
/// its own `lh` line box. `k` is the ELEMENT key; line `i` gets `~ti`. Returns the block's height.
#[allow(clippy::too_many_arguments)]
pub fn para(p: &mut Painter, k: &str, text: &str, px: f64, lh: f64, weight: u32, color: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", color, font("Libre Franklin", px, &weight.to_string(), 0.0));
    let gh = glyph_h(p, "Libre Franklin", weight, px);
    let mut ly = y;
    let lines = super::control_overview::wrap_text(p, text, "Libre Franklin", weight, px, w * ADV);
    for (i, line) in lines.iter().enumerate() {
        p.run([x, ly, w, gh], line, &st, &format!("{k}~t{i}"));
        ly += lh;
    }
    lines.len() as f64 * lh
}

/// A `div.calmanager-heading` (`consistency.css:274`): 17px/850, `line-height:1.12` = 19 px.
pub fn heading(p: &mut Painter, k: &str, text: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let st = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 17.0, "850", 0.0));
    let gh = glyph_h(p, "Libre Franklin", 850, 17.0);
    p.run([x, y, w, gh], text, &st, &format!("{k}~t0"));
    19.0
}

/// `div.calmanager-title`'s 12 px dot + `strong` run (`consistency.css:279-281`); returns the
/// title's own content width (dot 12 + 9 gap + the name's advance). The dot is
/// `border-radius:50%` on a 12x12 box and carries `box-shadow:0 0 0 2px rgba(255,255,255,.10)`
/// (`consistency.css:281`); WebKit serialises the percentage radius as `50`, which is what the
/// capture's `rad` row carries (the renderer clamps 50 to the box's half-extent, i.e. a circle).
pub fn title(p: &mut Painter, parent: &str, name: &str, color: &str, x: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let tk = key(parent, "div", &["calmanager-title"], 0);
    let dk = key(&tk, "span", &["calmanager-dot"], 0);
    let dst = style(color, "", 0.0, tok.line.as_str(), 50.0, "rgba(255, 255, 255, 0.1) 0px 0px 0px 2px", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    p.boxy([x, y + 3.0, 12.0, 12.0], &dst, &dk);
    let sk = key(&tk, "strong", &[], 0);
    let tst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "700", 0.0));
    let gh = glyph_h(p, "Libre Franklin", 700, 16.0);
    p.run([x + 21.0, y, 400.0, gh], name, &tst, &format!("{sk}~t0"));
    let m = p.rp.measure_cached(name, "Libre Franklin", 700, 16.0, 0.0);
    21.0 + m.caret.last().copied().unwrap_or(0.0) as f64
}

/// An `article.calmanager-row`'s own frame (`consistency.css:277`): `padding:13px`, radius 14,
/// `background:var(--card)`.
pub fn row_box(p: &mut Painter, k: &str, x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    let st = style(CARD, "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 16.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, k);
}

/// The group card every Calendar Manager section shares (`consistency.css:273`).
pub fn group_card(p: &mut Painter, k: &str, x: f64, y: f64, w: f64, h: f64) {
    let tok = p.t.clone();
    let st = style(tok.fill.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 14.0, "400", 0.0));
    p.boxy([x, y, w, h], &st, k);
}

/// `ctrlCalendarManagerSourceRow`'s `data-calendar-source`: the row's `url`, carried on the tag.
pub fn toggle_tag(url: &str) -> String {
    format!("cal:toggle:{url}")
}

/// `ctrlCalendarChipColor` (`control-calendars.js:58-79`): the named palette, a `#rgb`/`#rrggbb` or
/// `rgb()/rgba()` passthrough, and the `#7fd6a8` fallback — the exact table.
pub fn chip_color(raw: &str) -> String {
    let s = raw.trim();
    if let Some(h) = s.strip_prefix('#')
        && (h.len() == 3 || h.len() == 6) && h.chars().all(|c| c.is_ascii_hexdigit()) {
            return s.to_string();
        }
    let lower = s.to_lowercase();
    if (lower.starts_with("rgb(") || lower.starts_with("rgba(")) && s.contains(')') {
        let inner = &s[s.find('(').unwrap_or(0) + 1..];
        let nums: Vec<&str> = inner.split([',', ' ', ')']).filter(|t| !t.is_empty()).collect();
        if nums.len() >= 3 && nums[..3].iter().all(|n| n.parse::<u32>().is_ok()) {
            return format!("rgb({},{},{})", nums[0], nums[1], nums[2]);
        }
    }
    match lower.as_str() {
        "red" => "#e35d4f",
        "orange" => "#df8a1f",
        "yellow" | "gold" => "#ddb13d",
        "green" | "work" => "#76b82a",
        "teal" | "family" => "#30b59f",
        "cyan" => "#3fb7d6",
        "blue" | "personal" => "#4aa3f3",
        "purple" | "violet" => "#9b7aff",
        "pink" | "holiday" | "holidays" => "#d75f8f",
        "grey" | "gray" | "dst" => "#8d969d",
        "trash" => "#7f7774",
        "moon" => "#d99520",
        "seasons" => "#2fb596",
        _ => "#7fd6a8",
    }
    .to_string()
}
