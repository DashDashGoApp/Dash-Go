//! F22d — the Display page's **Theme** card body (`#ctrltheme`), 1:1 with `control-theme.js` +
//! `dashboard/control-theme-actions-lite.css`.
//!
//! `renderCtrlThemeData` (`control-theme.js:7-124`) builds three children in the host's
//! `gap:12px` column: the `.themeintro` explainer (`:12-16`), `#themegrid.themegroups` (`:27`) —
//! one `details.themegroup` per `themeInfo().group` in `THEME_GROUP_ORDER` order with
//! `Readability`/`Core` open (`:57-80`) — and the `.themeactions` row of three `cbtn`s
//! (`:83-123`). A card is `button.themebtn.preview` + `cur`/`sel` for the active theme (`:30`) with
//! a `.themepreview` mini-dashboard inside (`:32-44`): a `tpbar`, a three-cell `tpgrid` and a
//! `tpchip`, all tinted from the theme's own CSS variables (`themeVars`, `config-theme-meta.js:127`).
use crate::visual::styles::PaintStyle;

use super::control::{font, lh_explicit, lh_normal, style, Painter};
use super::control_overview::wrap_text;
use super::keys::seg;

/// `THEME_BASE` (`config-theme-meta.js:115-121`) — the `:root` defaults a theme merges onto.
const BASE: [(&str, &str); 7] = [
    ("bg", "#0a0a0d"),
    ("panel", "rgba(255,255,255,0.025)"),
    ("fg", "#e8e8ea"),
    ("accent", "#8fc4a6"),
    ("today", "#d9c074"),
    ("sat", "#8bb4d4"),
    ("sun", "#d99a9a"),
];

/// `themeVars(name)` for the seven variables `.themepreview` uses (`control-theme.js:33-37`).
fn theme_vars(name: &str) -> [String; 7] {
    let mut out: [String; 7] = [String::new(), String::new(), String::new(), String::new(), String::new(), String::new(), String::new()];
    for (i, (k, def)) in BASE.iter().enumerate() {
        let prop = format!("--{k}");
        out[i] = crate::visual::themes_gen::theme(name)
            .and_then(|t| t.iter().find(|(p, _)| *p == prop).map(|(_, v)| (*v).to_string()))
            .unwrap_or_else(|| (*def).to_string());
    }
    out
}

/// One theme card's build inputs: `(slug, label, group)`.
struct Card {
    slug: String,
    label: String,
}

/// `#ctrltheme`'s body. `themes` is the server's `/api/themes` list, `current`/`base` its two
/// slugs, `seasonal` its flag. Returns the content height.
pub(crate) fn body(p: &mut Painter, key: &str, x: f64, w: f64, top: f64, themes: &[String], current: &str, base: &str, seasonal: bool) -> f64 {
    let tok = p.t.clone();
    let host = format!("{key}>{}>{}", seg("div", &["ctrlsecbody"], None, 0), seg("div", &["ctrlrow"], Some("ctrltheme"), 0));
    let mut y = top;

    // `.themeintro` (`:2-4`): padding 10px 13px, 14 radius, `--ctrl-fill-quiet`.
    let intro = format!("{host}>{}", seg("div", &["themeintro"], None, 0));
    let (cur_label, _) = super::control_disp_thememeta::theme_info(current);
    let (base_label, _) = super::control_disp_thememeta::theme_info(base);
    let title = format!("Active: {cur_label} · Selected: {cur_label} · Seasonal base: {base_label}");
    let sub = "Choose a preview, then apply it. Readability themes are tuned for distance, glare, or low-light use. Optional observance themes appear only when their matching enabled holiday calendar reports the occasion today.";
    let t_lh = lh_explicit(15.0, 1.18);
    let s_lh = lh_explicit(13.0, 1.28);
    let sub_lines = wrap_text(p, sub, "Libre Franklin", 400, 13.0, w - 28.0);
    let ih = 2.0 + 20.0 + t_lh + 3.0 + s_lh * sub_lines.len() as f64;
    p.boxy([x, y, w, ih], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &intro);
    let tk = format!("{intro}>{}", seg("div", &["themeintrotitle"], None, 0));
    super::control_disp_util::run_rect(p, [x + 14.0, y + 11.0, w - 28.0, t_lh], &title, &style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 15.0, "800", 0.0)), &format!("{tk}~t0"));
    let sk = format!("{intro}>{}", seg("div", &["themeintrosub"], None, 1));
    let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dimmer.as_str(), font("Libre Franklin", 13.0, "400", 0.0));
    let mut ly = y + 11.0 + t_lh + 3.0;
    for line in &sub_lines {
        super::control_disp_util::run_rect(p, [x + 14.0, ly, w - 28.0, s_lh], line, &sst, &format!("{sk}~t0"));
        ly += s_lh;
    }
    y += ih + 12.0;

    // The group order (`:25`) and the layout inside `#themegrid` (`:5`): padding 7, gap 7.
    let groups = order_groups(themes);
    let grid_h = 2.0 + 14.0 + group_heights(p, &groups, w - 30.0);
    let grid = format!("{host}>{}", seg("div", &["themegroups"], Some("themegrid"), 1));
    p.boxy([x, y, w, grid_h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 14.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &grid);
    let mut gy = y + 1.0 + 7.0;
    let gw = w - 2.0 - 14.0;
    for (gi, (group, cards)) in groups.iter().enumerate() {
        gy = theme_group(p, &grid, gi, group, cards, current, x + 1.0 + 7.0, gw, gy) + 7.0;
    }
    y += grid_h + 12.0;

    // `.themeactions` (`:48-49`): a `ctrlrow` of three `cbtn`s, `gap:8px`, `min-height:40px`,
    // `padding:8px 12px` (`:49-50`).
    let actions = format!("{host}>{}", seg("div", &["ctrlrow", "themeactions"], None, 2));
    let labels: [(String, bool); 3] = [
        ("Already active".to_string(), true),
        (format!("Seasonal rotation: {}", if seasonal { "on" } else { "off" }), seasonal),
        ("Use selected theme as seasonal base".to_string(), false),
    ];
    // FX96 item 5: `flex:1 1 0;max-width:320px` — three equal tracks (138.1/196.3/323.6 before).
    let bw = super::control_set_ui::row_btn_w(w, labels.len(), 8.0);
    let mut bx = x;
    for (i, (label, on)) in labels.iter().enumerate() {
        let cls: Vec<&str> = match (i, *on) {
            (0, _) => vec!["cbtn", "primary"],
            (_, true) => vec!["cbtn", "on"],
            (_, false) => vec!["cbtn"],
        };
        let bkey = format!("{actions}>{}", seg("button", &cls, None, i));
        let mut f = font("Libre Franklin", 16.0, "400", 0.0);
        f.line_height = "normal".into();
        let st = style(if i == 0 { "rgba(68, 86, 76, 0.2)" } else { tok.fill_quiet.as_str() }, "", 1.0, tok.line_soft.as_str(), 10.0, "", if i == 0 { "rgb(119, 155, 138)" } else { tok.fg.as_str() }, f.clone());
        p.boxy([bx, y, bw, 48.0], &st, &bkey);
        let lh = lh_normal(p.rp, "Libre Franklin", 400, 16.0, 0.0);
        super::control_disp_util::run_rect(p, [bx + 13.0, y + (48.0 - lh) / 2.0, bw - 26.0, lh], label, &st, &format!("{bkey}~t0"));
        p.hit([bx, y, bw, 48.0], &format!("theme:act:{i}"));
        bx += bw + 8.0;
    }
    y + 48.0 - top
}

/// The theme groups in `control-theme.js:18-25` order: `valid` names minus `dark`/`default`, in
/// `THEME_GROUP_ORDER`, then any other group sorted.
fn order_groups(themes: &[String]) -> Vec<(String, Vec<Card>)> {
    use super::control_disp_thememeta::{theme_info, THEME_GROUP_ORDER};
    let mut groups: Vec<(String, Vec<Card>)> = Vec::new();
    for slug in themes.iter().filter(|n| !n.is_empty() && *n != "dark" && *n != "default") {
        let (label, group) = theme_info(slug);
        match groups.iter_mut().find(|(g, _)| *g == group) {
            Some((_, v)) => v.push(Card { slug: slug.clone(), label }),
            None => groups.push((group, vec![Card { slug: slug.clone(), label }])),
        }
    }
    let mut out: Vec<(String, Vec<Card>)> = Vec::new();
    for g in THEME_GROUP_ORDER {
        if let Some(pos) = groups.iter().position(|(name, _)| name == g) {
            out.push(groups.remove(pos));
        }
    }
    groups.sort_by(|a, b| a.0.cmp(&b.0));
    out.extend(groups);
    out
}

/// The `#themegrid` content height for a whole group list (`gap:7px` between groups).
fn group_heights(p: &mut Painter, groups: &[(String, Vec<Card>)], inner_w: f64) -> f64 {
    let mut h = 0.0f64;
    for (i, (g, cards)) in groups.iter().enumerate() {
        if i > 0 {
            h += 7.0;
        }
        h += group_height(p, g, cards.len(), inner_w);
    }
    h
}

/// One `details.themegroup`: 2 px borders + the 48 px summary, plus the cards grid when open.
fn group_height(p: &mut Painter, group: &str, count: usize, inner_w: f64) -> f64 {
    let mut h = 2.0 + 48.0;
    if open_group(group) {
        let cols = super::control_disp_thememeta::group_columns(group, count) as f64;
        let _card_w = (inner_w - 2.0 - 14.0 - 6.0 * (cols - 1.0)) / cols;
        let _ = p;
        let rows = (count as f64 / cols).ceil();
        h += 14.0 + rows * 72.19 + 6.0 * (rows - 1.0);
    }
    h
}

/// `openGroups = new Set(["Readability","Core"])` (`control-theme.js:57`).
fn open_group(group: &str) -> bool {
    group == "Readability" || group == "Core"
}

/// One group: the summary, then (when open) the card grid. Returns its bottom.
fn theme_group(p: &mut Painter, grid: &str, gi: usize, group: &str, cards: &[Card], current: &str, x: f64, w: f64, y: f64) -> f64 {
    let tok = p.t.clone();
    let key = format!("{grid}>{}", seg("details", &["themegroup"], None, gi));
    let open = open_group(group);
    let cols = super::control_disp_thememeta::group_columns(group, cards.len());
    let inner = w - 2.0 - 14.0;
    let card_w = (inner - 6.0 * (cols - 1) as f64) / cols as f64;
    let rows = cards.len().div_ceil(cols);
    let grid_h = 14.0 + rows as f64 * 72.19 + 6.0 * (rows.max(1) - 1) as f64;
    let h = 2.0 + 48.0 + if open { grid_h } else { 0.0 };
    p.boxy([x, y, w, h], &style(tok.fill_quiet.as_str(), "", 1.0, tok.line_soft.as_str(), 12.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &key);
    let sum = format!("{key}>{}", seg("summary", &["themegrouphead"], None, 0));
    let mut sf = font("DM Mono", 12.0, "800", 0.11 * 12.0);
    sf.text_transform = "uppercase".into();
    let sst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.dim.as_str(), sf.clone());
    if open {
        // `.themegroup[open]>.themegrouphead{border-bottom:1px solid var(--line-soft)}` (`:18`).
        let mut bst = sst.clone();
        // `border-bottom:1px solid var(--line-soft)` — the bottom slot, per the capture
        // (`bw [0,0,1,0]`; same defect FX26j fixed in `control_overview.rs:151`, FX26m45 here).
        bst.border_width = [0.0, 0.0, 1.0, 0.0];
        bst.border_style = ["none".into(), "none".into(), "solid".into(), "none".into()];
        bst.border_color = [tok.line.as_str().into(), tok.line.as_str().into(), tok.line_soft.as_str().into(), tok.line.as_str().into()];
        p.boxy([x + 1.0, y + 1.0, w - 2.0, 48.0], &bst, &sum);
    } else {
        p.boxy([x + 1.0, y + 1.0, w - 2.0, 48.0], &sst, &sum);
    }
    let label = format!("{group} · {}", cards.len());
    let lh = lh_normal(p.rp, "DM Mono", 800, 12.0, 0.11 * 12.0);
    // The 48 px summary centres its one line in the 30 px content box (`padding:8px 10px`).
    super::control_disp_util::run_rect(p, [x + 11.0, y + 1.0 + 8.0 + (30.0 - lh) / 2.0, w - 22.0, lh], &label, &sst, &format!("{sum}~t0"));
    // A CLOSED `details.themegroup` still LAYS OUT its cards in 1.5.26 (the capture lists them at
    // y=804 under a 50 px group box) — they are clipped by `.themegroup{overflow:hidden}` (`:7`),
    // so they are painted, clipped and inert, and add no height (same rule as a closed `ctrlsec`).
    let cards_key = format!("{key}>{}", seg("div", &["themegroupcards"], None, 0));
    let cy = y + 1.0 + 48.0 + 7.0;
    if !open {
        p.b.push_clip([x, y, w, h]);
        p.inert = true;
    }
    let cx0 = x + 1.0 + 7.0;
    for (i, card) in cards.iter().enumerate() {
        let (r, c) = (i / cols, i % cols);
        let bx = cx0 + c as f64 * (card_w + 6.0);
        let by = cy + r as f64 * (72.19 + 6.0);
        theme_card(p, &cards_key, i, card, card.slug == current, bx, by, card_w);
    }
    if !open {
        p.inert = false;
        p.b.pop_clip();
    }
    y + h
}

/// One `button.themebtn.preview` with its three preview parts.
#[allow(clippy::too_many_arguments)]
fn theme_card(p: &mut Painter, parent: &str, idx: usize, card: &Card, is_current: bool, x: f64, y: f64, w: f64) {
    let tok = p.t.clone();
    let classes: &[&str] = if is_current { &["themebtn", "preview", "cur", "sel"] } else { &["themebtn", "preview"] };
    let key = format!("{parent}>{}", seg("button", classes, None, idx));
    let vars = theme_vars(&card.slug);
    // `.themebtn.preview{min-height:62px;padding:6px;gap:4px;border-radius:10px}` (`:31`) and the
    // card's height is the grid row's 72.19 (preview 29 + gap 4 + name 2.1em + 14).
    let h = 72.19;
    let border = if is_current { tok.accent.as_str() } else { tok.line_soft.as_str() };
    // `.sel{outline:2px solid var(--accent);outline-offset:1px;background:var(--ctrl-accent-bg)}`
    // and `.cur{border-color:var(--accent);box-shadow:inset 0 0 0 1px rgba(127,214,168,.24)}`.
    // The FILL is `--ctrl-accent-bg` = `color-mix(--accent 18%,--panel)`, which the capture records
    // as `color(srgb 0.6057 0.7923 0.6867 / 0.2005)` — not the page's flat `rgba(68,86,76,.2)`.
    let shadow = if is_current { "rgba(127, 214, 168, 0.24) 0px 0px 0px 1px inset" } else { "" };
    let bg = if is_current { tok.accent_bg.as_str() } else { tok.fill_quiet.as_str() };
    p.boxy([x, y, w, h], &style(bg, "", 1.0, border, 10.0, shadow, tok.fg.as_str(), font("Libre Franklin", 12.0, "800", 0.0)), &key);
    let px = x + 1.0 + 6.0;
    let pw = w - 14.0;
    let py = y + 1.0 + 6.0;
    // `.themepreview{height:29px;border-radius:8px;padding:4px;background:var(--pbg);
    // border:1px solid var(--ctrl-line-soft);display:grid;grid-template-columns:1fr 22px;
    // grid-template-rows:6px 1fr;gap:3px}` (`:34`).
    let pk = format!("{key}>{}", seg("span", &["themepreview"], None, 0));
    let mut pst = style(&vars[0], "", 1.0, tok.line_soft.as_str(), 8.0, "", &vars[2], font("Libre Franklin", 12.0, "400", 0.0));
    pst.display = "grid".into();
    p.boxy([px, py, pw, 29.0], &pst, &pk);
    let cw = pw - 2.0 - 8.0;
    let ch = 29.0 - 2.0 - 8.0;
    // `.tpbar{background:linear-gradient(90deg,var(--paccent),var(--ptoday))}` (`:23`): the
    // `background` SHORTHAND resets `background-color` to transparent, which is exactly what the
    // capture records for the bar (`bg: rgba(0, 0, 0, 0)` + `bgi: linear-gradient(90deg, …)`) — the
    // port used to paint the first stop as a FLAT fill and lose the ramp. FX26o rasters the
    // recorded horizontal gradient, per theme tile, off that tile's own `--accent`/`--today`.
    let bar = [px + 5.0, py + 5.0, cw, 6.0];
    let bar_grad = format!("linear-gradient(90deg, {}, {})", css_color(&vars[3]), css_color(&vars[4]));
    // FX26q: `.themepreview .tpbar{…;opacity:.95}` (`control-theme-actions-lite.css:23`) — the
    // capture records the bar at `op:0.95` (`scenes/controltheme_1920x1080.json`, `span.tpbar[0]`) and
    // `control_style::style()` hardcoded 1.0. The bar paints ONE primitive (a transparent fill is
    // skipped, the border is 0 px), so the engine's per-item alpha — `linear_gradient` folds `op`
    // into both stop alphas — is IDENTICAL to CSS group opacity here: no layer in this item
    // composites over another, so there is nothing for a group layer to do differently.
    let mut bar_st = style("transparent", "", 0.0, tok.line.as_str(), 999.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)).with_image(&bar_grad);
    bar_st.opacity = 0.95;
    p.boxy(bar, &bar_st, &format!("{pk}>{}{}", seg("span", &["tpbar"], None, 0), String::new()));
    let grid_w = cw - 22.0 - 3.0;
    let cell_w = (grid_w - 4.0) / 3.0;
    let cells: Vec<f64> = {
        let third = (grid_w - 4.0) / 3.0;
        let t = (third * 64.0).trunc() / 64.0;
        vec![t, t, grid_w - 4.0 - 2.0 * t]
    };
    let _ = cell_w;
    let tg = format!("{pk}>{}", seg("span", &["tpgrid"], None, 1));
    let mut cx = bar[0];
    for (i, cw_i) in cells.iter().enumerate() {
        let ik = format!("{tg}>{}", seg("i", &[], None, i));
        // `.tpgrid i{border-radius:5px;background:var(--ppanel);border:1px solid rgba(255,255,255,.16)}`
        // and `i:nth-child(2){box-shadow:inset 0 0 0 2px var(--ptoday)}` (`:40-42`). The colour goes
        // through `css_color`: `themeVars` hands back the palette's HEX form, which `parse_shadows`
        // cannot read, and the ring used to paint black.
        let sh = if i == 1 { format!("{} 0px 0px 0px 2px inset", css_color(&vars[4])) } else { String::new() };
        p.boxy([cx, bar[1] + 6.0 + 3.0, *cw_i, ch - 6.0 - 3.0], &style(&vars[1], "", 1.0, "rgba(255, 255, 255, 0.16)", 5.0, &sh, tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)), &ik);
        cx += cw_i + 2.0;
    }
    // `.tpchip{align-self:end;height:10px;border-radius:999px;background:linear-gradient(90deg,
    // var(--psat),var(--psun))}` (`:27`): same shorthand rule — transparent fill, the ramp is the
    // paint, stops are this tile's `--sat`/`--sun` (the capture records 90deg).
    let chip = [bar[0] + grid_w + 3.0, bar[1] + 6.0 + 3.0, 22.0, ch - 6.0 - 3.0];
    let chip_grad = format!("linear-gradient(90deg, {}, {})", css_color(&vars[5]), css_color(&vars[6]));
    p.boxy(chip, &style("transparent", "", 0.0, tok.line.as_str(), 999.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "400", 0.0)).with_image(&chip_grad), &format!("{pk}>{}", seg("span", &["tpchip"], None, 2)));
    // `.themename{font-weight:800;font-size:12px;line-height:1.05;min-height:2.1em}` (`:45`).
    let nk = format!("{key}>{}", seg("span", &["themename"], None, 1));
    let n_lh = lh_explicit(12.0, 1.05);
    let mut nst = style("transparent", "", 0.0, tok.line.as_str(), 0.0, "", tok.fg.as_str(), font("Libre Franklin", 12.0, "800", 0.0));
    nst.display = "-webkit-box".into();
    super::control_disp_util::run_rect(p, [px, py + 29.0 + 2.0, pw, 25.2], &card.label, &nst, &format!("{nk}~t0"));
    let _ = n_lh;
    p.hit([x, y, w, h], &format!("theme:pick:{}", card.slug));
}

/// A `themeVars` colour in the `rgb()`/`rgba()` syntax the scene's shadow and gradient parsers
/// understand. `themeVars` returns the palette's own form — hex in `dashboard/base.css` — and
/// `parse_shadows` looks for the closing `)` of a colour function, so a hex stop silently became
/// `rgb(0, 0, 0)` (the black swatch ring this file used to paint).
fn css_color(v: &str) -> String {
    let h = v.trim();
    let Some(hex) = h.strip_prefix('#').filter(|s| s.len() == 3 || s.len() == 6) else { return h.to_string() };
    let wide: String = if hex.len() == 3 { hex.chars().flat_map(|c| [c, c]).collect() } else { hex.to_string() };
    let n = |i: usize| u8::from_str_radix(&wide[i..i + 2], 16).unwrap_or(0);
    format!("rgb({}, {}, {})", n(0), n(2), n(4))
}

/// A one-stop `background_image` setter. FX26o: the engine now rasters an AXIS-ALIGNED gradient
/// (`render::grad::Axis`) — `linear-gradient(90deg, A, B)` paints left→right exactly as the
/// capture does; a direction it cannot map (45deg, `to top right`) is still recorded unsupported
/// and the flat `background_color` is what lands.
trait WithImage {
    fn with_image(self, image: &str) -> Self;
}
impl WithImage for PaintStyle {
    fn with_image(mut self, image: &str) -> Self {
        if !image.is_empty() {
            self.background_image = image.to_string();
        }
        self
    }
}
