//! F25-1 — the active 1.5.26 theme palette as typed colour values.
//!
//! 1.5.26 themes are one `:root{}` style node of CSS custom properties (`applyTheme`,
//! `app/ui/js/config-runtime.js:25-29`) over a 15-property base (`THEME_BASE`,
//! `app/ui/js/config-theme-meta.js:115-121`, mirrored from the dashboard `:root` block
//! `app/ui/css/dashboard/base.css:27-43`). Every theme carries exactly these 15 properties; a
//! theme that omits one keeps the base value, which is why the base palette is also the
//! per-variable fallback here.
//!
//! The native side already resolves that overlay (`visual::themepaint::effective_palette`) and
//! publishes it as normalised `rgb(...)` strings on `StyleTable::vars`
//! (`visual/styles.rs:119-120`). This module is the typed view: one `Palette` in, named
//! accessors out. It changes no paint path on its own — the retint chunks consume it.

use std::collections::BTreeMap;

use super::styles::StyleTable;
use super::varcolor::{Rgba, parse};

/// The 15 colour custom properties a 1.5.26 theme may override, in `THEME_BASE` order
/// (`app/ui/js/config-theme-meta.js:115-121`).
pub const THEME_VARS: [&str; 15] = [
    "--bg",
    "--panel",
    "--fg",
    "--dim",
    "--dimmer",
    "--line",
    "--line-soft",
    "--today",
    "--sat",
    "--sun",
    "--accent",
    "--pay",
    "--endtime",
    "--altweek",
    "--todaywash",
];

/// The `basic` palette — the dashboard `:root` defaults (`app/ui/css/dashboard/base.css:27-43`,
/// identical to `THEME_BASE`). Used for a var the active theme does not define, which is the
/// same fallback 1.5.26 gets from its own `:root`.
pub const BASIC_VARS: [(&str, &str); 15] = [
    ("--bg", "#0a0a0d"),
    ("--panel", "rgba(255, 255, 255, 0.025)"),
    ("--fg", "#e8e8ea"),
    ("--dim", "#8a8a93"),
    ("--dimmer", "#5a5a62"),
    ("--line", "#43454f"),
    ("--line-soft", "#303239"),
    ("--today", "#d9c074"),
    ("--sat", "#8bb4d4"),
    ("--sun", "#d99a9a"),
    ("--accent", "#8fc4a6"),
    ("--pay", "#cda76a"),
    ("--endtime", "#9a8fb0"),
    ("--altweek", "rgba(255, 255, 255, 0.022)"),
    ("--todaywash", "rgba(217, 192, 116, 0.12)"),
];

/// One theme's resolved colour variables (all 15, base-filled).
#[derive(Clone, Debug)]
pub struct Palette {
    vars: BTreeMap<&'static str, Rgba>,
}

impl Palette {
    /// The bare `basic` palette (`base.css:27-43`).
    pub fn basic() -> Self {
        let mut vars = BTreeMap::new();
        for (name, raw) in BASIC_VARS {
            if let Some(c) = parse(raw) {
                vars.insert(name, c);
            }
        }
        Palette { vars }
    }

    /// A theme from the generated 1.5.26 table (`visual::themes_gen`) over the base palette.
    /// An unknown slug yields `basic` — the same fallback `applyTheme`/`THEME_BASE` give.
    pub fn from_theme(name: &str) -> Self {
        let mut p = Palette::basic();
        if let Some(table) = super::themes_gen::theme(name) {
            for (k, raw) in table {
                if let Some(c) = parse(raw) {
                    p.vars.insert(k, c);
                }
            }
        }
        p
    }

    /// A palette from already-resolved vars (`StyleTable::vars`, `ThemedStyles::palette`):
    /// normalised `rgb()`/`rgba()` strings. Any of the 15 vars the map lacks falls back to the
    /// base palette value, so a palette is always complete.
    pub fn from_vars(vars: &BTreeMap<String, String>) -> Self {
        let mut p = Palette::basic();
        for (k, raw) in vars {
            if let Some(name) = THEME_VARS.iter().find(|n| **n == k.as_str())
                && let Some(c) = parse(raw)
            {
                p.vars.insert(name, c);
            }
        }
        p
    }

    /// The palette of a loaded style table (themed frames carry `table.vars`; the committed
    /// base table carries none, so this degrades to `basic` exactly like the paint fallbacks).
    pub fn from_table(table: &StyleTable) -> Self {
        Palette::from_vars(&table.vars)
    }

    /// Any of the 15 variables, or `None` for a name a theme does not define.
    pub fn var(&self, name: &str) -> Option<Rgba> {
        self.vars.get(name).copied()
    }

    /// The 15 variables in `THEME_VARS` order (name, colour).
    pub fn all(&self) -> Vec<(&'static str, Rgba)> {
        THEME_VARS.iter().filter_map(|n| self.vars.get(n).map(|c| (*n, *c))).collect()
    }

    fn get(&self, name: &'static str) -> Rgba {
        *self.vars.get(name).unwrap_or_else(|| panic!("palette var {name} missing"))
    }
}

/// Typed accessors for the 15 v1.5.26 variables.
macro_rules! accessors {
    ($($method:ident => $var:literal),* $(,)?) => {
        impl Palette {
            $(
                #[doc = concat!("`var(", $var, ")`.")]
                pub fn $method(&self) -> Rgba { self.get($var) }
            )*
        }
    };
}

accessors! {
    bg => "--bg",
    panel => "--panel",
    fg => "--fg",
    dim => "--dim",
    dimmer => "--dimmer",
    line => "--line",
    line_soft => "--line-soft",
    today => "--today",
    sat => "--sat",
    sun => "--sun",
    accent => "--accent",
    pay => "--pay",
    endtime => "--endtime",
    altweek => "--altweek",
    todaywash => "--todaywash",
}
