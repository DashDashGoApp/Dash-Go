//! F25-2 — the Control console SHELL's colours, resolved from the ACTIVE theme.
//!
//! 1.5.26's Control bundle reads the dashboard theme through `--ctrl-*`: `control/tokens.css:22-26`
//! maps `--ctrl-line`/`--ctrl-line-soft`/`--ctrl-fill` straight onto `--line`/`--line-soft`/`--panel`
//! and derives the accents with `color-mix(in srgb,…)`; `control/theme-weather.css:2-10` re-declares
//! the same seven and `:11-51` paints the shell from them (`#ctrlpanel{background:var(--bg)}`,
//! `#ctrl .ctrlsec{background:var(--ctrl-fill)}`, `#ctrl .cbtn{background:var(--ctrl-fill);
//! border-color:var(--ctrl-line-soft)}`). That file is LAST in the control bundle
//! (`app/ui/css/bundle.manifest.json`), so it is the shell's final word.
//!
//! Two consequences the capture gate proves:
//! * the shell's fill is `--ctrl-fill`, NOT the pre-lite `--ctrl-fill-quiet` that
//!   `lite-performance.css:42-50` sets on `.ctrlsec` — theme-weather.css:33-40 re-sets the lite
//!   selector list to `--ctrl-fill` (`fixtures/visual/scenes/control_1920x1080.json` records
//!   `rgba(255, 255, 255, 0.024)` on `details.ctrlsec`, i.e. `--panel`, on the lite profile);
//! * the light themes (`paper`, `softmorning`, `daylight`) get a *different* `--ctrl-*` block
//!   (`theme-weather.css:77-85`): fill/fill-quiet are mixed toward `--bg` and the accent fills are
//!   quieter. Those five overrides are applied here, after `ctrl_tokens`.
use crate::visual::palette::Palette;
use crate::visual::varcolor::{ctrl_tokens, mix, CtrlTokens, Rgba};

/// WCAG 2.1 AA for body text is 4.5:1; the console's lift targets 4.65 — the ratio the owner's
/// approved token (`#7D7D85` on the composited card fill `rgb(16,16,19)`) measures, one 8-bit step
/// above the first triple that merely clears AA (`#7B7B81`, 4.52:1). Using the approved value as
/// the floor is what makes `basic` resolve to exactly `#7D7D85`.
pub const AA_CONTRAST: f64 = 4.65;

/// sRGB channel -> linear light (`WCAG 2.1`, Relative Luminance).
fn lin(c: f32) -> f64 {
    let c = c as f64;
    if c <= 0.03928 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

/// Relative luminance of an OPAQUE composited colour.
fn luminance(c: Rgba) -> f64 { 0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b) }

/// `fg` composited over `bg` (the console paints card fills as low-alpha whites over `--bg`).
fn over(fg: Rgba, bg: Rgba) -> Rgba {
    let a = fg.a as f64;
    Rgba::srgb(
        (fg.r as f64 * a + bg.r as f64 * (1.0 - a)) as f32,
        (fg.g as f64 * a + bg.g as f64 * (1.0 - a)) as f32,
        (fg.b as f64 * a + bg.b as f64 * (1.0 - a)) as f32,
        1.0,
    )
}

/// WCAG contrast ratio between two opaque colours.
pub fn contrast(a: Rgba, b: Rgba) -> f64 {
    let (la, lb) = (luminance(a), luminance(b));
    if la > lb { (la + 0.05) / (lb + 0.05) } else { (lb + 0.05) / (la + 0.05) }
}

/// FX96 item 1 — the console's `--dimmer` lifted until it meets [`AA_CONTRAST`] on the card fill.
///
/// 1.5.26's `#5A5A62` on the composited card fill `rgb(16,16,19)` is **2.78:1**: the 199 captured
/// runs that use `--dimmer` are the console's SMALLEST text (12.0-13 px keys, metadata, helper
/// lines), i.e. the ones AA protects most. The lift keeps the hue (it mixes toward white, which is
/// the only chroma-neutral direction every theme shares) and moves in 1/255 steps until the ratio
/// clears 4.5, so a theme whose dimmer already passes is untouched and no theme gets a dimmer that
/// fails. `basic` lands on `#7D7D85` — exactly the token the owner approved (4.65:1).
pub fn aa_dimmer(dimmer: Rgba, fill: Rgba, bg: Rgba) -> Rgba {
    let card = over(fill, bg);
    let ink = over(dimmer, card);
    if contrast(ink, card) >= AA_CONTRAST {
        return dimmer;
    }
    // Search the 8-BIT ladder (the form `--dimmer` is declared in): the first byte triple that
    // clears the floor is the token, so the lift can never land on a half-byte the CSS could not
    // have written. The direction is the one that BUYS contrast — toward white on a dark card,
    // toward black on a light one (the readability themes' `--dimmer` is a dark ink; `brightday`'s
    // is white on a near-white fill, which no lift can help).
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() / 255.0;
    let target = if luminance(card) > 0.35 { 0.0f32 } else { 1.0f32 };
    let mut best = dimmer;
    for step in 1..=255u32 {
        let t = step as f32 / 255.0;
        let c = Rgba::legacy(
            q(dimmer.r + (target - dimmer.r) * t),
            q(dimmer.g + (target - dimmer.g) * t),
            q(dimmer.b + (target - dimmer.b) * t),
            dimmer.a,
        );
        best = c;
        if contrast(over(c, card), card) >= AA_CONTRAST {
            break;
        }
    }
    best
}

/// The 1.5.26 readability themes that carry their own `--ctrl-*` block
/// (`control/theme-weather.css:77-85`).
const LIGHT: [&str; 3] = ["paper", "softmorning", "daylight"];

/// Every colour the console shell paints, pre-serialised the way WebKit reports it (plain vars are
/// 8-bit, `color-mix()` results are float `color(srgb …)` — `Rgba::css`).
#[derive(Clone, Debug)]
pub(crate) struct ShellTokens {
    /// `--bg` — `#ctrlpanel{background:var(--bg)}` (`theme-weather.css:14`, `:39`).
    pub bg: String,
    /// `--fg` — the panel's text and the head's `h2` (`control-overlay.css:14`).
    pub fg: String,
    /// `--dim` — `#ctrlclose{color:var(--dim)}` (`control-overlay.css:21`) and `#ctrlmsg`
    /// (`control-overlay.css:62`).
    pub dim: String,
    /// The head's `.ctrlsubtitle` colour: `--dim` (`theme-weather.css:18-23` beats
    /// `control-status-maintenance.css:3`'s `--dimmer`), and `color-mix(in srgb,--fg 74%,--bg)`
    /// on the three readability themes (`theme-weather.css:101-111`).
    pub subtitle: String,
    /// `--line` — `#ctrlpanel{border:1px solid var(--line)}` (`control-overlay.css:9`).
    pub line: String,
    /// `--line-soft` — `#ctrlclose` border (`control-overlay.css:20`), the tab rail's border
    /// (`layout.css:144`) and every `.cbtn` / `.ctrlsec` border in the final cascade
    /// (`theme-weather.css:38,45`).
    pub line_soft: String,
    /// `--accent` — the selected tab's underline (`layout.css:162`), `summary:after`'s glyph
    /// (`theme-weather.css:47-51`) and every accent text run in a page body.
    pub accent: String,
    /// `--panel` itself (not `--ctrl-fill`): `#ctrl .oskfield{background:var(--panel)}`
    /// (`consistency.css:59`).
    pub panel: String,
    /// `--dimmer` — the group titles, tile keys and helper text of a page body
    /// (`layout.css:207`, `control-overlay.css:47`).
    pub dimmer: String,
    /// `--ctrl-fill` — the tab rail (`layout.css:146`) and the unselected tab buttons
    /// (`theme-weather.css:44`).
    pub fill: String,
    /// `--ctrl-accent-bg` — the selected tab (`consistency.css:16`, `#ctrl #ctrlmain
    /// [data-ctrlpage].on`).
    pub accent_bg: String,
    /// `--ctrl-accent-border` — the selected tab's border (`consistency.css:17`).
    pub accent_border: String,
    /// `--ctrl-fill-quiet` — `.ctrlstatus-more` (`layout.css:209`), `.actiongroup`
    /// (`layout.css:179`) and, under the lite tier, `.cbtn.actionbtn` + `.ctrlgrid .stat`
    /// (`lite-performance.css:42-50`) — the only rules that out-specify `theme-weather.css:24-45`.
    pub fill_quiet: String,
    /// `.calmanager-badge.twoway` (`calendar-manager-visibility.css:8`):
    /// `color-mix(in srgb,var(--accent) 60%,var(--line-soft))` on
    /// `color-mix(in srgb,var(--accent) 13%,transparent)`.
    pub badge_twoway_border: String,
    pub badge_twoway_bg: String,
    /// A `.cbtn.actionbtn.danger`: `--ctrl-danger-bg` on the three readability themes
    /// (`theme-weather.css:112-119` re-paints them explicitly) and lite's `--ctrl-fill-quiet`
    /// everywhere else, where the `.actionbtn` rule out-specifies `.cbtn.danger`.
    pub danger_btn_bg: String,
    /// `--ctrl-danger-*` — `.danger` / `.requiresconfirm` / `.armed` (`consistency.css:31-38`).
    pub danger_bg: String,
    pub danger_border: String,
    pub danger_fg: String,
    /// `--ctrl-safe-repair-{bg,border}` — `.cbtn.doctor-safe-repair` (`consistency.css:44`,
    /// `tokens.css:34-35`): the amber pair the doctor's repair button carries once its `danger`
    /// classes are swapped for this one.
    pub safe_repair_bg: String,
    pub safe_repair_border: String,
    /// `--ctrl-state-{ok,warn,bad}-{bg,border}` — `.done/.warn/.bad` status paints
    /// (`theme-weather.css:93-96`, `control-status-maintenance.css`).
    pub state_ok_bg: String,
    pub state_ok_border: String,
    pub state_warn_bg: String,
    pub state_warn_border: String,
    pub state_bad_bg: String,
    pub state_bad_border: String,
    /// The full derived set, for the pages that follow this chunk.
    pub ctrl: CtrlTokens,
}

/// Resolve the shell's colours for one theme. `theme` is the slug the dashboard is painting
/// (`DashboardData::theme`); `palette` is the RAW palette for it (`Palette::from_theme`), never the
/// normalised `StyleTable::vars` — see `docs/Dash-Go_2.0.0_Theming.md`.
pub(crate) fn shell_tokens(palette: &Palette, theme: &str) -> ShellTokens {
    let mut ctrl = ctrl_tokens(palette);
    if LIGHT.contains(&theme) {
        // `control/theme-weather.css:80-84` — the light-theme `--ctrl-*` block, verbatim.
        ctrl.fill = mix(palette.panel(), 84.0, palette.bg());
        ctrl.fill_quiet = mix(palette.panel(), 72.0, palette.bg());
        ctrl.accent_bg = mix(palette.accent(), 14.0, palette.panel());
        ctrl.accent_bg_strong = mix(palette.accent(), 23.0, palette.panel());
        ctrl.accent_border = mix(palette.accent(), 72.0, palette.line());
    }
    let s = |c: Rgba| c.css();
    ShellTokens {
        bg: s(palette.bg()),
        fg: s(palette.fg()),
        dim: s(palette.dim()),
        subtitle: s(if LIGHT.contains(&theme) { mix(palette.fg(), 74.0, palette.bg()) } else { palette.dim() }),
        line: s(palette.line()),
        line_soft: s(palette.line_soft()),
        accent: s(palette.accent()),
        fill: s(ctrl.fill),
        accent_bg: s(ctrl.accent_bg),
        accent_border: s(ctrl.accent_border),
        panel: s(palette.panel()),
        // FX96 item 1: the console's dimmer is lifted to AA (4.5:1) on the CARD fill it sits on.
        dimmer: s(aa_dimmer(palette.dimmer(), ctrl.fill, palette.bg())),
        fill_quiet: s(ctrl.fill_quiet),
        badge_twoway_border: s(mix(palette.accent(), 60.0, palette.line_soft())),
        badge_twoway_bg: s(mix(palette.accent(), 13.0, Rgba::legacy(0.0, 0.0, 0.0, 0.0))),
        danger_btn_bg: s(if LIGHT.contains(&theme) { ctrl.danger_bg } else { ctrl.fill_quiet }),
        danger_bg: s(ctrl.danger_bg),
        danger_border: s(ctrl.danger_border),
        danger_fg: s(ctrl.danger_fg),
        safe_repair_bg: s(ctrl.safe_repair_bg),
        safe_repair_border: s(ctrl.safe_repair_border),
        state_ok_bg: s(ctrl.state_ok_bg),
        state_ok_border: s(ctrl.state_ok_border),
        state_warn_bg: s(ctrl.state_warn_bg),
        state_warn_border: s(ctrl.state_warn_border),
        state_bad_bg: s(ctrl.state_bad_bg),
        state_bad_border: s(ctrl.state_bad_border),
        ctrl,
    }
}
