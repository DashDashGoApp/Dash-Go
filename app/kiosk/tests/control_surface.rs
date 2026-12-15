#![cfg(dashgo_scenes)] // WebKit parity test: needs fixtures/visual/scenes (not published; see build.rs)
//! F22b — the Dashboard Control console gated against the WebKit capture.
//!
//! WITNESS (`fixtures/visual/scenes/control*_<WxH>.json`): the REAL 1.5.26 console in pinned
//! WebKitGTK 2.52.6, opened through the app's own `openCtrl` (`control-lifecycle.js:29`) with the
//! lazy control bundle loaded by `ensureControlBundle` (`control-lazy-loader.js`), and
//! `/api/{status,lock/status,doctor/status}` answered from the synthetic payload
//! (`fixtures/visual/payload/control*.json`). Eleven states — six are Display cards, each captured
//! with ONE `data-lazy` body built by the app's own toggle (sections 1-3 from F22d, 4-6 from F22e):
//!   * `control`         — unlocked Overview @1920x1080 + @1024x600
//!   * `controlpin`      — the PIN pad (`#ctrlpanel.pinlocked`) @1920x1080
//!   * `controldisplay`  — the Display tab, its six `data-lazy` cards still COLLAPSED @1920x1080
//!   * `controlhealth`   — Overview with the Health-check card OPENED @1920x1080
//!   * `controldisplayw` — Display, the Weather & alerts card OPENED @1920x1080
//!   * `controldisplaym` — Display, the Event maps & cache card OPENED @1920x1080
//!   * `controldisplays` — Display, the Screen controls & sleep schedule card OPENED @1920x1080
//!
//! Bars: box edges <= 1 px, first-glyph placement <= 1.5 px — the same bars the launcher/app-shell
//! gates use. Every box and run under `#ctrl` is compared BY OWNER KEY (the display list's stable
//! identity), so a painted item nobody else paints shows up as a missing row, not a silent pass.
//!
//! KNOWN_OPEN rows (documented deltas, each with its cause) are listed in `KNOWN_OPEN`; anything
//! else that misses fails the gate. FX26d adds a second, narrower kind of exemption —
//! `CLOSED_BODY_LAYOUT_ONLY`, the rows the capture carries for a CLOSED card's body, which the port
//! deliberately does not paint; `a_closed_body_is_layout_only` proves each of those rows is still
//! witnessed, names a card the capture paints at the closed 102 px height, and is empty in the port.
//! Non-vacuity: the number of matched boxes/runs per unit is
//! asserted against a floor, and two mutations must fail (a 3 px panel nudge, a 3 px run nudge).
//!
//! FX26h — THE PAINT HALF. Until FX26h every comparison above projected the capture down to
//! `(owner, rect)` / `(owner, first glyph)` and threw the PAINT away, which is exactly why the
//! panel's lite-tier gradient+shadow (FX26 audit row 1) and the sys-console fill (row 5) shipped
//! green. `every_console_box_paints_what_the_capture_records` now compares, per already-compared
//! box, `bg`, `bgi` (background-image), `sh` (box-shadow), `bw`/`bs`/`bc` (border ring) and `rad`,
//! plus each run's ink colour `c`, against the values the capture recorded — within a tolerance
//! derived from the captures themselves (see `PAINT_RGB` / `PAINT_ALPHA` / `PAINT_PX`). A row that
//! misses must be named in [`PAINT_KNOWN_OPEN`] WITH the number of capture rows it excuses, so a
//! documented delta can never drift into a silent one; `a_paint_known_open_row_is_not_stale`
//! re-derives every count and `the_paint_gate_is_not_vacuous_three_mutations_must_fail` proves the
//! three FX26h mutations (a shadow under lite, a flattened gradient, a 1->2 px border) all bite.
use dashgo_kiosk::kiosk::apps::control::Tab;
use serde_json::Value;

#[path = "control_unit/mod.rs"]
mod control_unit;
use control_unit::{build_unit, build_unit_pinned, built_boxes, replay, Unit, UNITS};


/// Deliberate, documented deltas: `(scene, viewport, owner_suffix, cause)`. The suffix matches every
/// owner key that ENDS with it, so one row can carry a whole subtree.
const KNOWN_OPEN: [(&str, &str, &str, &str); 55] = [
    (
        "*", "*", "div.dots[1]~t0",
        "the PIN pad's `—` sits on `.dots{font-size:30px;letter-spacing:8px;min-height:42px}` \
         (`control-overlay.css:109`): the box, the 4-key grid and every other run match, but the \
         em dash's glyph box lands 1.97 px above the face's ascent+descent centring — a DM Mono \
         glyph metric at 30 px, not placement (the same face at 16 px is exact in the status tiles).",
    ),
    (
        "controldisplayw", "1920x1080", "displaygroup.grid-1-feature[0]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "the action-group head is a flex row (`layout.css:184`): the detail starts after the title's \
         max-content box plus the 12 px gap, and native's shaped measure of the 25-char UPPERCASE+ \
         .075em title ('BACKGROUND ALERT MONITORING') is 1.4 % narrower than WebKit's hinted pen, so \
         the first glyph lands 3.87 px left while the head's box, the title run and every wrap agree.",
    ),
    (
        "controldisplayw", "1920x1080", "displaygroup.grid-1-feature[3]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "same head rule on the longest title ('CUSTOM ENDPOINT SECURITY'): the reference's max-content \
         box is 193.8 px and native's measure 143.8, so the detail's first glyph lands 50.14 px left. \
         The group box (138 px = 2 detail lines), the title run and the second line all match — a \
         measure-seam delta on a long tracked-uppercase run, not placement.",
    ),
    (
        "controldisplaym", "1920x1080", "mapmaintgroup[2]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "`Cache actions stay explicit and destructive clears still require confirmation.` starts 1.59 px \
         left of the reference after the 'MAINTENANCE' title box — the same `.075em` tracked-uppercase \
         measure delta as the weather card's two rows, below the 1.5 px text bar's rounding.",
    ),
    (
        "controldisplaym", "1920x1080", "mapcachedetails[0]>summary[0]~t0",
        "`details.mapcachedetails>summary` is a flex box (`display-profile.css:49`): its glyph sits 6.5 px \
         below the frame in the reference while native paints the CSS chain, a 1.70 px delta on a \
         16px/800 run (the frame's own height, 42, and the body's measured offsets match).",
    ),
    (
        "controldisplayw", "1024x600", "displaygroup.grid-1-feature[0]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "the 1920x1080 row above, on the compact tier: the same flex head (`layout.css:184`) and the \
         same 25-char UPPERCASE+.075em title ('BACKGROUND ALERT MONITORING'), and the same 3.87 px \
         first-glyph delta — native's shaped measure is 1.4 % narrower than WebKit's hinted pen while \
         the head's box, the title run and every wrap agree.",
    ),
    (
        "controldisplayw", "1024x600", "displaygroup.grid-1-feature[3]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "same head rule and the same longest title ('CUSTOM ENDPOINT SECURITY') as the 1920x1080 row, \
         whose gap is 50.14 px: at 1024x600 the narrower head wraps the title, so the detail starts \
         after the WIDEST title line and the measure seam reads 111.72 px. Every box in the unit \
         matches (21/21, worst 0.92 px), the group box is the same 138 px of two detail lines, and the \
         title/line runs themselves match — a tracked-uppercase measure seam, not placement.",
    ),
    (
        "controlsetsec", "1024x600", "div.ctrlrow.compact[2]>button",
        "the 1920x1080 intrinsic-label row above: the three `.compact` buttons size to their intrinsic \
         advance (`Change PIN` / `Remove PIN` / `Lock now`) and native's shaped 15px/800 measure is a \
         few px narrow, so the second and third land 3.09 and 6.92 px off while the row's height and \
         every label glyph agree.",
    ),
    (
        "controldisplaym", "1024x600", "mapmaintgroup[2]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "the same flex-head measure seam as the `controldisplayw` rows (`layout.css:184`): the\
         Maintenance group's detail starts after the title's max-content box and native's shaped\
         14px/850 measure of 'MAINTENANCE' is a hair narrow, so the first glyph lands 1.59 px left.\
         The group box, the title run and the wrap agree.",
    ),
    (
        "controldisplaym", "1024x600", "details.mapcachedetails[0]>summary[0]~t0",
        "the `details.mapcachedetails>summary` flex-box quirk the 1920x1080 `controldisplaym` row\
         records (its glyph sits below the frame in the reference while native paints the CSS chain);\
         on the compact tier the same seam reads 1.70 px.",
    ),
    (
        "controlsettodo", "1024x600", "details.ctrlsec.ctrlsec-todo[2]",
        "the To Do card's FRAME is 5 px shorter than the reference (1197 against 1202) and, from the \
         Event-map group down, the runs ride that offset: the two `todo-map-card` setting labels \
         4.38 px, their `.on` buttons 5.00, and the LISTS MANAGEMENT group's title 4.98 / detail \
         4.88 / `.bt` 5.70 / `.bd` 4.88 — one group above the map group is 5 px taller in the \
         reference. Two further rows are the shaping seam, not the offset: the map head's detail \
         54.74 px (the same shrink-branch max-content split `ctrl-todo-map[5]` records at 1920) and \
         the Microsoft account row's `.bd` 17.88 px (its 164-char detail in a 190.5 px track). The \
         compact tier's four 190.5 px tracks, the two-row map group's boxes and the card's TOP are \
         exact, and the card is the last on the page, so nothing below it moves. FX90 measured the \
         card's own 1024 layout as the remaining work; it is a card-local re-layout, not a constant.",
    ),
    (
        "*", "*", "div.doctorstamp[1]~t0",
        "the right-aligned mono stamp: its run width measures 122.4 px for 17 chars at 12 px DM Mono \
         against WebKit's 119, so the first glyph lands 3.4 px left while the run's RIGHT edge (1544 = \
         the card's content edge) matches. Mono advance rounding, not placement.",
    ),
    (
        "controlhealth", "1920x1080", "div.doctorstate.small[1]~t0",
        "`.doctorstate.small` is 18px/1.12 (`layout.css:126`) and its glyph run measures 1.91 px below \
         WebKit's — the 20 px line box and the box's 521 top agree, so this is the face's ascent+descent \
         for 'Last health check' vs WebKit's glyph box (text bar is 1.5).",
    ),
    (
        "controlhealth", "1920x1080", "div.actiongroup-detail[1]~t0",
        "the head is a flex row (`layout.css:184-187`): the 13px detail starts after the title's \
         max-content box (144.375 px = the UPPERCASE label's width + .075em tracking) with a 12 px gap. \
         Native measures the transformed label, landing 2.48 px right of the reference's first glyph.",
    ),
    (
        "controlhealth", "1920x1080", "span.bd[1]~t0",
        "`.cbtn.actionbtn` is a column flex (`control-status-maintenance.css:15`): the reference puts the \
         13px/1.3 `.bd` glyph 41 px below the button's top while the CSS chain is 12 (padding) + 18.4 \
         (`.bt`'s 1.15 line box) + 4 (`margin-top`) = 34.4; the button box [461,712,420,76] matches \
         exactly, so this is the flex item's leading, not the button geometry.",
    ),
    // ---- F22d: the three Display bodies this chunk builds ----
    (
        "controltheme", "1920x1080", "div.ctrlrow.themeactions[2]>button.cbtn",
        "the three theme-action buttons size to their INTRINSIC text (`.themeactions{width:100%;gap:8px}` \
         with no flex-grow, `control-theme-actions-lite.css:30-31`) and the reference's labels run \
         6.30 / 21.68 / 45.89 px wider than Libre Franklin 16px shapes them here; the run widths are \
         gated as text (<=1.5 px is what is left of the same cause) and nothing else is placed off \
         this row.",
    ),
    (
        "controldisp", "1920x1080", "dashboard-typography-option.missing-font[1]",
        "`Rounded ↓` (`control-dashboard-typography.js:21-22`) is centred on its advance; the U+2193 \
         arrow comes from the fallback face, so the centred start lands 1.53 px off while the button \
         box matches.",
    ),
    // ---- F22f: the System page ----
    (
        "controlsysdiag", "1920x1080", "div.actiongroup-detail[1]~t0",
        "the `DIAGNOSTICS BUNDLE` head is a flex row (`layout.css:184`): the 13 px detail starts \
         after the title's max-content box, and WebKit's hinted pen for the 18-char tracked-uppercase \
         title (`14px/850/.075em`) measures 185.56 px against the port's 198.28 shaped x 0.948, so \
         the detail's first glyph lands 12.72 px right. The group box, its two-column grid and all \
         six of its button runs match; the repair group's head (the same rule) matches at 0.3 px.",
    ),
    // ---- F22j: the Settings page (OT6: the Performance-profile card's rows went with the card) ----
    (
        "controlsettodo", "1024x600", "details.ctrlsec.ctrlsec-todo[2]",
        "OT6 — the compact tier's Lists card is 5 px SHORTER than its witness (1202 vs 1197): every\
         interior row (the state card, both dashboard-dock groups, the map, the lists grid) matches\
         to the pixel, so the difference is the card body's own trailing space at this width, which\
         no row below it reads.",
    ),
    (
        "controldisp", "1920x1080", "grid-3-provider[0]>div.actiongroup-grid[1]>button",
        "OT6 — the three provider buttons are 70 px tall in the witness and 71 px here: their `.bd`\
         wraps to the same three lines, and the 1 px is the shaped 13px/400 pen's last-line leading\
         rounding (the block's own top sits 1 px high to keep the bottom edge). The row's grid, its\
         tracks and both label inks match.",
    ),
    (
        "controlsetsec", "*", "locktiming[3]>div.actiongroup-head[0]>div.actiongroup-detail[1]~t0",
        "FX90 — the lock-timing group's GEOMETRY is exact at both tiers (frame 247/403, both cluster\
         labels and every option button); what is left is the flex head's measure seam the Display\
         cards record: the detail starts after the title's max-content box, and native's shaped\
         measure of the 11-char `14px/850/.075em` title is 113.5 px against WebKit's hinted 110.7\
         (the 0.948 correction over-corrects here), so the first glyph lands 8.65 px left. The title\
         run itself, the head's 17 px height and every wrap agree.",
    ),
    (
        "controlsetsec", "1920x1080", "div.ctrlrow.compact[2]>button",
        "the three `.compact` buttons size to their INTRINSIC label advance (`Change PIN` 112.46875,\
         `Remove PIN` 115.4375, `Lock now` 94.15625 in the reference); native's shaped measure of\
         15px/800 Libre Franklin is 3.5-9.8 px narrower, so each button's RIGHT edge is short and the\
         third one starts 9.84 px early. The row's height (48), y and the labels' first glyph match.",
    ),
    (
        "*", "*", "#ctrlactions[0]",
        "a CLOSED `details.ctrlsec` body is still laid out by WebKit and its grid comes back \
         degenerate: the Quick-actions grid's second row lands at y=1042 INSIDE the first row's 86 px \
         box (columns 5 px off the 184 px tracks) and the `.actiongroup` reports 194 px instead of the \
         CSS 104. Since FX26d the port paints no closed body at all (`CLOSED_BODY_LAYOUT_ONLY`), so \
         these rows are capture-only — the same group matches inside an OPEN card, which is what \
         gates the grid itself.",
    ),
    // ---- F22g-b: the Calendars layout card ----
    (
        "controlcallayout", "1920x1080", "startdaybuttons[3]>button.cbtn",
        "the three start-day buttons are 44 px `cbtn` choices whose 15px/800 labels are CENTRED in a \
         `repeat(3,minmax(0,1fr))` grid: WebKit's hinted pen shapes 'Start Saturday' 8.9 px wider \
         than `Replay::measure`, so the centring lands 1.56 / 2.02 / 2.73 px left while every box \
         and the row's own geometry agree.",
    ),
    (
        "controlcalsched", "1920x1080", "span.hsc-rule-state",
        "`span.hsc-rule-state` is an 11px/800 pill right-aligned in the rule head: its text advance \
         (`Active` 7.97 px, `Paused` 2.22 px) differs from WebKit's hinted pen, so the ink starts \
         that much left while the pill's own box and every other run in the card agree.",
    ),
    // ---- F22g-e: the Calendar source health card ----
    (
        "controlcalhealth", "1920x1080", "div.ctrlrow.compact.calhealthactions[2]>button.cbtn",
        "the three action buttons size to their INTRINSIC 15px/800 labels and the hinted pen runs \
         1.02 / 2.32 px wider than `Replay::measure` shapes them, so each box and the ink after it \
         sit that much left; the row's height, gap and the first button agree.",
    ),
    (
        "controlcalhealth", "1920x1080", ">th[0]",
        "the table is `width:100%` auto layout: every column gets its hinted max-content and the \
         remaining 1190 px is distributed in proportion (the algorithm the painter implements). My \
         quantized max-contents differ ~1.5 % per column from WebKit's, so column 0 is 3.12 px \
         narrow; the table box, both row heights and all four `CALENDAR` cells agree.",
    ),
    (
        "controlcalhealth", "1920x1080", ">td[0]",
        "same column-0 max-content seam as the header cell (3.12 px), reported for the data cells.",
    ),
    (
        "controlcalhealth", "1920x1080", ">th[1]",
        "column 1 (the widest, its max-content set by the ISSUES line) is 3.84 px narrow: the \
         proportional auto-layout ratio my quantized measure produces (2.556) against the capture's \
         (2.536). The header text, the badge and the issue lines' first glyphs agree.",
    ),
    (
        "controlcalhealth", "1920x1080", ">td[1]",
        "same column-1 seam as the header cell (3.84 px), reported for the data cells.",
    ),
    (
        "controlcalhealth", "1920x1080", ">th[2]",
        "column 2 (`EVENTS`) is 3.84 px narrow for the same proportional-measure reason; its own \
         header run and the `24` / `12` cells agree.",
    ),
    (
        "controlcalhealth", "1920x1080", ">td[2]",
        "same column-2 seam as the header cell (3.84 px), reported for the data cells.",
    ),
    (
        "controlcalhealth", "1920x1080", ">th[3]",
        "column 3 (`SOURCE`) is 3.37 px narrow for the same proportional-measure reason.",
    ),
    (
        "controlcalhealth", "1920x1080", ">td[3]",
        "same column-3 seam as the header cell (3.37 px), reported for the data cells.",
    ),
    (
        "controlcalhealth", "1920x1080", "span.calbadge",
        "`span.calbadge` is a padding-9 pill around a 12px/800 label; the hinted advance runs 3.33 px \
         wider than the shaped one, so the pill's right edge and its label sit that much left.",
    ),
    // ---- F22j-b: the People card's row action pills ----
    (
        "controlsetpeople", "1920x1080", "people-row-actions[4]>button",
        "the five `.people-row-actions` pills size to their INTRINSIC labels (`pill_w`; `.cbtn` has \
         no flex-grow): the reference's hinted 15px/800 pen draws `Change inbox PIN` / `Remove \
         inbox PIN` / `Archive` wider than `Replay::measure` shapes them, so each label after the \
         first starts 2.97 / 6.52 / 10.30 / 13.67 px left of the reference; the first pill and the \
         row's own box agree.",
    ),
    (
        "controlsetpeople", "1920x1080", "people-row-actions[3]>button",
        "the archived row's three pills carry the same intrinsic-width seam (`Rename` 2.91, \
         `Restore` 2.97, `Remove` 5.95 px) — the row is 170 px and every box matches.",
    ),
    // ---- F22o: the Household Schedules rule editor (`controlhscnew`) ----
    (
        "controlhscnew", "1920x1080", "hsc-adjustment[1]>div.hsc-choice-grid[0]>button.cbtn[",
        "the adjustment mode choices are centred 13px/400 labels in a `repeat(3,minmax(0,1fr))`
         grid (`household-schedules.css:24-25`): the witness's hinted pen shapes `Previous business
         day` / `Next business day` 4.4 / 3.6 px wider than `Replay::measure` does, so the CENTRED
         ink lands 2.21 / 1.81 px left; every box, the run's y and the selected button's label agree.",
    ),
    // ---- F22o: the Lists card (`controlsettodo`) ----
    (
        "controlsettodo", "1920x1080", "ctrl-todo-lists[6]>div.actiongroup-head[0]>div.actiongroup-detail[1]",
        "the head is `.actiongroup-head{display:flex;gap:12px}` (`layout.css:184`) with NO `flex`
         declaration on either child, so the detail starts after the title's shaped run + 12: the
         witness's hinted 14px/850 `.075em` pen draws `LISTS MANAGEMENT` 3.61 px wider than
         `Replay::measure` shapes it, and the detail's run moves with it. Every box, the title's own
         run and its single line agree.",
    ),
    // FX96 item 9 CLOSED this row: `ctrl-todo-account[4]`'s detail used to land 1.54 px late on the
    // old 14px/850/.075em title; the approved 750/.07em level narrows that max-content and the run
    // now matches inside the 1.5 px bar, so the row is gone (the staleness check is what forced it).
    (
        "controlsettodo", "1920x1080", "ctrl-todo-source[3]>div.actiongroup-head[0]>div.actiongroup-detail[1]",
        "FX96 item 9 (OWNER-APPROVED): the head's title is 14 px/750/.07em, so this group's detail \
         starts 1.74 px later than the capture. Same head rule as the other item-9 rows above.",
    ),
    (
        "controlsettodo", "1920x1080", "ctrl-todo-map[5]>div.actiongroup-head[0]>div.actiongroup-detail[1]",
        "the same shrink branch with the longest detail (`LIST DESTINATIONS`, 280 characters): the
         witness's split leaves the title a 124.59 px track where the port's shaped max-contents
         (161.94 + 1660.32 against 1152) give 102.37, so the detail's run starts 22.22 px left. The
         title's own run, its two-line wrap, the head's height and every box agree.",
    ),
    (
        "controlcalhealth", "1920x1080", "div.calhealthstamp[1]",
        "FX96 item 11 (OWNER-APPROVED): the stamp is `Cache ${ago(generatedAt)}` — a RIGHT-ALIGNED run \
         whose text is an age string. The capture prints 1.5.26's `Cache 20756d ago` (a SECONDS stamp \
         subtracted from a ms clock); the port prints the one formatter's `Cache 8d ago`, which is \
         what the item approved. The right edge is the card's; the first glyph starts a few px off \
         because the two strings differ in width.",
    ),
    (
        "*", "*", "div.ctrltabs[0]",
        "FX96 item 13 (OWNER-APPROVED): the tab rail's buttons are 48 px — `--ctrl-tap-min`, the same \
         control height the page's own `.ctrlrow.compact` buttons use — instead of the capture's 52, \
         and the active tab paints `--ctrl-accent-bg` only (its 126x2 `::after` underline is gone). \
         The rail frame, each button and each label therefore sit 4 px per rail ROW higher (4 at \
         1920x1080, 8 at 1024x600) and the underline row no longer exists. That is the item's whole \
         effect and it is confined to the rail: every page item below it is compared at the SHIFTED \
         origin (`approved_dy`), item by item.",
    ),
    (
        "control", "*", "ctrlstatus-grid[1]>div.stat.unknown[",
        "FX96 item 4 (OWNER-APPROVED): the Device-status card's visible groups share ONE \
         `repeat(4,minmax(0,1fr))` grid instead of `auto-fit,minmax(180px,1fr)` resolving against each \
         group's ITEM COUNT. A 3-tile group therefore paints 3 x 291.5 px tracks inside a 4-track grid \
         where the capture had 3 x 391.3, and the 5-tile group's row wraps on the same edges as its \
         neighbours. The tiles' fill, ring, radius (item 2) and value wrap are gated as usual; only \
         their x/width move.",
    ),
    (
        "controlsetsec", "*", "div.ctrlrow.compact[2]>button",
        "FX96 item 5 (OWNER-APPROVED): `.ctrlrow.compact .cbtn{flex:1 1 0;max-width:320px}` — the \
         three security buttons are 320 px tracks instead of their intrinsic labels (112.5 / 115.4 / \
         94.2), so the row stops leaving 844 px of a 1190 px card empty.",
    ),
    (
        "controlsetsec", "*", "locktiming-grid-short[1]>button",
        "FX96 item 6 (OWNER-APPROVED): both lock-timing clusters are `repeat(4,minmax(0,1fr))`, so the \
         three `Short unlocks` options sit in 283.5 px tracks (4-track rhythm) where the capture had 3 x \
         382.66, and the second cluster's columns now share their edges.",
    ),
    (
        "*", "*", "div.backupactions[1]>button",
        "FX96 item 5 (OWNER-APPROVED): the restore/delete pair shares ONE width (73.0 / 64.7 before), \
         the `.backupitem .cbtn{flex:1 1 0}` half of the same rule.",
    ),
    (
        "controlsyshist", "*", "span.actionbadge",
        "FX96 item 9 (OWNER-APPROVED): one uppercase level. The run before the badge no longer carries \
         sub-14 px tracking, so the badge (which follows the text) lands a few px left; the badge's own \
         pill, fill and ring are gated.",
    ),
    (
        "controlcals", "*", "span.calmanager-state",
        "FX96 item 9 (OWNER-APPROVED): the manager head's state label sits after an untracked title now, \
         so its first glyph moves by the title's tracking the item removed.",
    ),
    (
        "controlvisual", "*", "div.actiongroup-detail[1]~t0",
        "FX96 item 9 (OWNER-APPROVED): the head's title is 14 px/750/.07em instead of 850/.075em, so its \
         measured max-content is a hair narrower and the detail that starts after it moves 1.8-2.3 px.",
    ),
    (
        "controldisplayw", "*", "div.actiongroup-detail[1]~t0",
        "FX96 item 9 (OWNER-APPROVED): same head rule, same 2.5-2.8 px detail shift on the weather card's \
         two groups.",
    ),
    (
        "controldisplays", "*", "div.actiongroup-detail[1]~t0",
        "FX96 item 9 (OWNER-APPROVED): same head rule on the screen-controls card.",
    ),
    (
        "controlcalmoon", "*", "div.actiongroup-detail[1]~t0",
        "FX96 item 9 (OWNER-APPROVED): same head rule on the Moon card.",
    ),
    (
        "control", "*", "ctrlstatus-more-body",
        "FX108: the CLOSED more strip lays no body — the capture's 11 tiles + 22 runs are \
         layout-only (WebKit clips them there too, the `contain:layout paint` quirk). The OPEN \
         strip (grown frame, tiles inside, card height following) is gated by \
         control_fx108_layout.rs.",
    ),
    (
        "controldisplaym", "*", "mapcachedetails-body",
        "FX108: the CLOSED Cache-details lays no body — the capture's mini line + provider rows \
         are layout-only. The OPEN disclosure (grown frame, rows inside) is gated by \
         control_fx108_layout.rs.",
    ),
];

/// FX26d — `closed_body_is_layout_only`.
///
/// WITNESS ASYMMETRY: the capture carries rows for a CLOSED card's body. WebKit lays a closed
/// `<details>`' content out and only then paint-suppresses it, so the harvester's walk still sees
/// the boxes (`details.ctrlsec.ctrlsec-actions[2]` is 102 px tall while its `.actiongroup` is laid
/// out from y=980.6, both clipped to the card). The port paints NOTHING there any more — an
/// exemption is the only way to keep gating every other row byte-identically.
///
/// ONE ROW PER CLOSED CARD: `(scene, viewport, owner suffix, cause)`. The suffix starts at the
/// card's own `div.ctrlsecbody`, so exactly that card's body subtree is exempt (the same
/// `contains` granularity `KNOWN_OPEN` uses for a subtree) and the card's frame, its `summary` and
/// its caret stay gated. A row is a claim that is CHECKED, not a place to hide a miss:
/// * the capture must really carry rows under the suffix (a stale row fails),
/// * the capture's own frame for that card must be the 102 px closed height (an OPEN card's body
///   can never be swallowed by a row here — its rows still have to match),
/// * and the port must paint NOTHING under the suffix.
/// `a_closed_body_is_layout_only` asserts all three; the box/run gates use the same predicate.
const CLOSED_BODY_LAYOUT_ONLY: [(&str, &str, &str, &str); 3] = [
    (
        "controlhealth", "1920x1080", "details.ctrlsec[0]>div.ctrlsecbody",
        "Overview's Device-status card, closed by the Health-check unit (`data-default-open` moved to \
         the health card): the capture lays its three `ctrlstatus-group`s and the inner \
         `details.ctrlstatus-more` out from y=359 and paint-suppresses them (68 rows); the port \
         paints the 102 px frame and no body at all (FX26d — this is the 13 px strip that showed \
         half of the first `NETWORK` label).",
    ),
    (
        "control", "1920x1080", "details.ctrlsec.ctrlsec-actions[2]>div.ctrlsecbody",
        "Overview's Quick-actions card, closed: the capture carries its whole `.actiongroup` grid \
         (14 rows, the degenerate second row this gate used to report under `#ctrlactions[0]`); the \
         port paints the frame only. Its 13 px band sits below the page port, so the strip never \
         showed — the exemption is for the capture's rows, not for a visible leak.",
    ),
    (
        // The Power card is NOT `data-lazy`, so EVERY System capture carries its body's six runs —
        // in six of the seven with the card below the page port (`clip` = [264, 1227.4, 1656, 973],
        // an empty rect) and in `controlsyspower` with the card on screen (10 rows). The suffix is
        // the System page's own card (`#ctrlstack-system`), so `*` cannot reach another page; the
        // checks in `a_closed_body_is_layout_only` hold it to a closed, unpainted body.
        "*", "*", "details.ctrlsec.ctrlsec-power[5]>div.ctrlsecbody",
        "System's Power & updates card, closed in every System unit (it is NOT `data-lazy`, so it \
         has a body without ever being opened): the capture carries its `.ctrlstate` group's runs \
         (and its boxes in `controlsyspower`, where the card is on screen); the port paints the \
         frame only.",
    ),
];

/// A closed-card body row: `closed_body(unit, owner_key)` — every descendant of an exempt card's
/// `div.ctrlsecbody`, nothing else.
fn closed_body(u: &Unit, o: &str) -> bool {
    CLOSED_BODY_LAYOUT_ONLY.iter().any(|(s, w, sfx, _)| (*s == "*" || *s == u.scene) && (*w == "*" || *w == u.wh) && o.contains(sfx))
}

/// A documented delta: `known(unit, owner_key)` — `*` matches any scene/viewport.
fn known(u: &Unit, o: &str) -> bool {
    KNOWN_OPEN.iter().any(|(s, w, sfx, _)| (*s == "*" || *s == u.scene) && (*w == "*" || *w == u.wh) && o.contains(sfx)) || closed_body(u, o)
}

fn cap_boxes(cap: &Value) -> Vec<(String, [f64; 4])> {
    let mut out = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("b") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("#ctrl") { continue; }
        let Some(r) = it["r"].as_array() else { continue };
        if r.len() != 4 { continue; }
        out.push((o.to_string(), [r[0].as_f64().unwrap(), r[1].as_f64().unwrap(), r[2].as_f64().unwrap(), r[3].as_f64().unwrap()]));
    }
    out
}

fn cap_runs(cap: &Value) -> Vec<(String, f64, f64)> {
    let mut out = Vec::new();
    for it in cap["items"].as_array().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        let Some(o) = it["owner"].as_str() else { continue };
        if !o.contains("#ctrl") { continue; }
        let Some(g) = it["g"].as_array().and_then(|g| g.first()).and_then(|g| g.as_array()) else { continue };
        out.push((o.to_string(), g[1].as_f64().unwrap(), g[2].as_f64().unwrap()));
    }
    out
}

fn edges(r: [f64; 4]) -> [f64; 4] { [r[0], r[1], r[0] + r[2], r[1] + r[3]] }

/// FX96 item 13 — the APPROVED ORIGIN SHIFT.
///
/// The tab rail's buttons are 48 px now (the page's own control height) instead of 52, so the whole
/// page below the rail sits `4 x rows` px HIGHER than the 1.5.26 capture: 4 px at 1920x1080 (one
/// rail row) and 8 px at 1024x600 (two rows, `layout.css:264-269`). Rather than excuse 2000 rows one
/// by one, the comparison translates every capture item that lives INSIDE a `div.ctrlpage` by that
/// exact, DERIVED offset — the shift is a rigid translation, so a page item that moved for any OTHER
/// reason still fails. The rail and everything above it (panel, head, close) are compared where the
/// capture puts them.
fn approved_dy(u: &Unit) -> f64 {
    let vw: f64 = u.wh.split('x').next().and_then(|v| v.parse().ok()).unwrap_or(1920.0);
    let cols = if vw <= 760.0 { 2 } else if vw <= 1100.0 { 3 } else { 6 };
    let rows = 6usize.div_ceil(cols);
    // `RAIL_BTN` 48 vs the capture's 52, one step per rail ROW.
    4.0 * rows as f64
}

/// OT6/D52 — the page shift a unit's comparison uses: `approved_dy` for a page the rail pushes
/// down, and ZERO for a page the open anchor pinned to the card's BOTTOM edge. That branch targets
/// the page port's own bottom, an absolute y the port's 48 px rail and the capture's 52 px rail
/// share, so the anchored content lands at the capture's own y and the translation would
/// double-count the rail. See `control_anchor::pin_of`.
fn page_dy(u: &Unit, pinned_low: bool) -> f64 {
    if pinned_low { 0.0 } else { approved_dy(u) }
}

/// Does this owner live inside the page the rail pushes down? (`#ctrlpage-<slug>` is `#ctrlmain`'s
/// page div; the rail, the panel and the head are not in it.)
fn in_page(o: &str) -> bool { o.contains("#ctrlpage-") }

/// `(matched, total, worst px, misses)`. `dy` is the approved page shift (see [`approved_dy`]).
fn match_boxes(cap: &[(String, [f64; 4])], built: &[(String, [f64; 4])], dy: f64) -> (usize, usize, f64, Vec<(String, f64)>) {
    let (mut ok, mut worst, mut miss) = (0usize, 0.0f64, Vec::new());
    for (o, c0) in cap {
        let c = &[c0[0], c0[1] - if in_page(o) { dy } else { 0.0 }, c0[2], c0[3]];
        let Some((_, b)) = built.iter().find(|(k, _)| k == o) else {
            miss.push((o.clone(), f64::INFINITY));
            continue;
        };
        let (ce, be) = (edges(*c), edges(*b));
        let d = (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max);
        worst = worst.max(d);
        // FX14: STRICTER than the old `d <= 1.0` bar — the owner's complaint is about sub-pixel
        // drift, and the only box that ever sat exactly 1 px off was the tab underline (below). A
        // whole-pixel error is a finding, not a pass.
        if d < 1.0 { ok += 1; } else { miss.push((o.clone(), d)); }
    }
    (ok, cap.len(), worst, miss)
}

fn tail(o: &str, n: usize) -> String {
    let c: Vec<char> = o.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

/// The SHELL owners: the root scrim, the panel, the head's close control, the tab rail and its
/// buttons, and the PIN gate's pad. The page BODY (cards, tiles, action groups) is measured by the
/// `#[ignore]`d full-surface test below while its height chain is open.
fn is_shell(o: &str) -> bool {
    o.ends_with("div.osk-host.show#ctrl[6]")
        || o.ends_with("div#ctrlpanel[0]")
        || o.ends_with("button#ctrlclose[0]")
        || o.ends_with("div.ctrltabs[0]")
        || o.contains("div.ctrltabs[0]>button.cbtn")
        || o.contains("div#ctrlpin")
        || o.contains("#ctrlpin[3]")
}


/// The SHELL gate: every shell box and shell run must land within the bars.
#[test]
fn the_console_shell_matches_the_webkit_capture() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    let (mut boxes, mut runs) = (0usize, 0usize);
    let mut report = Vec::new();
    for u in UNITS.iter() {
        let (b, cap, pinned_low) = build_unit_pinned(u, &mut rp);
        let cb: Vec<_> = cap_boxes(&cap).into_iter().filter(|(o, _)| is_shell(o)).collect();
        let bb = built_boxes(&b);
        let (matched, total, _, miss) = match_boxes(&cb, &bb, page_dy(u, pinned_low));
        for (o, d) in miss.iter().filter(|(o, _)| !known(u, o)) {
            report.push(format!("BOX {}@{} {} -> {}", u.scene, u.wh, tail(o, 80), if *d == f64::INFINITY { "MISSING".into() } else { format!("{d:.2} px") }));
        }
        let cr: Vec<_> = cap_runs(&cap).into_iter().filter(|(o, _, _)| is_shell(o)).collect();
        let mut run_ok = 0usize;
        let dy = page_dy(u, pinned_low);
        for (o, cx, cy) in &cr {
            let Some((_, bx, by)) = b.runs.iter().find(|(k, _, _)| k == o) else { if !known(u, o) { report.push(format!("RUN {}@{} {} MISSING", u.scene, u.wh, tail(o, 80))); } continue; };
            let cy = cy - if in_page(o) { dy } else { 0.0 };
            let d = (bx - cx).abs().max((by - cy).abs());
            if d <= 1.5 { run_ok += 1; } else if !known(u, o) { report.push(format!("RUN {}@{} {} {d:.2} px", u.scene, u.wh, tail(o, 80))); }
        }
        eprintln!("{}@{} shell: boxes {matched}/{total}, runs {run_ok}/{}", u.scene, u.wh, cr.len());
        boxes += matched;
        runs += run_ok;
    }
    for l in &report { eprintln!("{l}"); }
    assert!(report.is_empty(), "{} shell items disagree with the capture", report.len());
    assert!(boxes >= 20 && runs >= 8, "non-vacuity: {boxes} shell boxes, {runs} shell runs");
}

/// The FULL surface (shell + every page item), gated since F22c's measure-then-paint section frame.
#[test]
fn every_console_box_and_run_matches_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut total_boxes = 0usize;
    let mut total_runs = 0usize;
    let mut report = Vec::new();
    // The PIN gate unit is part of the full surface since F22e: its owner keys now match the
    // capture (`div.pinlocked#ctrlpanel[0]>div.show#ctrlpin[3]`, `.pinbtn.small[9..11]`).
    for u in UNITS.iter() {
        let (b, cap, pinned_low) = build_unit_pinned(u, &mut rp);
        let cb = cap_boxes(&cap);
        let bb = built_boxes(&b);
        let dy = page_dy(u, pinned_low);
        let (ok, total, worst, misses) = match_boxes(&cb, &bb, dy);
        let cr = cap_runs(&cap);
        let mut run_miss = Vec::new();
        let mut run_worst = 0.0f64;
        for (o, cx, cy) in &cr {
            let cy = cy - if in_page(o) { dy } else { 0.0 };
            let Some((_, bx, by)) = b.runs.iter().find(|(k, _, _)| k == o) else {
                run_miss.push((o.clone(), f64::INFINITY));
                continue;
            };
            let d = (bx - cx).abs().max((by - cy).abs());
            run_worst = run_worst.max(d);
            if d > 1.5 { run_miss.push((o.clone(), d)); }
        }
        let known = |o: &str| known(u, o);
        let box_fail: Vec<_> = misses.iter().filter(|(o, _)| !known(o)).collect();
        let run_fail: Vec<_> = run_miss.iter().filter(|(o, _)| !known(o)).collect();
        eprintln!(
            "{}@{}: boxes {ok}/{total} (worst {worst:.2} px), runs {}/{n} (worst {run_worst:.2} px)",
            u.scene, u.wh, cr.len() - run_miss.len(), n = cr.len()
        );
        for (o, d) in &box_fail { report.push(format!("BOX {}@{} {} -> {}", u.scene, u.wh, tail(o, 90), if *d == f64::INFINITY { "MISSING".to_string() } else { format!("{d:.2} px") })); }
        for (o, d) in &run_fail { report.push(format!("RUN {}@{} {} -> {}", u.scene, u.wh, tail(o, 90), if *d == f64::INFINITY { "MISSING".to_string() } else { format!("{d:.2} px") })); }
        total_boxes += ok;
        total_runs += cr.len() - run_miss.len();
    }
    for line in &report { eprintln!("{line}"); }
    assert!(report.is_empty(), "{} console items disagree with the capture (see the list above)", report.len());
    // Non-vacuity floors: every unit paints a panel, a head, a tab rail and its page.
    assert!(total_boxes >= 60, "non-vacuity: only {total_boxes} console boxes matched");
    assert!(total_runs >= 45, "non-vacuity: only {total_runs} console runs matched");
}

#[test]
fn a_known_open_row_is_not_stale() {
    // FX90 — the paint table has re-derived its rows since FX26h; the GEOMETRY table did not, and
    // four rows had already stopped firing (the Visual-style card and its closed siblings, and the
    // Calendars layout card's typography-route pill) while still reading as open defects. Re-derive
    // every row the same way `known` matches it: a row that excuses nothing is stale and must go.
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let mut hit = vec![0usize; KNOWN_OPEN.len()];
    for u in UNITS.iter() {
        let (b, cap, pinned_low) = build_unit_pinned(u, &mut rp);
        let bb = built_boxes(&b);
        let dy = page_dy(u, pinned_low);
        let mut miss: Vec<String> = Vec::new();
        for (o, c0) in cap_boxes(&cap) {
            let c = [c0[0], c0[1] - if in_page(&o) { dy } else { 0.0 }, c0[2], c0[3]];
            match bb.iter().find(|(k, _)| *k == o) {
                None => miss.push(o),
                Some((_, bp)) => {
                    let (ce, be) = (edges(c), edges(*bp));
                    if (0..4).map(|i| (ce[i] - be[i]).abs()).fold(0.0, f64::max) >= 1.0 { miss.push(o); }
                }
            }
        }
        for (o, cx, cy) in cap_runs(&cap) {
            let cy = cy - if in_page(&o) { dy } else { 0.0 };
            match b.runs.iter().find(|(k, _, _)| *k == o) {
                None => miss.push(o),
                Some((_, bx, by)) => if (bx - cx).abs().max((by - cy).abs()) > 1.5 { miss.push(o); },
            }
        }
        for o in &miss {
            // A closed card's body is excused by `CLOSED_BODY_LAYOUT_ONLY`, not by a KNOWN_OPEN row.
            if closed_body(u, o) { continue; }
            for (i, (s, w, sfx, _)) in KNOWN_OPEN.iter().enumerate() {
                if (*s == "*" || *s == u.scene) && (*w == "*" || *w == u.wh) && o.contains(sfx) { hit[i] += 1; }
            }
        }
    }
    let stale: Vec<_> = KNOWN_OPEN.iter().zip(&hit).filter(|(_, h)| **h == 0).map(|(r, _)| format!("{} {}@{} {}", r.0, r.1, r.2, r.3)).collect();
    for s in &stale { eprintln!("STALE KNOWN_OPEN {s}"); }
    assert!(stale.is_empty(), "{} KNOWN_OPEN rows no longer excuse any capture row — delete them (or fix the gate)", stale.len());
    eprintln!("geometry: {} named deltas excusing {} capture rows", KNOWN_OPEN.len(), hit.iter().sum::<usize>());
}

#[test]
fn the_gate_is_not_vacuous_two_mutations_must_fail() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();
    let u = &UNITS[0];
    let (b, cap) = build_unit(u, &mut rp);
    let cb: Vec<_> = cap_boxes(&cap).into_iter().filter(|(o, _)| is_shell(o) && !known(u, o)).collect();
    let bb = built_boxes(&b);
    let (m0, t0, _, _) = match_boxes(&cb, &bb, 0.0);
    assert!(m0 + 0 == t0, "the unmutated shell must pass: {m0}/{t0}");

    // (a) the console panel nudged 3 px: the box gate must fail.
    let mut moved = cb.clone();
    for (o, r) in moved.iter_mut() {
        if o.ends_with("div#ctrlpanel[0]") { r[0] += 3.0; }
    }
    let (matched, total, worst, _) = match_boxes(&moved, &bb, 0.0);
    assert!(matched < total && worst > 1.0, "box mutation INERT: {matched}/{total} worst {worst:.2}");

    // (b) the page title run nudged 3 px down: the run gate must fail.
    let needle = "h2[0]~t0";
    let (_, bx, by) = b.runs.iter().find(|(k, _, _)| k.ends_with(needle)).expect("title run");
    let mut cap2 = cap.clone();
    for it in cap2["items"].as_array_mut().into_iter().flatten() {
        if it["k"].as_str() != Some("t") { continue; }
        if !it["owner"].as_str().is_some_and(|o| o.ends_with(needle)) { continue; }
        let Some(g) = it["g"].as_array_mut() else { continue };
        for glyph in g.iter_mut() {
            let Some(a) = glyph.as_array_mut() else { continue };
            if let Some(y) = a.get_mut(2) { *y = serde_json::json!(y.as_f64().unwrap_or(0.0) + 3.0); }
        }
    }
    let r2 = cap_runs(&cap2);
    let (_, cx, cy) = r2.iter().find(|(k, _, _)| k.ends_with(needle)).expect("mutated run");
    let d1 = (bx - cx).abs().max((by - cy).abs());
    assert!(d1 > 1.5, "run mutation INERT: {d1:.2} px");
    // (c) a PAGE box nudged 3 px: the full-surface gate must see it (the section frame is joined).
    let cb_all = cap_boxes(&cap);
    let mut moved2 = cb_all.clone();
    let mut bit = false;
    for (o, r) in moved2.iter_mut() {
        if o.contains("details.ctrlsec[0]") && o.ends_with("details.ctrlsec[0]") { r[1] += 3.0; bit = true; }
    }
    assert!(bit, "no page card box in the capture");
    let (m2, t2, w2, _) = match_boxes(&moved2, &built_boxes(&b), 0.0);
    assert!(w2 > 1.0, "page mutation INERT: {m2}/{t2}");
    eprintln!("mutations bite: box worst {worst:.2} px, run {d1:.2} px, page worst {w2:.2} px");
}

// ---- FX26d: the closed-body exemption is a CHECKED claim, not a hole ----

/// Every row of [`CLOSED_BODY_LAYOUT_ONLY`] must (a) still be witnessed by the capture, (b) name a
/// card the capture itself paints at the 102 px CLOSED height, and (c) have NOTHING under it in the
/// port. A row whose capture rows vanish (the capture re-blessed with the body suppressed) is a
/// STALE row and fails here — the exemption can only shrink, and `tests/control_closed_band.rs`
/// owns the pixels.
#[test]
fn a_closed_body_is_layout_only() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let (mut exempted, mut painted_rows, mut units_seen) = (0usize, 0usize, 0usize);
    let mut report = Vec::new();
    for (scene, wh, sfx, _) in CLOSED_BODY_LAYOUT_ONLY.iter() {
        let units: Vec<&Unit> = UNITS.iter().filter(|u| (*scene == "*" || u.scene == *scene) && (*wh == "*" || u.wh == *wh)).collect();
        if units.is_empty() {
            report.push(format!("STALE {scene}@{wh}: no such capture unit"));
            continue;
        }
        let mut row_total = 0usize;
        for u in units {
            let (b, cap) = build_unit(u, &mut rp);
            // (c) the port paints NOTHING under the exempt body — the rule the row stands in for.
            let painted: Vec<&str> = b.items.iter().filter_map(|i| i.owner.as_deref()).filter(|o| o.contains(sfx)).collect();
            if !painted.is_empty() {
                report.push(format!("{scene}@{wh} {sfx}: the port paints {} closed-body items in {}@{}, e.g. {}", painted.len(), u.scene, u.wh, tail(painted[0], 70)));
                painted_rows += painted.len();
            }
            // (a) the capture's own rows under that body — the rows the row exempts.
            let items = cap["items"].as_array().cloned().unwrap_or_default();
            let rows: Vec<&Value> = items.iter().filter(|it| it["owner"].as_str().is_some_and(|o| o.contains(sfx))).collect();
            if rows.is_empty() {
                continue;
            }
            units_seen += 1;
            row_total += rows.len();
            // (b) the card the suffix belongs to is CLOSED in the capture: either the capture paints
            // its 102 px frame, or the card sits below the page port and every exempt row's clip is
            // an EMPTY rect (WebKit showed none of it either).
            let card_key = sfx.split(">div.ctrlsecbody").next().unwrap_or(sfx);
            let frame = items.iter().find_map(|it| {
                let o = it["owner"].as_str()?;
                if it["k"].as_str() != Some("b") || !o.ends_with(card_key) {
                    return None;
                }
                it["r"].as_array()?.get(3)?.as_f64()
            });
            match frame {
                Some(h) if (h - 102.0).abs() < 0.01 => {}
                Some(h) => report.push(format!("{}@{} {card_key}: {h} px is not the CLOSED 102 px frame", u.scene, u.wh)),
                None => {
                    let visible = rows.iter().filter(|it| {
                        let c = it["clip"].as_array();
                        match c {
                            Some(c) if c.len() == 4 => {
                                let v: Vec<f64> = c.iter().filter_map(|v| v.as_f64()).collect();
                                v.len() == 4 && v[2] > v[0] && v[3] > v[1]
                            }
                            _ => false,
                        }
                    }).count();
                    if visible != 0 {
                        report.push(format!("{}@{} {sfx}: no card frame in the capture, yet {visible} exempt rows are not clipped out", u.scene, u.wh));
                    }
                }
            }
        }
        // A row with no witness left in ANY unit is stale: the exemption can only shrink.
        if row_total == 0 {
            report.push(format!("STALE {scene}@{wh} {sfx}: the capture carries no row under it"));
        }
        eprintln!("{scene}@{wh} ...{}: {row_total} capture rows exempt", tail(sfx, 46));
        exempted += row_total;
    }
    for l in &report {
        eprintln!("{l}");
    }
    assert!(report.is_empty(), "{} closed-body exemption rows disagree", report.len());
    // Non-vacuity: the closed bodies carry >100 capture rows across the units that have them, and
    // the port paints none of them, so neither side of this test can pass by being empty.
    assert!(exempted >= 100, "non-vacuity: only {exempted} capture rows under closed bodies");
    assert!(units_seen >= 4, "non-vacuity: only {units_seen} unit/row pairs carry closed-body rows");
    assert!(painted_rows == 0, "a closed card painted {painted_rows} body rows");
}

// ---- F22k: the Calendars page's Quick-visibility popup (`#pop.calendarconfirm`) ----

/// The popup's own subtree: every item the reference paints under the shared `#scrim` it raises
/// (`html.profile-lite[0]>body.ctrl-lite[0]>div.show#scrim[7]`). Not `#ctrl`-rooted, which is why the
/// console-wide filter above cannot see it — 1.5.26 mounts `#scrim`/`#pop` as BODY children
/// (`popup-overlays.js:156-186`), i.e. z=110 above the console it covers.
fn is_popup(o: &str) -> bool {
    o.contains("div.show#scrim[7]")
}

/// The capture's popup boxes/runs — the SAME readers as `cap_boxes`/`cap_runs` without their
/// `#ctrl` root filter (the popup is a BODY sibling of the console).
fn pop_boxes(cap: &Value) -> Vec<(String, [f64; 4])> {
    cap["items"].as_array().into_iter().flatten().filter_map(|it| {
        if it["k"].as_str() != Some("b") { return None; }
        let o = it["owner"].as_str()?;
        if !is_popup(o) { return None; }
        let r = it["r"].as_array()?;
        if r.len() != 4 { return None; }
        let nums: Vec<f64> = r.iter().filter_map(|v| v.as_f64()).collect();
        if nums.len() != 4 { return None; }
        Some((o.to_string(), [nums[0], nums[1], nums[2], nums[3]]))
    }).collect()
}

fn pop_runs(cap: &Value) -> Vec<(String, f64, f64)> {
    cap["items"].as_array().into_iter().flatten().filter_map(|it| {
        if it["k"].as_str() != Some("t") { return None; }
        let o = it["owner"].as_str()?;
        if !is_popup(o) { return None; }
        let g = it["g"].as_array()?.first()?.as_array()?;
        Some((o.to_string(), g[1].as_f64()?, g[2].as_f64()?))
    }).collect()
}

#[test]
fn the_calendar_visibility_popup_matches_the_webkit_capture() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let u = Unit { scene: "controlcalvis", payload: "controlcalvis", wh: "1920x1080", tab: Tab::Calendars, locked: false, health_open: false, display_open: None, display: false, system_open: None };
    let (b, cap) = build_unit(&u, &mut rp);
    assert!(b.items.iter().any(|i| i.owner.as_deref().is_some_and(is_popup)), "the port painted no popup");
    let cb = pop_boxes(&cap);
    let bb = built_boxes(&b);
    let (ok, total, worst, misses) = match_boxes(&cb, &bb, 0.0);
    let cr = pop_runs(&cap);
    let mut run_miss = Vec::new();
    let mut run_worst = 0.0f64;
    for (o, cx, cy) in &cr {
        let Some((_, bx, by)) = b.runs.iter().find(|(k, _, _)| k == o) else {
            run_miss.push((o.clone(), f64::INFINITY));
            continue;
        };
        let d = (bx - cx).abs().max((by - cy).abs());
        run_worst = run_worst.max(d);
        if d > 1.5 { run_miss.push((o.clone(), d)); }
    }
    let mut report = Vec::new();
    for (o, d) in &misses {
        report.push(format!("BOX {} -> {}", tail(o, 90), if *d == f64::INFINITY { "MISSING".to_string() } else { format!("{d:.2} px") }));
    }
    for (o, d) in &run_miss {
        report.push(format!("RUN {} -> {}", tail(o, 90), if *d == f64::INFINITY { "MISSING".to_string() } else { format!("{d:.2} px") }));
    }
    for l in &report { eprintln!("{l}"); }
    assert!(report.is_empty(), "{} popup items disagree with the capture", report.len());
    // Non-vacuity: the panel, the head, two action buttons, four rows and their chips are all gated.
    assert!(ok == total && total >= 18, "non-vacuity: only {ok}/{total} popup boxes matched");
    assert!(cr.len() >= 12 && cr.len() - run_miss.len() == cr.len(), "non-vacuity: {} popup runs", cr.len());
    eprintln!("controlcalvis: boxes {ok}/{total} (worst {worst:.2} px), runs {}/{n} (worst {run_worst:.2} px)", cr.len() - run_miss.len(), n = cr.len());
}

// =============================== FX26h — the PAINT half of the gate ===============================
//
// WHAT THE CAPTURE CARRIES PER BOX (`tools/capture/scene_dump.js::boxStyle`): `bg` (resolved
// `backgroundColor`), `bgi` (`backgroundImage`, KEY ABSENT when `none`), `sh` (`boxShadow`, key
// absent when `none`), `bw`/`bs`/`bc` (four border widths/styles/colours) and `rad` (four corner
// radii); per text run, `c` (colour). Every one of those is compared here, for every box/run the
// geometry gate already compares, against the SAME item the port paints under that owner key.
//
// TOLERANCE — DERIVED FROM THE CAPTURES, NOT CHOSEN. Both sides express the same COMPUTED style,
// so a colour can only differ where WebKit's serialization (`color(srgb 0.6057 … / 0.2005)`, or
// `rgba(255, 255, 255, 0.024)`) meets the port's 8-bit token — never by antialiasing (these are
// style values, not blend results). Measured over all 30 units, 830 boxes and 1180 runs, the
// largest difference on ANY channel of any row the tree gets right is 0.51/255 — an ALPHA seam
// (`.calmanager-row` `--ctrl-fill` at 0.043 in the capture, 0.045 in the port); no RGB channel ever
// differs by more than 0.05/255. The smallest difference that is a REAL divergence is 4/255: the
// `.cbtn.danger` fill is 0.142 alpha in the capture and 0.18 in the port (and its ink 217 vs 232 =
// 15/255). The bar is therefore ONE 8-bit level — 1.0 on the 0..255 RGB scale, 1.0/255 on 0..1
// alpha: 2x the worst rounding seam measured, 4x under the smallest divergence actually present,
// and 100x under a difference a person could see. Nothing is papered at a colour distance.
// Border widths, radii and shadow geometry are f32 copies of integral CSS px, measured EXACT on
// every matching row, so their bar is 0.01 px.
//
// NOT COMPARED, deliberately (each is a named seam, not a silent pass):
// * border STYLE NAMES — `BoxItem` keeps presence only (`bs_on`), so `solid` vs `dashed` with the
//   same width/colour is invisible to the gate (the capture's `bs` array is compared for
//   on/off only);
// * gradient STOP POSITIONS — `render::Grad` keeps the stop colours and the AXIS (`Axis::Down` /
//   `Axis::Right`, FX26o) but not the CSS percentages, so a gradient is compared as presence +
//   layer count + axis + stop colours, in order;
// * a shadow's BLUR model (the capture records the CSS triple; the port paints the same triple).
const PAINT_RGB: f64 = 1.0;
const PAINT_ALPHA: f64 = 1.0 / 255.0;
const PAINT_PX: f64 = 0.01;

use dashgo_kiosk::render::Axis;
use dashgo_kiosk::scene_build::BoxPaint;

/// `box-shadow`/`background-image` paint, read off the capture row.
struct CapPaint {
    bg: [f64; 4],
    bgi: Option<String>,
    sh: Option<String>,
    bw: [f64; 4],
    bs_on: [bool; 4],
    bc: [[f64; 4]; 4],
    rad: [f64; 4],
    /// The element's own `opacity` (`scene_dump.js` records it per item; absent = 1.0).
    op: f64,
}

fn parse_css_color(s: &str) -> [f64; 4] {
    let s = s.trim();
    if let Some(inner) = s.strip_prefix("color(srgb ").and_then(|x| x.strip_suffix(')')) {
        // `color(srgb r g b / a)` — channels 0..1 (color-mix output), exactly `render::util::color`.
        let (rgb, a) = inner.split_once('/').map(|(x, y)| (x, y.trim().parse::<f64>().unwrap_or(1.0))).unwrap_or((inner, 1.0));
        let v: Vec<f64> = rgb.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() >= 3 { return [v[0] * 255.0, v[1] * 255.0, v[2] * 255.0, a]; }
    }
    let inner = s.split('(').nth(1).unwrap_or("0,0,0,0").trim_end_matches(')').replace('/', ",");
    let v: Vec<f64> = inner.split(|c| c == ',' || c == ' ').filter(|x| !x.is_empty()).filter_map(|x| x.trim().parse().ok()).collect();
    if v.len() < 3 { return [0.0; 4]; }
    [v[0], v[1], v[2], if v.len() > 3 { v[3] } else { 1.0 }]
}

/// Split a CSS comma list at paren depth 0 (`gradient(rgba(1,2,3,.4), …)` has inner commas).
fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut depth, mut start) = (Vec::new(), 0i32, 0usize);
    for (i, ch) in s.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => depth -= 1,
            ',' if depth == 0 => { out.push(s[start..i].trim().to_string()); start = i + 1; }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() { out.push(last.to_string()); }
    out
}

/// Chrome's `box-shadow` serialization -> `(inset, colour, [x, y, blur, spread])`, in paint order.
/// Pinned against two strings the captures really carry in
/// `the_paint_gate_is_not_vacuous_three_mutations_must_fail` (a 4-length outer shadow and a ring).
fn parse_cap_shadows(s: &str) -> Vec<(bool, [f64; 4], [f64; 4])> {
    let mut out = Vec::new();
    for piece in split_top(s) {
        let Some(close) = piece.find(')') else { continue };
        let colour = parse_css_color(&piece[..=close]);
        let (mut g, mut n, mut inset) = ([0.0f64; 4], 0usize, false);
        for tok in piece[close + 1..].split_whitespace() {
            if tok == "inset" { inset = true; continue; }
            if let Some(v) = tok.strip_suffix("px").and_then(|v| v.parse::<f64>().ok()) {
                if n < 4 { g[n] = v; n += 1; }
            }
        }
        if n == 4 { out.push((inset, colour, g)); }
    }
    out
}

/// The AXIS a capture layer runs along, in the port's own vocabulary
/// (`render::Axis`, FX26o) — the test's independent transcription of the CSS direction rules, so the
/// gate proves the DIRECTION and not just the stop colours. `to top`/`to left` are the same raster
/// with the stop list READ BACKWARDS, which is how `render::grad::direction` reports them.
fn cap_axis(tok: &str) -> Option<(Axis, bool)> {
    match tok.trim() {
        "to right" => return Some((Axis::Right, false)),
        "to left" => return Some((Axis::Right, true)),
        "to bottom" => return Some((Axis::Down, false)),
        "to top" => return Some((Axis::Down, true)),
        _ => {}
    }
    let deg: f64 = tok.trim().strip_suffix("deg")?.trim().parse().ok()?;
    match deg.round() as i32 {
        0 if (deg - 0.0).abs() < 0.01 => Some((Axis::Down, true)),
        90 if (deg - 90.0).abs() < 0.01 => Some((Axis::Right, false)),
        180 if (deg - 180.0).abs() < 0.01 => Some((Axis::Down, false)),
        270 if (deg - 270.0).abs() < 0.01 => Some((Axis::Right, true)),
        _ => None,
    }
}

/// A `background-image` layer as the port reads it: `(axis, stop colours in axis order)`. The
/// colour keywords inside `linear-gradient(…)` in source order; a leading direction token sets the
/// axis (and reverses the list for `to top`/`to left`). `None` = a direction this engine cannot
/// raster (45deg/135deg chevrons), which the painter must leave UNPAINTED, not flatten.
fn gradient_layer(layer: &str) -> Option<(Axis, Vec<[f64; 4]>)> {
    let open = layer.find('(')?;
    let inner = layer[open + 1..].trim_end_matches(')');
    let parts = split_top(inner);
    let (mut axis, mut flip, mut from) = (Axis::Down, false, 0usize);
    let first = parts.first()?.trim();
    if let Some((a, f)) = cap_axis(first) {
        (axis, flip, from) = (a, f, 1);
    } else if first.starts_with("to ") || first.ends_with("deg") {
        return None;
    }
    let mut stops: Vec<[f64; 4]> = parts[from..].iter().filter_map(|t| {
        let at = t.find("rgb").or_else(|| t.find("color("))?;
        Some(parse_css_color(&t[at..]))
    }).collect();
    if flip { stops.reverse(); }
    Some((axis, stops))
}

fn cap_paint(it: &Value) -> CapPaint {
    let four = |v: &Value| -> [f64; 4] {
        let a: Vec<f64> = v.as_array().map(|a| a.iter().filter_map(|x| x.as_f64()).collect()).unwrap_or_default();
        [a.first().copied().unwrap_or(0.0), a.get(1).copied().unwrap_or(0.0), a.get(2).copied().unwrap_or(0.0), a.get(3).copied().unwrap_or(0.0)]
    };
    let bs: Vec<bool> = it["bs"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).map(|s| s != "none" && s != "hidden").collect()).unwrap_or_default();
    let bc: Vec<[f64; 4]> = it["bc"].as_array().map(|a| a.iter().filter_map(|v| v.as_str()).map(parse_css_color).collect()).unwrap_or_default();
    let mut out_bc = [[0.0f64; 4]; 4];
    for i in 0..4 {
        out_bc[i] = bc.get(i).copied().unwrap_or([0.0; 4]);
        // a side with no painted border has no colour to compare
        if !bs.get(i).copied().unwrap_or(false) { out_bc[i] = [0.0; 4]; }
    }
    let mut out_bs = [false; 4];
    for i in 0..4 { out_bs[i] = bs.get(i).copied().unwrap_or(false); }
    CapPaint {
        bg: parse_css_color(it["bg"].as_str().unwrap_or("rgba(0, 0, 0, 0)")),
        bgi: it["bgi"].as_str().map(str::to_string),
        sh: it["sh"].as_str().map(str::to_string),
        bw: four(&it["bw"]),
        bs_on: out_bs,
        bc: out_bc,
        rad: four(&it["rad"]),
        op: it["op"].as_f64().unwrap_or(1.0),
    }
}

fn chan_delta(a: [f64; 4], b: [f32; 4]) -> f64 {
    (0..4).map(|i| (a[i] - b[i] as f64).abs()).fold(0.0f64, f64::max)
}

fn over(a: [f64; 4], b: [f32; 4]) -> bool {
    (0..3).any(|i| (a[i] - b[i] as f64).abs() > PAINT_RGB) || (a[3] - b[3] as f64).abs() > PAINT_ALPHA
}

const SIDES: [&str; 4] = ["top", "right", "bottom", "left"];

/// FX26s — a TEXT RUN's item opacity: `None` when the port's `Item.op` reproduces the capture's
/// effective chain product, `Some(detail)` when it does not. `.74`/`.86`/`.82` are exact CSS
/// decimals on both sides (the port stores f32), so the bar is the same 1/255 alpha bar an alpha
/// channel gets; a hand-written product (`.6192` typed in instead of `.72 × .86`) still passes, but
/// only if it is the right number — and `run_op_miss` is what makes a builder that forgets to enter
/// its group RED instead of silently opaque.
fn run_op_miss(c_op: f64, p_op: f32) -> Option<String> {
    ((c_op - p_op as f64).abs() > PAINT_ALPHA).then(|| format!("run opacity {c_op} vs port {p_op}"))
}

/// Every paint attribute that disagrees, as `(field, detail)` — one issue per field per box.
fn paint_fields(c: &CapPaint, p: &BoxPaint) -> Vec<(&'static str, String)> {
    let mut out = Vec::new();
    // FX26q — ITEM OPACITY, the attribute the capture has always carried and the gate never read.
    // It is an alpha multiplier on the item's whole paint, so a delta of D moves every composite
    // channel by at most D — the same 1/255 bar `PAINT_ALPHA` uses for an alpha channel, with the
    // capture's own CSS values on both sides (`.95` / `.78` are exact decimals, the port stores f32).
    if (c.op - p.op as f64).abs() > PAINT_ALPHA {
        out.push(("op", format!("opacity {} vs port {}", c.op, p.op)));
    }
    if over(c.bg, p.bg) {
        out.push(("bg", format!("fill {:?} vs port {:?}", c.bg, p.bg)));
    }
    // background-image: "the capture says null" is the row-1 class — a gradient the reference does
    // not have. The reverse (a flattened painter) is the same comparison from the other side.
    let cap_layers: Vec<String> = c.bgi.as_deref().map(split_top).unwrap_or_default().into_iter().filter(|l| l != "none" && !l.is_empty()).collect();
    if cap_layers.len() != p.bgi.len() {
        out.push(("bgi", match c.bgi.as_deref() {
            None => format!("paints {} background-image layer(s) where the capture has none: {:?}", p.bgi.len(), p.bgi),
            Some(s) => format!("{} capture layer(s) {s:?} vs {} port layer(s) {:?}", cap_layers.len(), p.bgi.len(), p.bgi),
        }));
    } else {
        for (i, layer) in cap_layers.iter().enumerate() {
            // FX26o: the layer is compared as (AXIS, stops in axis order) — a painter that rasters
            // the right colours down the wrong axis, or the wrong way round, is RED here.
            match (&p.bgi[i], gradient_layer(layer)) {
                (None, _) => out.push(("bgi", format!("layer {i} unhandled by the painter: {layer:?}"))),
                (Some(_), None) => out.push(("bgi", format!("layer {i} is a direction the engine cannot raster, but the port paints it: {layer:?}"))),
                (Some(g), Some((axis, cap_stops))) => {
                    let bad = g.axis != axis || cap_stops.len() != g.stops.len() || cap_stops.iter().zip(&g.stops).any(|(a, b)| over(*a, *b));
                    if bad { out.push(("bgi", format!("layer {i} {axis:?} {cap_stops:?} vs port {:?} {:?}", g.axis, g.stops))); }
                }
            }
        }
    }
    // box-shadow: "null == no shadow item may cover that band" (audit row 1's other half).
    let cap_sh = c.sh.as_deref().map(parse_cap_shadows).unwrap_or_default();
    if cap_sh.len() != p.shadows.len() {
        out.push(("sh", match c.sh.as_deref() {
            None => format!("paints {} shadow item(s) the capture does not have: {:?}", p.shadows.len(), p.shadows),
            Some(s) => format!("{s:?} vs {} port shadow(s) {:?}", p.shadows.len(), p.shadows),
        }));
    } else {
        for (i, (inset, col, g)) in cap_sh.iter().enumerate() {
            let (pinset, pcol, pg) = p.shadows[i];
            if *inset != pinset || over(*col, pcol) || (0..4).any(|k| (g[k] - pg[k] as f64).abs() > PAINT_PX) {
                out.push(("sh", format!("shadow {i} ({inset}, {col:?}, {g:?}) vs port ({pinset}, {pcol:?}, {pg:?})")));
                break;
            }
        }
    }
    // border ring: width AND painted sides in one issue (the same CSS rule owns both).
    let mut bd = Vec::new();
    for i in 0..4 {
        if (c.bw[i] - p.bw[i] as f64).abs() > PAINT_PX { bd.push(format!("{} width {} vs {}", SIDES[i], c.bw[i], p.bw[i])); }
        if c.bs_on[i] != p.bs_on[i] { bd.push(format!("{} style {} vs {}", SIDES[i], if c.bs_on[i] { "on" } else { "off" }, if p.bs_on[i] { "on" } else { "off" })); }
    }
    if !bd.is_empty() { out.push(("bd", bd.join("; "))); }
    // border colour: only where BOTH sides agree a border paints (an off side has no colour).
    let mut bc = Vec::new();
    for i in 0..4 {
        if c.bs_on[i] && p.bs_on[i] && over(c.bc[i], p.bc[i]) {
            bc.push(format!("{} {:?} vs port {:?}", SIDES[i], c.bc[i], p.bc[i]));
        }
    }
    if !bc.is_empty() { out.push(("bc", bc.join("; "))); }
    for i in 0..4 {
        if (c.rad[i] - p.rad[i] as f64).abs() > PAINT_PX {
            out.push(("rad", format!("corners {:?} vs port {:?}", c.rad, p.rad)));
            break;
        }
    }
    out
}

// ---- What a paint miss may name, and WHY (one line per cause; each names the file it needs) ----
const C_FILL_MIX: &str = "fill-mix";    // accent/tone-mixed pills + badges: the page builders
const C_FILL_FIELD: &str = "fill-field";    // `.oskfield` fill: `scene_build/control_set_ui.rs`, `control_hscedit.rs`
const C_RAD: &str = "radius";    // corner radii: the page builders (`control_pin.rs` = sm 10 px)

/// Cause tag -> (what the capture proves, the file that owns it). Every tag a row uses must be
/// here; `a_paint_known_open_row_is_not_stale` checks that, so a row cannot be added causeless.
const C_TIER_FILL: &str = "tier-fill";
const C_DIMMER_AA: &str = "dimmer-aa";
const C_TILE_RADIUS: &str = "tile-radius";
const C_MORE_STRIP: &str = "more-strip";
const PAINT_CAUSES: [(&str, &str); 7] = [
    (C_TIER_FILL, "the BALANCED tier fills: `.actiongroup` takes `--ctrl-fill-quiet` and `.cbtn.actionbtn` takes `--ctrl-fill` (plus `--ctrl-accent-bg`/`--ctrl-danger-bg` for the `.on`/`.danger` variants), while the lite tier's uniform override (`lite-performance.css:33-50`) swaps the pair on both. The port paints the LITE pair at every tier, so a compact-viewport (balanced-profile) page trades the card-frame and button fills. Geometry is unaffected and every box in these units matches; the fix is to gate the paint pair on `lite_tier` (`scene_build/control_disp_ui.rs`, `group_w` + `act_button`)."),
    (C_FILL_MIX, "tone/status pills and badges are an accent/tone `color-mix` at .1225-.2005 alpha (`.healthpill`, `.calbadge`, `.weatherhealthrow`, `.calhealthtop`, `.people-state`); the port paints `--ctrl-fill` or the on-fill instead. The page builders."),
    (C_FILL_FIELD, "`.oskfield` is `--ctrl-fill` (255,255,255,.024) in the capture; the port paints 18,22,25 opaque. `scene_build/control_set_ui.rs` / `control_hscedit.rs`."),
    (C_DIMMER_AA, "FX96 item 1: `--dimmer` was `#5A5A62` — 2.78:1 on the composited card fill, under WCAG AA — and is lifted to `#7D7D85` (4.65:1) for every theme whose dimmer fails the floor. 200-odd runs in 30 classes carry it; the console reads `--dimmer` from ONE token (`scene_build/control_shell_tokens.rs::aa_dimmer`), which is why the row is scoped by capture COLOUR rather than by owner."),
    (C_TILE_RADIUS, "FX96 item 2: the Device-status tiles take `--ctrl-radius-sm` (10) instead of the console's only 8 px corner. `scene_build/control_overview.rs::stat_tile`."),
    (C_MORE_STRIP, "FX96 item 12: `details.ctrlstatus-more` is a footer strip — no fill, no ring but a 1 px top rule, no radius — instead of a card inside the card. `scene_build/control_overview.rs::more_card`."),
    (C_RAD, "corner radii disagree with the capture: `.pinbtn` 10 vs 14 (`--ctrl-radius-sm:10px`, `tokens.css:18`, wins at `layout.css:178`), `.stat` 14 vs 11/8, `.actionitem` 14 vs 12, `.actionbadge`/`.calbadge` 999 vs 0/10, `.healthpill` 14 vs 10, `.backupitem` 14 vs 12, `.visualchoice` 10 vs 12, `.calmanager-dot` 50 vs 999, `table` 0 vs 12. The page builders."),
];

/// A documented paint delta: `(field, scene, viewport, owner suffix, exact?, capture rows, cause)`.
///
/// `exact` = the owner key must END with the suffix (a single box); otherwise any owner CONTAINING
/// it (a class family — the same `contains` granularity `KNOWN_OPEN` uses). `rows` is the number of
/// capture rows that miss TODAY: `a_paint_known_open_row_is_not_stale` re-derives it, so a row that
/// starts passing (or starts excusing one more row) REDs and must be updated — an exemption can
/// only ever shrink, and it can never quietly grow.
///
/// This table is deliberately SEPARATE from [`KNOWN_OPEN`]: a paint delta must never excuse a
/// geometry or glyph-position miss (and vice versa), which one shared table would.
struct PaintRow {
    field: &'static str,
    scene: &'static str,
    wh: &'static str,
    suffix: &'static str,
    exact: bool,
    rows: usize,
    /// An owner-independent EXEMPTION BY CAPTURE COLOUR: a row may excuse every run whose capture
    /// ink is this exact rgb(), which is how a TOKEN change (one `--dimmer` value behind 200 runs
    /// in 30 classes) is recorded as one row instead of thirty. A run whose capture ink differs by
    /// even one channel is still compared.
    tint: Option<[f64; 4]>,
    cause: &'static str,
}

/// FX90 — the BALANCED tier's fill swap is FIXED (`cbtn_paint` / `container_paint` take the tier),
/// so this table is EMPTY and every capture row in every unit is compared with no exemption. The
/// `tier-fill` cause above stays documented: it is what a re-divergence would be named against.
/// FX96 — every row below is an OWNER-APPROVED 2.0.0 look change (the FX90 Control cleanup
/// §4, items 1/2/12), each with the number of capture rows it excuses today.
const PAINT_KNOWN_OPEN: [PaintRow; 5] = [
    PaintRow {
        // OT6: 196 after the Performance-profile card's six `--dimmer` runs retired with the card.
        // FX108: 172 — the closed more strip's 11 tiles + their runs no longer paint.
        field: "ink", scene: "*", wh: "*", suffix: "", exact: false, rows: 172,
        tint: Some([90.0, 90.0, 98.0, 1.0]),
        // Scoped by the exact capture COLOUR: the token's runs and nothing else.
        cause: C_DIMMER_AA,
    },
    PaintRow {
        // FX108: 20 — the 11 more-strip tiles stopped painting when the closed strip lays no body
        // (the status groups' own tiles keep their radius rows).
        field: "rad", scene: "*", wh: "*", suffix: "div.stat.unknown[", exact: false, rows: 20,
        tint: None,
        cause: C_TILE_RADIUS,
    },
    PaintRow {
        field: "rad", scene: "*", wh: "*", suffix: "details.ctrlstatus-more[0]", exact: true, rows: 1,
        tint: None,
        cause: C_MORE_STRIP,
    },
    PaintRow {
        field: "bg", scene: "*", wh: "*", suffix: "details.ctrlstatus-more[0]", exact: true, rows: 1,
        tint: None,
        cause: C_MORE_STRIP,
    },
    PaintRow {
        field: "bd", scene: "*", wh: "*", suffix: "details.ctrlstatus-more[0]", exact: true, rows: 1,
        tint: None,
        cause: C_MORE_STRIP,
    },
];

fn paint_row_of(u: &Unit, field: &str, o: &str, ink: Option<[f64; 4]>) -> Option<usize> {
    PAINT_KNOWN_OPEN.iter().position(|r| {
        r.field == field
            && (r.scene == "*" || r.scene == u.scene)
            && (r.wh == "*" || r.wh == u.wh)
            && if r.exact { o.ends_with(r.suffix) } else { o.contains(r.suffix) }
            && match r.tint {
                None => true,
                Some(t) => ink.is_some_and(|c| (0..4).all(|i| (t[i] - c[i]).abs() <= PAINT_RGB)),
            }
    })
}

/// Every box the port paints under a `#ctrl` owner key, with its full paint.
fn port_paint(b: &dashgo_kiosk::scene_build::control::ControlBuild) -> Vec<(String, dashgo_kiosk::scene_build::BoxPaint)> {
    dashgo_kiosk::scene_build::box_paint_full(&control_unit::built_scene(b))
}

#[derive(Default)]
struct PaintStats {
    boxes: usize,
    runs: usize,
    cap_bgi: usize,
    port_bgi: usize,
    cap_sh: usize,
    port_sh: usize,
    worst_bg: f64,
    worst_ink: f64,
}

/// Compare every paint attribute of every box/run in every unit. Returns the unexcused report, the
/// per-row hit counts and the coverage stats.
fn paint_sweep(rp: &mut dashgo_kiosk::render::Replay) -> (Vec<String>, Vec<usize>, PaintStats) {
    let (mut report, mut hit, mut st) = (Vec::new(), vec![0usize; PAINT_KNOWN_OPEN.len()], PaintStats::default());
    for u in UNITS.iter() {
        let (b, cap) = build_unit(u, rp);
        let paints = port_paint(&b);
        for it in cap["items"].as_array().into_iter().flatten() {
            let Some(o) = it["owner"].as_str() else { continue };
            if !o.contains("#ctrl") { continue; }
            match it["k"].as_str() {
                Some("t") => {
                    let Some(c) = it["c"].as_str().map(parse_css_color) else { continue };
                    let Some(pitem) = b.items.iter().find(|i| i.owner.as_deref() == Some(o)) else { continue };
                    let Some(p) = pitem.color() else { continue };
                    st.runs += 1;
                    if over(c, p) {
                        match paint_row_of(u, "ink", o, Some(c)) {
                            Some(i) => hit[i] += 1,
                            None => report.push(format!("PAINT ink {}@{} {} -> {:?} vs port {:?}", u.scene, u.wh, tail(o, 84), c, p)),
                        }
                    } else { st.worst_ink = st.worst_ink.max(chan_delta(c, p)); }
                    // FX26s — the run's ITEM OPACITY. The capture records the EFFECTIVE product of
                    // the ancestor chain (`effOpacity`, `tools/capture/scene_dump.js:38`), so a run
                    // inside `.people-archived-group` `.86` × `.people-state.archived` `.72` reads
                    // .6192; `Item.op` must carry exactly that number (`scene_build::text_ops`).
                    if let Some(detail) = run_op_miss(it["op"].as_f64().unwrap_or(1.0), pitem.opacity()) {
                        match paint_row_of(u, "op", o, None) {
                            Some(i) => hit[i] += 1,
                            None => report.push(format!("PAINT op {}@{} {} -> {detail}", u.scene, u.wh, tail(o, 92))),
                        }
                    }
                }
                Some("b") => {
                    // FX26d: a closed card's body is laid out by WebKit and NOT painted by the port.
                    if closed_body(u, o) { continue; }
                    let Some((_, p)) = paints.iter().find(|(k, _)| k == o) else { continue };
                    st.boxes += 1;
                    let c = cap_paint(it);
                    if c.bgi.as_deref().is_some_and(|s| s != "none") { st.cap_bgi += 1; }
                    if c.sh.is_some() { st.cap_sh += 1; }
                    if !p.bgi.is_empty() { st.port_bgi += 1; }
                    if !p.shadows.is_empty() { st.port_sh += 1; }
                    let fields = paint_fields(&c, p);
                    if !fields.iter().any(|(f, _)| *f == "bg") { st.worst_bg = st.worst_bg.max(chan_delta(c.bg, p.bg)); }
                    for (field, detail) in fields {
                        match paint_row_of(u, field, o, None) {
                            Some(i) => hit[i] += 1,
                            None => report.push(format!("PAINT {field} {}@{} {} -> {detail}", u.scene, u.wh, tail(o, 92))),
                        }
                    }
                }
                _ => {}
            }
        }
    }
    (report, hit, st)
}

/// THE PAINT GATE: every box and every run the geometry gate compares must ALSO match the paint
/// the capture recorded (`bg`, `bgi`, `sh`, `bw`/`bs`/`bc`, `rad`, run ink `c`). A miss that is not
/// named in [`PAINT_KNOWN_OPEN`] fails, and the report prints the owner key so the finding is
/// actionable without a debugger.
#[test]
fn every_console_box_paints_what_the_capture_records() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let (report, _hit, st) = paint_sweep(&mut rp);
    for l in &report { eprintln!("{l}"); }
    assert!(report.is_empty(), "{} paint rows disagree with the capture (see the list above)", report.len());
    // Non-vacuity: both sides really carry gradients and shadows somewhere, and the volume of
    // compared rows is the whole console (a filter that matched nothing would pass silently).
    assert!(st.boxes >= 700, "non-vacuity: only {} boxes compared for paint", st.boxes);
    assert!(st.runs >= 1000, "non-vacuity: only {} runs compared for ink", st.runs);
    assert!(st.cap_bgi >= 16, "non-vacuity: the captures carry {} background-image boxes", st.cap_bgi);
    // FX26j: the console paints no background-image except the theme preview's own recorded ramps.
    // FX26j's witness was `port_bgi == 0`, because the only gradient anywhere was PANEL_IMAGE — dead
    // CSS at both tiers (`theme-weather.css:12-17` resets `background-image` through the shorthand).
    // FX26o then gave `span.tpbar`/`span.tpchip` their `linear-gradient(90deg, …)` back, so the exact
    // witness is now `port_bgi == cap_bgi`: every gradient box the capture carries is painted and
    // NOTHING ELSE is, which still REDs the moment the panel gradient is re-painted (the mutation
    // test below also pins the panel directly).
    assert_eq!(st.port_bgi, st.cap_bgi, "the port paints {} background-image box(es); the capture carries {}", st.port_bgi, st.cap_bgi);
    assert!(st.cap_sh >= 17 && st.port_sh >= 16, "non-vacuity: capture shadows {} / port shadows {}", st.cap_sh, st.port_sh);
    // The bars are only meaningful if matching rows really are inside them.
    assert!(st.worst_bg <= PAINT_RGB && st.worst_ink <= PAINT_RGB, "a passing row is outside the derived bar: bg {:.3}, ink {:.3}", st.worst_bg, st.worst_ink);
    eprintln!(
        "paint: {} boxes / {} runs compared (worst fill {:.3}/255, worst ink {:.3}/255); gradients {}/{} capture/port, shadows {}/{}; {} named deltas",
        st.boxes, st.runs, st.worst_bg, st.worst_ink, st.cap_bgi, st.port_bgi, st.cap_sh, st.port_sh, PAINT_KNOWN_OPEN.len()
    );
}

/// Every [`PAINT_KNOWN_OPEN`] row is a CHECKED claim: it must excuse exactly the number of capture
/// rows it records. One more (a new divergence) and one fewer (a fixed one) both RED — so a
/// documented delta can never grow silently, and a fixed one must be deleted from the table.
#[test]
fn a_paint_known_open_row_is_not_stale() {
    let Some(rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS not set (rig-only control gate)");
        return;
    };
    let mut rp = rp.borrow_mut();
    let (report, hit, _st) = paint_sweep(&mut rp);
    // The sweep must not RED for another reason: a row count is only meaningful over a stable tree.
    assert!(report.is_empty(), "the paint gate has {} unnamed misses — fix or name them first", report.len());
    let mut bad = Vec::new();
    for (i, r) in PAINT_KNOWN_OPEN.iter().enumerate() {
        if hit[i] != r.rows {
            bad.push(format!(
                "{} {}@{} {}{} -> {} rows today, table says {} ({})",
                r.field, r.scene, r.wh, if r.exact { "=" } else { "~" }, r.suffix, hit[i], r.rows, r.cause
            ));
        }
        assert!(PAINT_CAUSES.iter().any(|(c, _)| *c == r.cause), "row {} names an undocumented cause {:?}", r.suffix, r.cause);
    }
    for l in &bad { eprintln!("STALE {l}"); }
    assert!(bad.is_empty(), "{} PAINT_KNOWN_OPEN rows are stale (update the counts, or delete the row if it now passes)", bad.len());
    let excused: usize = hit.iter().sum();
    eprintln!("paint: {} named deltas excusing {excused} capture rows", PAINT_KNOWN_OPEN.len());
    // The floor is the size of the table, not a page-size proxy: the 200 rows this used to demand
    // were the retired `fill-mix`/`fill-field`/`radius`/theme-preview rows. An empty table cannot
    // pass silently either — every count above is re-derived from the sweep, and
    // `every_console_box_paints_what_the_capture_records` floors the boxes/runs actually compared.
    // With the table empty at this tip there are no excused rows to floor. Non-vacuity is witnessed
    // elsewhere, and harder than this number ever was: the sweep floors (830 boxes / 1180 runs /
    // gradients 16/16 == port / shadows 17+/23+), and
    // `the_paint_gate_is_not_vacuous_three_mutations_must_fail` proves the comparison bites.
}

/// The first capture box whose owner key ends with `suffix`.
fn find_cap_box<'a>(cap: &'a Value, suffix: &str) -> &'a Value {
    cap["items"].as_array().into_iter().flatten()
        .find(|it| it["k"].as_str() == Some("b") && it["owner"].as_str().is_some_and(|o| o.ends_with(suffix)))
        .unwrap_or_else(|| panic!("no capture box ending in {suffix}"))
}

/// FX26h NON-VACUITY — three mutations, plus the parser pins they need:
///
/// (i)   a SHADOW painted where the capture records none (`sh: null`) — row 1's halo class. On the
///       live tree the panel must now MATCH both tiers exactly (FX26b removed the lite halo, FX26j
///       removed the dead gradient), so the mutation is made on the 1024x600 panel (where the
///       capture really carries the shadow): delete `sh` and the comparison must report `sh` for
///       that owner;
/// (ii)  a FLATTENED gradient: a capture-carried gradient that matches passes, and clearing the
///       painter's layers fails — the gate cannot be satisfied by painting no gradients at all;
/// (iii) a BORDER WIDTH bump 1 -> 2 px on the panel, which must fail on `bd`;
/// (iv)  FX26q's ITEM OPACITY on a box: a capture row read at 1.0 and a port at 1.0 both RED;
/// (v)   FX26s' ITEM OPACITY on a TEXT RUN, on the NESTED chain the capture proves
///       (`.86` x `.72` = .6192): the composed leaf passes, and a port that entered only ONE of the
///       two groups (or neither) REDs — so `run_op_miss` cannot be satisfied by a restated product.
#[test]
fn the_paint_gate_is_not_vacuous_three_mutations_must_fail() {
    let Some(rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = rp.borrow_mut();

    // --- the two serializations the parser has to survive, taken verbatim from the captures ---
    assert_eq!(
        parse_cap_shadows("rgba(0, 0, 0, 0.52) 0px 18px 55px 0px"),
        vec![(false, [0.0, 0.0, 0.0, 0.52], [0.0, 18.0, 55.0, 0.0])],
        "outer-shadow serialization"
    );
    assert_eq!(
        parse_cap_shadows("rgb(255, 228, 95) 0px 0px 0px 2px inset"),
        vec![(true, [255.0, 228.0, 95.0, 1.0], [0.0, 0.0, 0.0, 2.0])],
        "inset ring serialization"
    );

    // --- (i-a) the panel is CLEAN on the live tree: FX26b's four rows (the panel's `bgi` + `sh`)
    //     are gone from the table, so a panel miss is now UNNAMED and fails the gate outright:
    //     re-painting `PANEL_IMAGE` (dead CSS at both tiers, FX26j) or dropping the 55 px halo REDs
    //     right here instead of being excused. Under OT6 both units are BALANCED witnesses (the
    //     1920x1080 `_base` twin and the 1024x600 capture) and BOTH carry the halo.
    for u in [&UNITS[0], UNITS.iter().find(|u| u.wh == "1024x600").expect("the 1024x600 unit")] {
        let (b, cap) = build_unit(u, &mut rp);
        let paints = port_paint(&b);
        let panel = find_cap_box(&cap, "div#ctrlpanel[0]");
        let owner = panel["owner"].as_str().unwrap();
        let pp = paints.iter().find(|(k, _)| k == owner).map(|(_, p)| p).expect("the port paints the panel");
        let f = paint_fields(&cap_paint(panel), pp);
        assert!(f.is_empty(), "{}@{} panel ({owner}) must paint exactly the capture (FX26j): {f:?}", u.scene, u.wh);
        // Non-vacuity for the clean row: the capture really carries the panel's own 1 px border ring
        // on all four sides, and its shadow is exactly what the tier says (none under Lite, the
        // balanced capture's 55 px halo) — so the pair above is not two empty boxes.
        let cap_panel = cap_paint(panel);
        assert_eq!(cap_panel.bw, [1.0, 1.0, 1.0, 1.0], "{}@{}: the capture's panel border", u.scene, u.wh);
        assert!(cap_panel.sh.is_some(), "{}@{}: the BALANCED capture carries the panel's 55 px halo", u.scene, u.wh);
    }

    // --- (i-b) / (iii) the 1024x600 panel: the mutation target the shadow gate has always used,
    //     and whose 1 px border both sides paint. The mutation direction follows the painter's
    //     state. (Since OT6 the 1920x1080 witness carries the same halo — see (i-a).)
    let u600 = UNITS.iter().find(|u| u.wh == "1024x600").expect("the 1024x600 unit");
    let (b600, cap600) = build_unit(u600, &mut rp);
    let p600 = port_paint(&b600);
    let panel = find_cap_box(&cap600, "div#ctrlpanel[0]");
    let owner = panel["owner"].as_str().unwrap();
    let pp = p600.iter().find(|(k, _)| k == owner).map(|(_, p)| p).expect("the port paints the 1024x600 panel");
    let base = cap_paint(panel);
    assert!(base.sh.is_some(), "the 1024x600 capture carries the panel shadow");
    let shadow_msg: String;
    if pp.shadows.is_empty() {
        // the painter draws no shadow at all: the capture's shadow must RED.
        let f = paint_fields(&base, pp);
        let sh = f.iter().find(|(f, _)| *f == "sh").unwrap_or_else(|| panic!("a capture shadow the painter omits must be RED: {f:?}"));
        shadow_msg = sh.1.clone();
    } else {
        assert!(paint_fields(&base, pp).iter().all(|(f, _)| *f != "sh"), "a shadow that MATCHES the capture must PASS");
        // paint a shadow the capture does not have (row 1's halo class) -> `sh`, on that exact owner.
        let mut m1 = cap_paint(panel);
        m1.sh = None;
        let f1 = paint_fields(&m1, pp);
        let sh = f1.iter().find(|(f, _)| *f == "sh").unwrap_or_else(|| panic!("shadow mutation INERT: {f1:?}"));
        assert!(owner.ends_with("div#ctrlpanel[0]") && sh.1.contains("shadow"), "the shadow mutation must name the row-1 owner: {owner} / {}", sh.1);
        shadow_msg = sh.1.clone();
    }

    // (ii) a flattened gradient: matching stops pass, cleared layers fail. FX26o: the preview bar
    //      is `linear-gradient(90deg, accent, today)` (`control-theme-actions-lite.css:23`), so the
    //      gate now knows its DIRECTION too — a flattened layer, a swapped stop pair and a vertical
    //      raster of the same colours must all be RED.
    let ct = UNITS.iter().find(|u| u.scene == "controltheme").expect("the Control theme unit");
    let (_, capt) = build_unit(ct, &mut rp);
    let bar = find_cap_box(&capt, "span.tpbar[0]");
    let cb = cap_paint(bar);
    let (axis, stops) = gradient_layer(cb.bgi.as_deref().expect("the capture carries the preview gradient"))
        .expect("the preview bar is an axis-aligned ramp");
    assert_eq!(axis, Axis::Right, "the preview bar runs left→right");
    assert_eq!(stops.len(), 2, "the preview bar is a two-stop gradient");
    let f32s = |a: [f64; 4]| [a[0] as f32, a[1] as f32, a[2] as f32, a[3] as f32];
    let layer = |stops: &[[f64; 4]], axis: Axis| Some(dashgo_kiosk::render::Grad::new(stops.iter().copied().map(f32s).collect(), axis));
    let mk = |bgi: Vec<Option<dashgo_kiosk::render::Grad>>| dashgo_kiosk::scene_build::BoxPaint {
        op: cb.op as f32,
        bg: f32s(cb.bg),
        bgi,
        shadows: cb.sh.as_deref().map(parse_cap_shadows).unwrap_or_default().into_iter().map(|(i, c, g)| (i, f32s(c), f32s(g))).collect(),
        bw: cb.bw.map(|v| v as f32),
        bs_on: cb.bs_on,
        bc: cb.bc.map(|s| f32s(s)),
        rad: cb.rad.map(|v| v as f32),
    };
    let grad = mk(vec![layer(&stops, axis)]);
    assert!(paint_fields(&cb, &grad).is_empty(), "a painter that draws the capture's gradient must PASS: {:?}", paint_fields(&cb, &grad));
    let flat = mk(Vec::new());
    assert!(paint_fields(&cb, &flat).iter().any(|(f, _)| *f == "bgi"), "gradient mutation INERT: the flattened bar must be RED");
    let swapped: Vec<[f64; 4]> = stops.iter().rev().copied().collect();
    let swapped = mk(vec![layer(&swapped, axis)]);
    assert!(paint_fields(&cb, &swapped).iter().any(|(f, _)| *f == "bgi"), "stop-order mutation INERT: a reversed ramp must be RED");
    let vertical = mk(vec![layer(&stops, Axis::Down)]);
    assert!(paint_fields(&cb, &vertical).iter().any(|(f, _)| *f == "bgi"), "axis mutation INERT: a vertical raster of a 90deg ramp must be RED");

    // (iv) FX26q — ITEM OPACITY. `.themepreview .tpbar{…;opacity:.95}` (`control-theme-actions-lite.css:23`):
    //      the capture records the bar at .95 and the port must paint it at .95. Both directions must
    //      RED, because the gate has to bite on the delta it landed on (a port that hardcodes
    //      `opacity:1.0`, the pre-FX26q `control_style::style()` literal, and a capture row read at
    //      1.0 — the mutation a reader would use to silence it).
    assert!((cb.op - 0.95).abs() < 1e-6, "the capture records the theme-preview bar at .95, got {}", cb.op);
    let at_op = |op: f32| { let mut p = mk(vec![layer(&stops, axis)]); p.op = op; p };
    let f_op = paint_fields(&cb, &at_op(1.0));
    let op_row = f_op.iter().find(|(f, _)| *f == "op").unwrap_or_else(|| panic!("opacity mutation INERT: a bar painted at 1.0 must be RED: {f_op:?}"));
    assert!(op_row.1.contains("opacity 0.95 vs port 1"), "opacity mutation detail: {}", op_row.1);
    let mut cap_op = cap_paint(bar);
    cap_op.op = 1.0;
    assert!(paint_fields(&cap_op, &at_op(cb.op as f32)).iter().any(|(f, _)| *f == "op"), "opacity mutation INERT in the capture direction");

    // (v) FX26s — a TEXT RUN's group opacity, both directions, on the nested chain the capture
    //     proves: `.people-archived-group{opacity:.86}` (`people.css:25`) x
    //     `.people-state.archived{opacity:.72}` (`people.css:19`) = the .6192 the capture records.
    //     Entering only the outer group, only the inner one, or neither must RED — that is the
    //     COMPOSITION this chunk is about — and the composed leaf must PASS.
    let up = UNITS.iter().find(|u| u.scene == "controlsetpeople").expect("the People card unit");
    let (_, cp) = build_unit(up, &mut rp);
    let leaf = cp["items"].as_array().into_iter().flatten()
        .find(|it| it["owner"].as_str().is_some_and(|o| o.ends_with("span.people-state.archived[0]~t0")))
        .expect("the capture records the archived pill's run");
    let cap_op = leaf["op"].as_f64().expect("the capture records the run's op");
    assert!((cap_op - 0.6192).abs() < 1e-9, "the archived pill's run is .86 x .72, got {cap_op}");
    assert!(run_op_miss(cap_op, 0.72f32 * 0.86f32).is_none(), "the COMPOSED leaf must PASS: {:?}", run_op_miss(cap_op, 0.72 * 0.86));
    for partial in [0.86f32, 0.72f32, 1.0f32] {
        let d = run_op_miss(cap_op, partial).unwrap_or_else(|| panic!("run-opacity mutation INERT at {partial}: a port that skipped a group must RED"));
        assert!(d.contains("run opacity 0.6192"), "run-op mutation detail: {d}");
    }
    eprintln!("run-op mutation bites: capture {cap_op} vs .86/.72/1.0 all RED; composed {} PASS", 0.72f32 * 0.86f32);

    // (iii) a border width bump 1 -> 2 px on the panel.
    let mut m3 = cap_paint(panel);
    assert_eq!(m3.bw[0], 1.0, "the panel's border is 1 px in the capture");
    m3.bw[0] = 2.0;
    let f3 = paint_fields(&m3, pp);
    let bd = f3.iter().find(|(f, _)| *f == "bd").unwrap_or_else(|| panic!("border mutation INERT: {f3:?}"));
    assert!(bd.1.contains("top width 2 vs 1"), "border mutation detail: {}", bd.1);
    eprintln!("mutations bite: shadow ({shadow_msg}), gradient ({}), border ({})", paint_fields(&cb, &flat)[0].1, bd.1);
}

/// FX26q — the `.95` bar is a PIXEL fact, not just a style row. Paint the theme-preview unit twice,
/// once as the builder now emits it and once with every `span.tpbar` item forced back to op 1.0
/// (`Item::with_op`, the animated variant), and every differing pixel must sit INSIDE a bar rect:
/// that is the chunk's claim ("stops derived, the change is confined to the bar rect") turned into a
/// gate, and it also yields the exact count of pixels the opacity moved.
///
/// Why the engine's per-item alpha is the right model HERE (and the test is not circular): the bar
/// paints exactly one primitive — its `background` shorthand resets `background-color` to
/// transparent (`control-theme-actions-lite.css:23`, which the capture records as `bg: rgba(0,0,0,0)`
/// + `bgi: linear-gradient(90deg, …)`), its border width is 0, it carries no shadow — so there is no
/// second layer for a group composite to fold differently. `paint_box` folds `op` into the gradient
/// stops (`render/boxes.rs:63`), which is the same arithmetic as a group layer at .95 over the tile.
#[test]
fn the_tpbar_opacity_moves_pixels_inside_the_bar_rect_only() {
    let Some(_rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = _rp.borrow_mut();
    let ct = UNITS.iter().find(|u| u.scene == "controltheme").expect("the Control theme unit");
    let (b, _cap) = build_unit(ct, &mut rp);
    let sc = control_unit::built_scene(&b);
    let bars: Vec<[f32; 4]> = dashgo_kiosk::scene_build::box_items(&sc).into_iter()
        .filter(|(o, _)| o.ends_with("span.tpbar[0]")).map(|(_, r)| r).collect();
    assert_eq!(bars.len(), 8, "the theme preview paints 8 bars (3 groups x 3+3+2 tiles): {bars:?}");
    // The bars really carry the capture's .95 — the gate's own claim, restated on the display list.
    let ops: Vec<f32> = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(|o| o.ends_with("span.tpbar[0]")))
        .map(|it| it.opacity()).collect();
    assert_eq!(ops.len(), 8);
    assert!(ops.iter().all(|o| (o - 0.95).abs() < 1e-6), "every bar is .95: {ops:?}");

    let muted = sc.with_items(sc.items.iter().map(|it| {
        if it.owner.as_deref().is_some_and(|o| o.ends_with("span.tpbar[0]")) {
            std::sync::Arc::new(it.with_op(1.0))
        } else { std::sync::Arc::clone(it) }
    }).collect());
    rp.paint(&sc);
    let live: Vec<u8> = rp.pm.data().to_vec();
    rp.paint(&muted);
    let flat: Vec<u8> = rp.pm.data().to_vec();
    assert_eq!(live.len(), flat.len());

    let (w, mut changed, mut outside, mut area) = (rp.pm.width() as usize, 0usize, Vec::new(), 0f32);
    for (i, (a, b)) in live.chunks_exact(4).zip(flat.chunks_exact(4)).enumerate() {
        if a == b { continue; }
        changed += 1;
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let inside = bars.iter().any(|r| {
            let (x0, y0, x1, y1) = (r[0].round(), r[1].round(), (r[0] + r[2]).round(), (r[1] + r[3]).round());
            x >= x0 - 1.0 && x < x1 + 1.0 && y >= y0 - 1.0 && y < y1 + 1.0
        });
        if !inside { outside.push((x, y)); }
    }
    for r in &bars { area += (r[2] + 1.0) * (r[3] + 1.0); }
    assert!(outside.is_empty(), "{} pixel(s) moved OUTSIDE the bars, e.g. {:?} ({changed} inside)", outside.len(), &outside[..outside.len().min(8)]);
    assert!(changed > 0, "the .95 opacity moved NO pixels — the bar is not being painted opaque-first?");
    assert!((changed as f32) <= area, "{changed} changed pixels exceed the bars' own area {area:.0}");
    eprintln!("opacity pixels: {changed} changed, all inside {} bar rect(s) (area bound {area:.0} px); bar ink at .95", bars.len());
}


// ============================================================================================
// FX26s — GROUP OPACITY ON TEXT RUNS: the four documented builders, each with its own pixel gate.
// ============================================================================================
//
// FX26q put item opacity on boxes and shipped `.tpbar` .95; it left FOUR builders open because a CSS
// group opacity that lands on TEXT had no read model. The read model now composes (see
// `scene_build/opgroup.rs`): a builder enters the group, every item it pushes carries the product,
// and `scene_build::text_ops` reads the run's number back off the display list. These tests are the
// PIXEL half — each one paints its unit twice, once as built and once with the group's items forced
// back to op 1.0, and requires every differing pixel to sit inside those items' own bboxes, so the
// claim "the change is confined to the rule's own subtree" is a gate and not a comment.

/// One opt-in's pixel witness: `(changed px, distinct ops seen, items in the group)`.
///
/// `needle` selects the GROUP's items by owner key (the rule's own subtree), `want` is the op set the
/// capture records for it — asserted first, so a builder that stops entering the group REDs here
/// instead of silently painting the difference into the frame.
fn group_op_pixels(rp: &mut dashgo_kiosk::render::Replay, u: &Unit, needle: &str, want: &[f32]) -> (usize, Vec<f32>, usize) {
    let (b, _cap) = build_unit(u, rp);
    let sc = control_unit::built_scene(&b);
    let hit = |o: &str| o.contains(needle);
    let sel: Vec<_> = sc.items.iter().filter(|it| it.owner.as_deref().is_some_and(hit)).collect();
    assert!(!sel.is_empty(), "{}@{}: no painted item matches {needle:?}", u.scene, u.wh);
    let mut ops: Vec<f32> = sel.iter().map(|it| it.opacity()).collect();
    ops.sort_by(|a, b| a.partial_cmp(b).expect("finite op"));
    ops.dedup();
    let mut w: Vec<f32> = want.to_vec();
    w.sort_by(|a, b| a.partial_cmp(b).expect("finite op"));
    w.dedup();
    assert_eq!(ops.len(), w.len(), "{}@{}: the group paints at {ops:?}, the capture says {w:?}", u.scene, u.wh);
    for (a, e) in ops.iter().zip(&w) { assert!((a - e).abs() < 1e-6, "{}@{}: group op {a} vs capture {e}", u.scene, u.wh); }
    let rects: Vec<[f32; 4]> = sel.iter().map(|it| it.bbox).collect();
    let n = sel.len();
    let muted = sc.with_items(sc.items.iter().map(|it| {
        if it.owner.as_deref().is_some_and(hit) { std::sync::Arc::new(it.with_op(1.0)) } else { std::sync::Arc::clone(it) }
    }).collect());
    rp.paint(&sc);
    let live: Vec<u8> = rp.pm.data().to_vec();
    rp.paint(&muted);
    let flat: Vec<u8> = rp.pm.data().to_vec();
    assert_eq!(live.len(), flat.len());
    let wpx = rp.pm.width() as usize;
    let (mut changed, mut outside, mut area) = (0usize, Vec::new(), 0f32);
    for (i, (a, b)) in live.chunks_exact(4).zip(flat.chunks_exact(4)).enumerate() {
        if a == b { continue; }
        changed += 1;
        let (x, y) = ((i % wpx) as f32, (i / wpx) as f32);
        let inside = rects.iter().any(|r| x >= r[0] - 1.0 && x < r[2] + 1.0 && y >= r[1] - 1.0 && y < r[3] + 1.0);
        if !inside { outside.push((x, y)); }
    }
    for r in &rects { area += (r[2] - r[0] + 2.0).max(0.0) * (r[3] - r[1] + 2.0).max(0.0); }
    assert!(outside.is_empty(), "{}@{}: {} pixel(s) moved OUTSIDE {needle:?}, e.g. {:?} ({changed} inside)", u.scene, u.wh, outside.len(), &outside[..outside.len().min(8)]);
    assert!((changed as f32) <= area, "{}@{}: {changed} changed pixels exceed the group's own area {area:.0} px", u.scene, u.wh);
    eprintln!("group-op pixels {needle} {}@{}: {changed} changed over {n} item(s) at {w:?}, all inside their own bboxes (area bound {area:.0} px)", u.scene, u.wh);
    (changed, ops, n)
}

/// `.updategrid .stat.unknown{opacity:0.78}` (`control-theme-actions-lite.css:64`) /
/// `.maintenancegrid .stat.unknown{opacity:0.78}` (`control-status-maintenance.css:72`) — the group
/// that retired three C_ITEM_OP rows: one tile's fill + 1 px ring + BOTH runs at .78.
#[test]
fn the_stat_unknown_tile_group_opacity_moves_pixels_inside_the_tile() {
    let Some(_rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = _rp.borrow_mut();
    let u = UNITS.iter().find(|u| u.scene == "controlsysupdate").expect("the System update unit");
    // The read model first: the tile's own box and its two runs all carry .78 (`text_ops`).
    let (b, cap) = build_unit(u, &mut rp);
    let sc = control_unit::built_scene(&b);
    let ops = dashgo_kiosk::scene_build::text_ops(&sc);
    let tile_runs: Vec<f32> = ops.iter().filter(|(o, _)| o.contains("div.stat.unknown[4]")).map(|(_, op)| *op).collect();
    assert_eq!(tile_runs.len(), 2, "the unknown tile paints a `.k` and a `.v` run: {tile_runs:?}");
    assert!(tile_runs.iter().all(|op| (op - 0.78).abs() < 1e-6), "both runs compose .78: {tile_runs:?}");
    let cap_owner = cap["items"].as_array().into_iter().flatten()
        .find(|it| it["k"].as_str() == Some("b") && it["owner"].as_str().is_some_and(|o| o.ends_with("div.stat.unknown[4]")))
        .expect("the capture records the unknown tile's box");
    assert!((cap_owner["op"].as_f64().unwrap() - 0.78).abs() < 1e-9, "the capture's tile is .78");
    let (changed, _, n) = group_op_pixels(&mut rp, u, "div.stat.unknown[4]", &[0.78]);
    assert_eq!(n, 3, "3 items: the tile box and its two runs");
    assert!(changed > 0, "the .78 group moved NO pixels — the tile is painting opaque-first?");
}

/// `#ctrlschedules .hsc-rule-card.off{opacity:.74}` (`household-schedules.css:7`) — a PAUSED rule
/// card's whole subtree. The capture carries its seven runs at .74 and NO box of the card (its own
/// fill is transparent, `:6`), so the gate follows the capture: the runs must move, and only there.
#[test]
fn the_paused_hsc_rule_card_opacity_moves_pixels_on_its_runs() {
    let Some(_rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = _rp.borrow_mut();
    let u = UNITS.iter().find(|u| u.scene == "controlcalsched").expect("the Household Schedules unit");
    let (b, cap) = build_unit(u, &mut rp);
    let sc = control_unit::built_scene(&b);
    let runs: Vec<f32> = dashgo_kiosk::scene_build::text_ops(&sc).into_iter()
        .filter(|(o, _)| o.contains("hsc-rule-card.off[")).map(|(_, op)| op).collect();
    assert_eq!(runs.len(), 7, "the paused card's seven runs are the capture's .74 set: {runs:?}");
    assert!(runs.iter().all(|op| (op - 0.74).abs() < 1e-6), "every paused-card run is .74: {runs:?}");
    // The card's OWN box composes the same rule. OT6: the BASE witness (`controlcalsched_1920x1080_base`)
    // does carry it — the page is anchored, so the paused card sits inside the port where the lite
    // frame's `contain:layout paint` had it below the clip — and the capture records it at `.74`.
    let cap_boxes: Vec<(&str, f64)> = cap["items"].as_array().into_iter().flatten()
        .filter(|it| it["k"].as_str() == Some("b") && it["owner"].as_str().is_some_and(|o| o.contains("hsc-rule-card.off[")))
        .map(|it| (it["owner"].as_str().unwrap(), it["op"].as_f64().unwrap())).collect();
    assert!(!cap_boxes.is_empty(), "the base capture paints the paused card's own box");
    assert!(cap_boxes.iter().all(|(_, op)| (op - 0.74).abs() < 1e-9),
        "every captured paused-card box carries the card's `.74`: {cap_boxes:?}");
    let (changed, ops, n) = group_op_pixels(&mut rp, u, "hsc-rule-card.off[", &[0.74]);
    assert_eq!(ops, vec![0.74], "one group, one op");
    assert_eq!(n, 11, "the card's own frame box + its 7 runs + 3 action buttons: {n}");
    // 0 px, and that is the CAPTURE's own answer, not a gap: the paused rules sit BELOW the fold of
    // the Calendars page — every captured row of the card carries `clip: [264, 841, 1656, 973]`
    // while its glyph tops run 1664-1772 — so the reference paints no pixel of it either and the
    // port's page port clips the same items to nothing (their clamped bboxes are empty, which is why
    // the area bound above is 0 px). The gate that can bite on this card is the run-op compare, and
    // the sweep proves it: the capture's seven `.74` runs and the port's seven agree exactly.
    let clipped: Vec<(f64, f64)> = cap["items"].as_array().into_iter().flatten()
        .filter(|it| it["k"].as_str() == Some("t") && it["owner"].as_str().is_some_and(|o| o.contains("hsc-rule-card.off[")))
        .map(|it| {
            let clip_y1 = it["clip"][3].as_f64().expect("the capture records the run's clip");
            let g_y = it["g"][0][2].as_f64().expect("the capture records the run's first glyph");
            (clip_y1, g_y)
        }).collect();
    assert_eq!(clipped.len(), 7, "the capture carries seven runs on the paused card");
    for (clip_y1, g_y) in &clipped {
        assert!(g_y > clip_y1, "the card is below the fold in the capture (clip bottom {clip_y1}, glyph top {g_y}) — if it scrolled into view this test must be re-derived");
    }
    assert_eq!(changed, 0, "a paused card the reference clips out must move NO pixels");
}

/// `#ctrl .wxhealthdetail{…opacity:.82}` (`theme-weather.css:98`, base
/// `information-architecture.css:40`) — the two detail lines of the weather-health grid.
#[test]
fn the_wxhealthdetail_opacity_moves_pixels_on_its_runs() {
    let Some(_rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = _rp.borrow_mut();
    let u = UNITS.iter().find(|u| u.scene == "controldisplayw").expect("the Weather & alerts unit");
    let (b, _cap) = build_unit(u, &mut rp);
    let sc = control_unit::built_scene(&b);
    let runs: Vec<f32> = dashgo_kiosk::scene_build::text_ops(&sc).into_iter()
        .filter(|(o, _)| o.contains("div.wxhealthdetail[")).map(|(_, op)| op).collect();
    assert_eq!(runs.len(), 2, "two weather-health rows paint a detail run: {runs:?}");
    assert!(runs.iter().all(|op| (op - 0.82).abs() < 1e-6), "both details are .82: {runs:?}");
    let (changed, _, _) = group_op_pixels(&mut rp, u, "div.wxhealthdetail[", &[0.82]);
    assert!(changed > 0, "the .82 group moved NO pixels");
}

/// `.people-archived-group{opacity:.86}` (`people.css:25`) × `.people-state.archived{opacity:.72}`
/// (`people.css:19`) — the NESTED case. The leaf run reads .6192 because two independent CSS rules
/// compose, and the capture records exactly that (`controlsetpeople_1920x1080.json`: the
/// `span.people-state.archived[0]~t0` item is `op: 0.6192` while its six siblings are `0.86`).
///
/// The pixel half is a BOUND, not a claim: in this capture the archived block sits below the page's
/// scroll port (the captured items carry `clip: [264, 601, 1656, 973]` and glyph tops 1639-1794), so
/// the port's clip erases every one of them and the group must move NO pixels. The gate that bites
/// here is the read model's (`text_ops` + `run_op_miss` in the sweep), which is why the composition
/// is asserted explicitly: a port that typed `.6192` would pass the sweep but a port that entered
/// only ONE of the two rules would not.
#[test]
fn the_archived_people_group_composes_to_the_captures_product() {
    let Some(_rp) = replay() else { eprintln!("SKIP: fonts"); return; };
    let mut rp = _rp.borrow_mut();
    let u = UNITS.iter().find(|u| u.scene == "controlsetpeople").expect("the People card unit");
    let (b, cap) = build_unit(u, &mut rp);
    let sc = control_unit::built_scene(&b);
    let archived: Vec<(String, f32)> = dashgo_kiosk::scene_build::text_ops(&sc).into_iter()
        .filter(|(o, _)| o.contains("people-archived-group[")).collect();
    // The capture carries SEVEN runs under the group (the label, the `.6192` pill, the description,
    // the impact line and the row's three action buttons); the port paints EIGHT, because the
    // archived row's `strong[0]` name run is the one row run the reference's dump omits — QUIRK, and
    // the gate compares capture→port, so an extra port run is not a miss. Asserted, not glossed.
    let omitted: Vec<&str> = archived.iter().filter(|(o, _)| o.contains("people-row-title[0]>strong[0]")).map(|(o, _)| o.as_str()).collect();
    assert_eq!(omitted.len(), 1, "the port's extra run is exactly the archived name: {archived:?}");
    let in_cap = |suffix: &str| cap["items"].as_array().into_iter().flatten()
        .any(|it| it["k"].as_str() == Some("t") && it["owner"].as_str().is_some_and(|o| o.contains("people-archived-group[") && o.ends_with(suffix)));
    assert!(!in_cap("people-row-title[0]>strong[0]~t0"), "the reference really omits the ARCHIVED row's name run");
    assert_eq!(archived.len(), 8, "7 capture runs + the omitted name run: {archived:?}");
    let leaf: Vec<f32> = archived.iter().filter(|(o, _)| o.contains("span.people-state.archived[0]")).map(|(_, op)| *op).collect();
    assert_eq!(leaf.len(), 1, "the archived state pill paints one run");
    assert!((leaf[0] - 0.72 * 0.86).abs() < 1e-6, "the leaf must COMPOSE .72 x .86 = {}, got {}", 0.72 * 0.86, leaf[0]);
    // The other six are the outer group alone — so the product above is not a constant somebody typed
    // on the whole subtree: the two groups really are two.
    for (o, op) in archived.iter().filter(|(o, _)| !o.contains("people-state.archived")) {
        assert!((op - 0.86).abs() < 1e-6, "{o} must be the outer group alone: {op}");
    }
    // The capture's own leaf row, for the record.
    let cap_leaf = cap["items"].as_array().into_iter().flatten()
        .find(|it| it["owner"].as_str().is_some_and(|o| o.ends_with("span.people-state.archived[0]~t0")))
        .expect("the capture records the archived pill's run");
    assert!((cap_leaf["op"].as_f64().unwrap() - 0.6192).abs() < 1e-9, "capture op: {}", cap_leaf["op"]);
    let (changed, ops, _) = group_op_pixels(&mut rp, u, "people-archived-group[", &[0.86, 0.72 * 0.86]);
    assert_eq!(ops.len(), 2, "two ops in the subtree: the group and the composed leaf: {ops:?}");
    assert_eq!(changed, 0, "the archived block is clipped out of the page port in this capture, so the group must move NO pixels");
}
