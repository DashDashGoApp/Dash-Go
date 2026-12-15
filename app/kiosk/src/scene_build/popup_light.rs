//! F25-6 — 1.5.26's LIGHT-THEME popup blocks (`html[data-theme="paper"|"softmorning"|"daylight"]`).
//!
//! The popup family resolves its colours from the theme's `:root{}` custom properties (the
//! `popup_event`/`popup_day` `Tokens` seam), and that is enough for every `var(--…)` rule. What it
//! could NOT reach is the handful of blocks 1.5.26 spells as LITERALS per readability theme:
//!
//! * `popups-alerts-maps.css:7-9`   `#scrim`    `rgba(18,28,34,.48)`
//! * `popups-alerts-maps.css:21`    `#pop`      `box-shadow:0 18px 54px rgba(18,28,34,.28)`
//! * `popups-alerts-maps.css:31`    `#pophead`  `box-shadow:0 8px 18px rgba(18,28,34,.10)`
//! * `popups-alerts-maps.css:184-191` `#pop .eventmap|.wxsourcecompare|.wxsourcerow|.wxsummaryrow|
//!   .wxhero|#popbody .hourrow|.wxhourtoggle|#popclose` → `background:var(--panel);
//!   border-color:var(--line)` (the one block that is NOT a literal: the three themes repeat it)
//! * `popups-alerts-maps.css:219-221` `#pop .wxsourcehead` `color:var(--dim)`
//! * `popups-alerts-maps.css:222-224` `#pop .wxsourcedisabled` `opacity:.72`
//! * `popups-alerts-maps.css:347-372` `.msgpopquote|.msgpopbtn|.msgpopbtn.primary|.msgpopbtn.warn|
//!   .msgpindots` — `rgba(20,28,34,.045)`, `rgba(33,118,170,.11)`/`rgba(33,118,170,.30)`,
//!   `rgba(194,118,24,.12)`/`rgba(194,118,24,.36)`
//! * `day-timeline-popup.css:142-159` `.dt-viewtoggle` `rgba(20,28,34,.045)` /
//!   `rgba(20,28,34,.14)`, `.dt-viewbtn.is-active` `rgba(43,114,143,.14)`, `.dt-grid`
//!   `rgba(20,28,34,.035)`, `.dt-line`+`.dt-hours` `rgba(20,28,34,.12)`, `.dt-card-dot` inset
//!   `rgba(20,28,34,.22)`
//!
//! [`Light`] is the one place those literals live. The PREDICATE is not re-declared here: it is
//! [`crate::visual::theme_ink::light_theme`], the same three-slug list `calspan`, `calchip_pay`,
//! `calbirthday` and `weeknum` use, so a fourth readability theme is added in one place.
//!
//! Tier note (D52): the `html.profile-lite` overrides (`day-timeline-popup.css:120-133`) used to sit
//! at HIGHER specificity than the light `.dt-grid`/`.dt-line`/`.dt-hours`/`.dt-card-dot` rules, so
//! on the Lite tier those four kept `var(--bg)`/`var(--line-soft)` and the light literals were
//! unreachable. With one Balanced tier those four literals are LIVE for the first time on a light
//! theme — [`Light::dt_grid`] &c. are what a paper/softmorning/daylight day popup paints.
use crate::visual::styles::StyleTable;
use crate::visual::theme_ink::light_theme;

/// The light-theme popup literals, resolved once per build from the table's theme slug.
#[derive(Clone, Debug)]
pub(crate) struct Light {
    /// [`light_theme`] of the table's RESOLVED slug (`paper`/`softmorning`/`daylight`).
    pub on: bool,
    /// `var(--panel)` — the fill the `:184-191` block paints over the dark literal.
    panel: String,
    /// `var(--line)` — the border the same block paints.
    line: String,
    /// `var(--dim)` — the `.wxsourcehead` label colour the light block restores.
    dim: String,
}

impl Light {
    pub(crate) fn of(t: &StyleTable) -> Light {
        let g = |k: &str, d: &str| t.vars.get(k).cloned().unwrap_or_else(|| d.to_string());
        Light {
            on: light_theme(&t.theme),
            panel: g("--panel", "rgba(255, 255, 255, 0.025)"),
            line: g("--line", "rgb(67, 69, 79)"),
            dim: g("--dim", "rgb(138, 138, 147)"),
        }
    }

    /// `#scrim` — `:7-9`; the dark base is `:3` (`rgba(0,0,0,.7)`).
    pub(crate) fn scrim(&self) -> &'static str {
        if self.on { "rgba(18, 28, 34, 0.48)" } else { "rgba(0, 0, 0, 0.7)" }
    }
    /// `#pop`'s shadow — `:21`; dark base `:18` (`0 16px 60px rgba(0,0,0,.48)`).
    pub(crate) fn pop_shadow(&self) -> &'static str {
        if self.on { "0 18px 54px rgba(18, 28, 34, 0.28)" } else { "0 16px 60px rgba(0, 0, 0, 0.48)" }
    }
    /// `#pophead`'s shadow — `:31`; dark base `:29` (`0 8px 18px rgba(0,0,0,.14)`).
    pub(crate) fn head_shadow(&self) -> &'static str {
        if self.on { "0 8px 18px rgba(18, 28, 34, 0.10)" } else { "0 8px 18px rgba(0, 0, 0, 0.14)" }
    }
    /// `#popclose`'s fill — `:191`: `var(--panel)`; the dark button is `:147` `.055`.
    pub(crate) fn close_bg(&self) -> String {
        if self.on { self.panel.clone() } else { "rgba(255, 255, 255, 0.055)".to_string() }
    }
    /// The `:184-191` block's fill for a child that is dark-filled by its own rule.
    pub(crate) fn child_bg(&self, dark: &str) -> String {
        if self.on { self.panel.clone() } else { dark.to_string() }
    }
    /// The `:184-191` block's border colour for a child that is dark-bordered by its own rule.
    pub(crate) fn child_border(&self, dark: &str) -> String {
        if self.on { self.line.clone() } else { dark.to_string() }
    }
    /// `#pop .wxsourcehead` — `:219-221`.
    pub(crate) fn source_head(&self, dark: &str) -> String {
        if self.on { self.dim.clone() } else { dark.to_string() }
    }

    /// `.dt-viewtoggle` fill + border — `day-timeline-popup.css:142-144` (dark `:27`: `.045` /
    /// `var(--line-soft)`). Lite has no override for either.
    pub(crate) fn dt_toggle_bg(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.045)" } else { "rgba(255, 255, 255, 0.045)" }
    }
    pub(crate) fn dt_toggle_border(&self) -> Option<&'static str> {
        self.on.then_some("rgba(20, 28, 34, 0.14)")
    }
    /// `.dt-viewbtn.is-active` fill — `:145-147` (dark `:40`: `rgba(127,214,168,.16)`).
    pub(crate) fn dt_active_bg(&self) -> &'static str {
        if self.on { "rgba(43, 114, 143, 0.14)" } else { "rgba(127, 214, 168, 0.16)" }
    }
    /// `.dt-grid` fill on the BASE tier — `:148-150` (dark `:68`: `rgba(0,0,0,.14)`).
    pub(crate) fn dt_grid(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.035)" } else { "rgba(0, 0, 0, 0.14)" }
    }
    /// `.dt-line` / `.dt-hours` colour on the BASE tier — `:151-156` (dark `:73,80`).
    pub(crate) fn dt_rule(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.12)" } else { "rgba(255, 255, 255, 0.11)" }
    }
    /// `.dt-hours`' dark base is a different literal from `.dt-line`'s (`:72`: `.055`).
    pub(crate) fn dt_hours_rule(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.12)" } else { "rgba(255, 255, 255, 0.055)" }
    }
    /// `.dt-card-dot`'s inset ring on the BASE tier — `:157-159` (dark `:53`: `.35`).
    pub(crate) fn dt_dot_shadow(&self) -> &'static str {
        if self.on { "inset 0 0 0 1px rgba(20, 28, 34, 0.22)" } else { "inset 0 0 0 1px rgba(255, 255, 255, 0.35)" }
    }

    /// `#pop.messagepop .msgpopquote` / `.msgpopbtn` — `:347-350`.
    pub(crate) fn msg_quote_bg(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.045)" } else { "rgba(255, 255, 255, 0.04)" }
    }
    pub(crate) fn msg_btn_bg(&self) -> &'static str {
        if self.on { "rgba(20, 28, 34, 0.045)" } else { "rgba(255, 255, 255, 0.055)" }
    }
    /// `.msgpopbtn.primary` — `:353-355` (dark `:341`: `rgba(80,190,255,.13/.38)`).
    pub(crate) fn msg_primary(&self) -> (&'static str, &'static str) {
        if self.on { ("rgba(33, 118, 170, 0.11)", "rgba(33, 118, 170, 0.30)") }
        else { ("rgba(80, 190, 255, 0.13)", "rgba(80, 190, 255, 0.38)") }
    }
    /// `.msgpopbtn.warn` — `:356-359` (dark `:342`: `rgba(255,185,87,.12/.45)`).
    pub(crate) fn msg_warn(&self) -> (&'static str, &'static str) {
        if self.on { ("rgba(194, 118, 24, 0.12)", "rgba(194, 118, 24, 0.36)") }
        else { ("rgba(255, 185, 87, 0.12)", "rgba(255, 185, 87, 0.45)") }
    }
}
