//! F22n — the Household Schedules rule editor's paint (`hscEditRule`, `control-household-schedules.js:85-110`).
//!
//! `hscEditRule` calls `root.replaceChildren()` (`:86`), so the editor is the WHOLE
//! `#ctrlschedules` body: `div.hsc-editor{display:grid;gap:14px;padding:14px;border:1px solid
//! var(--line-soft);border-radius:14px;background:rgba(255,255,255,.03)}`
//! (`household-schedules.css:15`). Its children, in the JS's append order:
//! `h3` (16px, the page's `#ctrlschedules .hsc-editor>h3{font-size:16px}`), the `label.hsc-field`
//! Name row, the per-kind `section.hsc-editor-section` (12 px padding, radius 12, grid gap 10), the
//! `section.hsc-adjustment` and `div.hsc-editor-actions` (`repeat(3,minmax(0,1fr))`, gap 8).
//!
//! Every choice button is a `cbtn` (`min-height:46` in a `.hsc-choice-grid`, 40 in the month-day
//! grid); the selected one carries `.on` (`--ctrl-accent-bg`/`-border`, `consistency.css:9-19`).
use crate::data::hsc_edit::Draft;
use crate::scene_build::control_set::OskField;

/// One editor frame: the draft (and its live value), plus the focused `oskInput` when one is open.
pub struct EditorView<'a> {
    pub title: String,
    pub draft: &'a Draft,
    /// `data.holidayLayers` — the installed calendars `hscHolidayLayers` offers (`:69-74`).
    pub layers: &'a [(String, String)],
    /// The live `oskInput` while a field has focus (its typed value + caret).
    pub osk: Option<&'a OskField>,
}
