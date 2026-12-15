//! The Control console's SHELL constants, the built frame and the painter every page shares —
//! split out of `scene_build/control.rs` for the 400-line guard (a verbatim move: every citation
//! lives in `control.rs`). `control.rs` re-exports all of it, so callers still say
//! `control::FILL`, `control::Painter`, `control::ControlBuild`.
use std::sync::Arc;

use crate::render::scene::Item;
use crate::render::{Replay, TextMetrics};
use crate::scene_build::hit::Hit;
use crate::visual::styles::PaintStyle;

use super::keys::seg;
use super::control_hits::PageHits;
use super::control_shell_tokens::ShellTokens;
use super::{Builder, Rect};

pub(crate) const FG: &str = "rgb(232, 232, 234)";
pub(crate) const DIM: &str = "rgb(138, 138, 147)";
pub(crate) const LINE: &str = "rgb(67, 69, 79)";
pub(crate) const BG: &str = "rgb(10, 10, 13)";
pub(crate) const CARD: &str = "rgba(255, 255, 255, 0.045)";
pub(crate) const TILE: &str = "rgba(255, 255, 255, 0.04)";
/// `#ctrl{background:rgba(0,0,0,0.6)}` (`control-overlay.css:5`) — a literal in 1.5.26, no theme var.
pub(crate) const SCRIM: &str = "rgba(0, 0, 0, 0.6)";
/// `#ctrlclose{background:rgba(255,255,255,0.055)}` (`control-overlay.css:20`) — literal in 1.5.26
/// (only its border and colour come from the theme).
pub(crate) const CLOSE_BG: &str = "rgba(255, 255, 255, 0.055)";
/// `#ctrlmsg{background:rgba(0,0,0,0.18);border:1px solid transparent}`
/// (`control-status-maintenance.css:5`) — literal in 1.5.26; the toast's TEXT is `var(--dim)`.
pub(crate) const MSG_BG: &str = "rgba(0, 0, 0, 0.18)";
pub(crate) const PANEL_SHADOW: &str = "rgba(0, 0, 0, 0.52) 0px 18px 55px 0px";

/// One built console: the items, the panel and every box a press can land on.
pub struct ControlBuild {
    pub items: Vec<Arc<Item>>,
    pub panel: Rect,
    pub close: Option<Rect>,
    pub page: Rect,
    /// `scrollHeight` of the page's own scroller.
    pub content_h: f64,
    pub hits: Vec<Hit>,
    pub keys: Vec<String>,
    /// Every card's full frame in PAGE coordinates by hit tag (`sec:<n>`), painted or not:
    /// `control_focus` uses it to bring a just-opened card into the port (`control-navigation.js:105-125`).
    pub cards: Vec<(String, Rect)>,
    /// Every run's first-glyph position (`(owner key, x, y)`) — the capture gate's text seam.
    pub runs: Vec<(String, f64, f64)>,
    /// FX26n: the page's boxes KEPT WHOLE (see [`PageHits`]) — the bank a notch moves.
    pub page_hits: PageHits,
    /// FX96 item 7: the scrollbar thumb's scroll address (`None` when the page fits).
    pub thumb: Option<crate::scene_build::control_scrollthumb::ThumbGeom>,
}

impl ControlBuild {
    /// The page's maximum scroll offset (`scrollHeight - clientHeight`).
    pub fn max_scroll(&self) -> f64 {
        (self.content_h - self.page[3]).max(0.0)
    }
}

/// The painter every Control surface shares: boxes, runs and the hit table under one key list.
pub(crate) struct Painter<'a> {
    /// The ACTIVE theme's shell colours (F25-2): every Control surface paints through these, and
    /// FX43 makes them SHARED — `p.t.clone()` (~124 sites) is a refcount bump, not a copy.
    pub(crate) t: Arc<super::control_shell_tokens::ShellTokens>,
    /// FX43: [`super::control_style::boxed_style`]'s reusable copy of the last box's style.
    pub(crate) scratch: Option<PaintStyle>,
    pub(crate) b: Builder,
    pub(crate) rp: &'a mut Replay,
    pub(crate) keys: Vec<String>,
    pub(crate) hits: Vec<Hit>,
    /// Every card frame the page painted, by hit tag (see [`ControlBuild::cards`]).
    pub(crate) cards: Vec<(String, Rect)>,
    /// The first glyph's position of every text run (`(key, x, y)`), the seam the capture gate
    /// compares against WebKit's own glyph boxes (`scene_dump.js` `g[1],g[2]`).
    pub(crate) runs: Vec<(String, f64, f64)>,
    /// Paint-only (no hit target): a closed card's body is laid out and clipped, never clickable.
    pub(crate) inert: bool,
    /// The SCROLL PORT a page body is painted into. Every page hit is banked whole in `page_hits`
    /// and clipped to this port on its way into `hits` (see [`Painter::hit`]).
    pub(crate) clip: Option<Rect>,
    /// FX26n: the page's whole hit bank — see [`PageHits`].
    pub(crate) page_hits: PageHits,
    /// A MEASURING pass: boxes/runs/hits are computed but nothing is emitted, so a card can be
    /// sized (its `details` box painted first, its body second) without a second layout model.
    pub(crate) dry: bool,
    /// FX16: every `wrap_text` result this BUILD produced, by `(text, face, size, avail)` — the dry
    /// measuring pass, the card's own measure-then-paint and `act_h`+`act` all wrap the SAME
    /// description, so the second and later calls are a hash lookup. Cleared with the painter (one
    /// per build), never across a data change.
    pub(crate) wrap_memo: std::collections::HashMap<[u64; 4], Vec<String>>,
}

/// The `(tag, classes)` of a key's LAST segment: `button.cbtn.on[2]` -> `("button", ["cbtn","on"])`.
/// The `#id` a segment carries is not a class (`section.dashboard-typography#ctrldashboardtypography`).
fn seg_classes(seg: &str) -> (&str, Vec<&str>) {
    let head = seg.split('[').next().unwrap_or(seg);
    let mut it = head.split('.').map(|t| t.split('#').next().unwrap_or(t));
    (it.next().unwrap_or(""), it.filter(|t| !t.is_empty()).collect())
}

fn has(c: &[&str], k: &str) -> bool {
    c.contains(&k)
}

/// A `.cbtn`'s final fill + border, resolved from the SHELL TOKENS by its class list.
///
/// `theme-weather.css:41-46` (`#ctrl .cbtn{background:var(--ctrl-fill);
/// border-color:var(--ctrl-line-soft)}`) is the LAST word in the bundle, so a plain `.cbtn` is
/// `--ctrl-fill` on `--ctrl-line-soft` — `consistency.css:2-8`'s `--ctrl-line` border loses. The
/// rules that DO out-specify it:
/// * `.on` / `.primary` → `--ctrl-accent-bg` on `--ctrl-accent-border` (`consistency.css:9-18`);
/// * `.danger` / `.requiresconfirm` / `.armed` → `--ctrl-danger-bg` on `--ctrl-danger-border`
///   (`consistency.css:31-36`), i.e. a RED mix of `--sun`, never a brown literal;
/// * `.pinbtn` (the PIN pad) stays the plain pair even with `.on` — its 12 keys are all
///   `rgba(255,255,255,.024)` / `rgb(48,50,57)` in `controlpin_1920x1080.json`.
///
/// D52: BALANCED on every device, so the lite pair a `body.ctrl-lite` build carried is gone.
fn cbtn_paint<'a>(t: &'a ShellTokens, key: &str, c: &[&str]) -> (&'a str, &'a str) {
    let (on, danger) = (has(c, "on") || has(c, "primary"), has(c, "danger") || has(c, "requiresconfirm"));
    let bg = if has(c, "pinbtn") {
        t.fill.as_str()
    } else if key.contains(".settingbuttons") {
        // `#ctrluisettings .settingbuttons .cbtn{background:var(--ctrl-fill-quiet)}`
        // (`consistency.css:124-127`, (1,2,0)) beats the plain `.cbtn` rule in BASE too (witness
        // `controlcallayout_1920x1080_base`: `.142`).
        t.fill_quiet.as_str()
    } else if has(c, "doctor-safe-repair") {
        // `#ctrl .cbtn.doctor-safe-repair{background/border-color:var(--ctrl-safe-repair-*)}`
        // (`consistency.css:44`, `tokens.css:34-35`); witnessed by `controlsysdiag_1920x1080_base`.
        t.safe_repair_bg.as_str()
    } else if on {
        // `.on`/`.primary` is `--ctrl-accent-bg` (`consistency.css:9-18`) and beats `.danger` on
        // the same button; a plain `.actionbtn` is the ordinary `#ctrl .cbtn{background:var(--ctrl-fill)}`.
        t.accent_bg.as_str()
    } else if danger {
        t.danger_bg.as_str()
    } else {
        t.fill.as_str()
    };
    let bc = if has(c, "pinbtn") {
        t.line_soft.as_str()
    } else if has(c, "doctor-safe-repair") {
        t.safe_repair_border.as_str()
    } else if on {
        t.accent_border.as_str()
    } else if danger && !has(c, "profileoption") {
        // `.profileoption` re-sets its own `--ctrl-line-soft` border (`consistency.css:111-114`
        // is layout only, so the class keeps the plain ring in the capture).
        t.danger_border.as_str()
    } else {
        t.line_soft.as_str()
    };
    (bg, bc)
}

/// A card body's CONTAINER fill: `--ctrl-fill` on `--ctrl-line-soft`, because
/// `theme-weather.css:24-40` re-sets every `body.ctrl-lite` rule lite-performance.css:33-50 puts
/// ahead of it (`.ctrlsec`, `.actiongroup`, `.ctrlstate`, `.ctrlgrid .stat`, `.doctorcard`,
/// `.terminaltop`, `.settingcard`). `.actiongroup-common` keeps `--ctrl-fill-quiet`
/// (`layout.css:240`) and a bare `.stat` outside a `.ctrlgrid` is not covered by that rule at all.
fn container_paint<'a>(t: &'a ShellTokens, key: &str, tag: &str, c: &[&str]) -> Option<(&'a str, &'a str)> {
    let fill = Some((t.fill.as_str(), t.line_soft.as_str()));
    if tag == "div" && has(c, "ctrlstate") {
        return fill;
    }
    if tag == "div" && has(c, "stat") && key.contains("div.ctrlgrid") {
        return fill;
    }
    if tag == "div" && has(c, "actiongroup") && !has(c, "actiongroup-common") {
        // `layout.css:179` is the last word on the group frame: the QUIET pair. (Lite's twin inside
        // `theme-weather.css:31-40` used to re-set it to `--ctrl-fill`; D52 deleted the tier.)
        return Some((t.fill_quiet.as_str(), t.line_soft.as_str()));
    }
    if tag == "section" && has(c, "dashboard-typography") {
        return fill;
    }
    // `#ctrl .actionhistory{background:var(--ctrl-fill);border-color:var(--ctrl-line-soft)}`
    // (`theme-weather.css:67-74`).
    if tag == "div" && has(c, "actionhistory") {
        return fill;
    }
    if tag == "div" && has(c, "terminaltop") {
        return fill;
    }
    // `#ctrlprofile .profilebadge{border-color:var(--ctrl-accent-border);background:var(--ctrl-accent-bg)}`
    // (`consistency.css:95-99`) — the one non-button that carries the accent pair.
    if tag == "div" && has(c, "profilebadge") {
        return Some((t.accent_bg.as_str(), t.accent_border.as_str()));
    }
    None
}

/// A RUN's ink, resolved off the tokens the shipped rule names.
///
/// * a button's own label and its `.bt` child INHERIT the button's colour
///   (`consistency.css:9-18` `.on`/`.primary` → `--fg`; `:31-37` `.danger`/`.requiresconfirm` →
///   `--ctrl-danger-fg` = `--sun`; `.armed` → `--fg`, `:38`);
/// * `.k`, `.hl`, `.ctrlmini`, `.ctrlstate-detail`, `.calhealthlabel`, `.calhealthstamp` are
///   `--dimmer` (`dashboard/control-status-maintenance.css:21`, `control-theme-actions-lite.css:43`,
///   `consistency.css:147-152` sets `.k` GEOMETRY only — its colour is the page's `--dimmer`);
/// * `.wxhealthdetail` (`theme-weather.css:98`) and `.settingdesc` / `.people-impact`
///   (`people.css:20` names `--muted`, an UNDEFINED token in 1.5.26 — the declaration is
///   invalid at computed-value time, so the run INHERITS the card's `--fg`) are `--fg`;
/// * `.settinglabel` is `--dim` only inside `#ctrluisettings` (`display-profile.css:18`) and
///   inherits `--fg` everywhere else (the People groups);
/// * `.actionbadge.ok/.warn/.bad` carry the tone's own ink
///   (`control-status-maintenance.css:127-129`, three hex literals in 1.5.26).
fn ink_paint(t: &ShellTokens, key: &str) -> Option<String> {
    let (tag, c) = seg_classes(key.rsplit('>').next().unwrap_or(key));
    if tag == "button" || (tag == "span" && c == ["bt"]) {
        let owner = key.split('>').filter(|s| s.starts_with("button.") && s.contains("cbtn")).next_back()?;
        let (_, bc) = seg_classes(owner);
        let danger = (has(&bc, "danger") || has(&bc, "requiresconfirm")) && !has(&bc, "armed");
        let ink = if has(&bc, "on") || has(&bc, "primary") || !danger { &t.fg } else { &t.danger_fg };
        return Some(ink.clone());
    }
    let dimmer = || Some(t.dimmer.clone());
    let fg = || Some(t.fg.clone());
    if tag == "span" && has(&c, "actionbadge") {
        return match c.iter().find(|k| ["ok", "warn", "bad"].contains(k)) {
            Some(&"ok") => Some("rgb(158, 227, 185)".into()),
            Some(&"warn") => Some("rgb(255, 213, 138)".into()),
            Some(&"bad") => Some("rgb(255, 170, 170)".into()),
            _ => None,
        };
    }
    if tag == "div" && has(&c, "wxhealthdetail") {
        return fg();
    }
    if tag == "div" && has(&c, "settinglabel") {
        return if key.contains("#ctrluisettings") { Some(t.dim.clone()) } else { fg() };
    }
    if tag == "div" && (has(&c, "settingdesc") || has(&c, "people-impact")) {
        return fg();
    }
    if tag == "div" && (has(&c, "ctrlstate-detail") || has(&c, "ctrlmini") || has(&c, "k") || has(&c, "calhealthlabel") || has(&c, "calhealthstamp")) {
        return dimmer();
    }
    if tag == "span" && has(&c, "hl") {
        return dimmer();
    }
    None
}

impl<'a> Painter<'a> {
    /// FX83: the VIEWPORT WIDTH the build is laying out against — the only input the console's
    /// `@media` grid tiers have (`scene_build::control_tier`).
    pub(crate) fn vw(&self) -> f64 {
        self.b.vp[2] as f64
    }

    pub(crate) fn boxy(&mut self, r: Rect, st: &PaintStyle, key: &str) {
        if self.dry {
            return;
        }
        let (tag, cls) = seg_classes(key.rsplit('>').next().unwrap_or(key));
        // A `::after` is a pseudo-element with its own rule (`#ctrl .ctrltabs .cbtn.on:after`
        // paints `--accent`, `layout.css:162`) — never the element's own fill/border.
        let pseudo = key.contains("::");
        // FX26n: an `.on` button's ring. 1.5.26 declares an `outline` (`#ctrlvisualstyle
        // .visualchoice.on{outline:2px solid var(--accent);outline-offset:1px}`, `control-visual-style.css:9`,
        // and `dashboard-typography.css`'s `.on`), and WebKit paints an outline OUTSIDE the border box
        // where the capture's `sh` records nothing — the page builders approximated it as a shadow ring,
        // which the paint gate read as "a shadow the reference does not have" (FX26n's sh-extra row).
        // The shell gives a `.cbtn` no shadow, so the port paints none.
        // FX43: an `.on` button's ring is the only shadow override the shell has.
        let clear_shadow = tag == "button" && has(&cls, "cbtn") && has(&cls, "on");
        let resolved = if pseudo {
            None
        } else if tag == "button" && has(&cls, "cbtn") {
            Some(cbtn_paint(&self.t, key, &cls))
        } else {
            container_paint(&self.t, key, tag, &cls)
        };
        // FX43: no copy at all unless one of those two overrides fires, and then the painter's
        // scratch style (buffers reused in place) carries it — see `control_style::boxed_style`.
        let st = super::control_style::boxed_style(&mut self.scratch, st, resolved, clear_shadow);
        self.b.push_box(r, st, key);
        self.keys.push(key.to_string());
    }

    /// One text run on a LINE-BOX rect (`[x, line_top, w, line_h]`).
    ///
    /// FX26e: the measure goes through [`Replay::measure_cached`] — the deterministic memo keyed
    /// exactly `(text, family stack, weight, px, letter-spacing)`, the four axes a run can vary on
    /// — never the per-call `measure`. FX47 (P12): ONE measure per run; the metrics travel on to
    /// [`run_measured`](Self::run_measured), so `centred` -> `run` -> `push_text` no longer asks
    /// the cache the same question three times.
    pub(crate) fn run(&mut self, r: Rect, text: &str, st: &PaintStyle, key: &str) {
        if self.dry {
            return;
        }
        let m = self.rp.measure_cached(text, &st.font.family, st.font.weight_num(), st.font.size as f32, st.font.letter_spacing as f32);
        self.run_measured(r, text, st, key, &m);
    }

    /// The same run, ALREADY measured (FX47/P12): `centred` places a run from its metrics and hands
    /// them on here instead of letting `run` and `push_text` re-measure the identical
    /// `(text, family, weight, px, letter-spacing)`. Byte-identical — this IS the metrics the
    /// measurement cache would have handed back.
    pub(crate) fn run_measured(&mut self, r: Rect, text: &str, st: &PaintStyle, key: &str, m: &TextMetrics) {
        if self.dry {
            return;
        }
        let gh = (m.ascent + m.descent) as f64;
        // FX26k: the ink is resolved off the tokens the rule names, not the page's literal; FX43:
        // the style is only copied when that ink differs (see `control_style::inked_style`).
        let ink = ink_paint(&self.t, key);
        let st = super::control_style::inked_style(&mut self.scratch, st, ink.as_deref());
        self.runs.push((key.to_string(), r[0], r[1] + (r[3] - gh) / 2.0));
        self.b.push_text_measured(r, text, st, self.rp, m, key);
        self.keys.push(key.to_string());
    }

    /// Centred single-line run (`justify-content:center` / `text-align:center`). A measuring pass
    /// emits nothing, so the width this needs is never read: return before shaping.
    pub(crate) fn centred(&mut self, x: f64, w: f64, top: f64, text: &str, st: &PaintStyle, key: &str, line_h: f64) {
        if self.dry {
            return;
        }
        let m = self.rp.measure_cached(text, &st.font.family, st.font.weight_num(), st.font.size as f32, st.font.letter_spacing as f32);
        let tw = m.caret.last().copied().unwrap_or(0.0) as f64;
        self.run_measured([x + (w - tw) / 2.0, top, tw.max(1.0), line_h], text, st, key, &m);
    }

    /// FX26n — one tappable page box. The rect is banked WHOLE in [`PageHits::full`] and the CLIPPED
    /// view goes into `hits`, so `repage` can re-derive the visible set after a notch. Clipping is
    /// WebKit's `overflow:auto` port: a box scrolled entirely out of it has no hit box (a card header
    /// under the tab rail would otherwise swallow the tab press — hit order = paint order), and a box
    /// that only pokes past it is cut at the port edge.
    pub(crate) fn hit(&mut self, r: Rect, tag: &str) {
        if self.dry || self.inert {
            return;
        }
        let Some(c) = self.clip else {
            self.hits.push(Hit::new(r, tag.to_string()));
            return;
        };
        // FX37: `at.end` is the last PUSHED page hit + 1, so read it off `hits` AFTER the clip —
        // counting a box the port dropped overran `repage`'s tail slice into the `#osk` panel's box.
        if self.page_hits.full.is_empty() {
            self.page_hits.at = self.hits.len()..self.hits.len();
        }
        self.page_hits.full.push(Hit::new(r, tag.to_string()));
        let (x0, y0) = (r[0].max(c[0]), r[1].max(c[1]));
        let (x1, y1) = ((r[0] + r[2]).min(c[0] + c[2]), (r[1] + r[3]).min(c[1] + c[3]));
        if x1 > x0 && y1 > y0 {
            self.hits.push(Hit::new([x0, y0, x1 - x0, y1 - y0], tag.to_string()));
        }
        self.page_hits.at.end = self.hits.len();
    }
}

/// FX26a — the PRESSED ink: `--ctrl-accent-bg-strong` / `--ctrl-accent-border`, the pair 1.5.26
/// paints on `:active` / `.tapdown` (`control/consistency.css:20-30`), resolved for `theme` from the
/// same shell tokens every Control surface paints with (never a literal).
pub(crate) struct PressInk {
    pub fill: [f32; 4],
    pub border: [f32; 4],
    /// The RESTING fills a pressable control can carry: `--ctrl-fill` (a plain `.cbtn`, an
    /// unselected tab), `--ctrl-fill-quiet` (lite's `.actionbtn`), `--ctrl-accent-bg` (`.on`,
    /// `.primary`, the selected tab — `consistency.css:9-19`) and `--ctrl-danger-bg`
    /// (`consistency.css:31-36`). `--ctrl-warn-bg` is absent ON PURPOSE: `.cbtn.warning:active`
    /// (`:42`, four class-level selectors) out-specifies the pressed block, so a warning button
    /// keeps its warn fill while pressed.
    pub button_fills: [[f32; 4]; 4],
}

pub(crate) fn press_ink(theme: &str) -> PressInk {
    let shell = super::control_shell_tokens::shell_tokens(&crate::visual::palette::Palette::from_theme(theme), theme);
    // The painter's colour convention is `parse_color`'s: rgb in 0..255, alpha in 0..1 (`BoxItem.bg`).
    let p = |c: crate::visual::varcolor::Rgba| [c.r * 255.0, c.g * 255.0, c.b * 255.0, c.a];
    PressInk {
        fill: p(shell.ctrl.accent_bg_strong),
        border: p(shell.ctrl.accent_border),
        button_fills: [
            super::parse_color(&shell.fill),
            super::parse_color(&shell.fill_quiet),
            super::parse_color(&shell.accent_bg),
            super::parse_color(&shell.danger_bg),
        ],
    }
}

/// The `(html, body)` owner-key roots: the BASE pair, one definition for the console key, the
/// calendar popup and the people-PIN keypad. D52: no tier reaches this.
pub(crate) fn roots() -> (&'static str, &'static str) {
    crate::tier::roots(false)
}

/// The root owner key: `#ctrl` is body's 7th `div` (`div.osk-host.show#ctrl[6]`).
///
/// `openCtrl` writes `html.profile-lite` / `body.ctrl-lite` on the lite tier only
/// (`control-lifecycle.js:43`); the console is BALANCED on every device, so the roots are the base
/// ones — one pair, no argument.
pub(crate) fn root_key() -> String {
    let (html, body) = roots();
    format!("{html}>{body}>{}", seg("div", &["osk-host", "show"], Some("ctrl"), 6))
}
