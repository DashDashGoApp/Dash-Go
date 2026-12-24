//! F22d — the Display page's **Visual style** card body (`#ctrlvisualstyle`), 1:1 with
//! `control-visual-style.js` + `dashboard/control-visual-style.css`.
//!
//! The body is three children in one `flex-direction:column;gap:10px` stack
//! (`control-visual-style.css:2`): the `ctrlStateCard("info", …)` explainer (`:10`) and two
//! `actionGroup`s of choice buttons (`:12-46`), each finished with `ctrlApplyBalancedGridCount`
//! (`control-ui.js:172-178`) so the icon grid is a 3+2 of `repeat(6,minmax(0,1fr))` with items 4/5
//! at columns 2/4 (`layout.css:249-252`) and the décor grid a plain 3-up (`:247`). A choice is
//! `cbtn(label,"visualchoice"+(current?" on":""))` (`:1-6`) holding a `.visualiconpreview` swatch
//! (icons only), a `.visualchoice-title` and a `.visualchoice-sub`; both grids use the card's LOCAL
//! 8 px gap, not the shared 12 (`control-visual-style.css:3`).

/// `WEATHER_ICON_STYLES` in `control-visual-style.js:14` order (`settings-runtime.js:43-49`).
pub(crate) const ICONS: [(&str, &str, &str); 5] = [
    ("soft", "Soft", "Current softened dashboard SVGs."),
    ("bold", "Bold", "Thicker shapes for distance."),
    ("outline", "Outline", "Line-art weather symbols."),
    ("contrast", "High contrast", "Brighter sun/cloud/rain colors."),
    ("playful", "Playful", "Rounder, more colorful icons."),
];
/// `SEASONAL_DECOR_MODES` in `control-visual-style.js:36` order (`settings-runtime.js:50-54`).
pub(crate) const DECOR: [(&str, &str, &str); 3] = [
    ("off", "Off", "No holiday decoration layer."),
    ("subtle", "Subtle", "About every fourth eligible day: empty days and event days with enough clear space."),
    ("standard", "Standard", "About every other eligible day: empty days and event days with enough clear space."),
];
