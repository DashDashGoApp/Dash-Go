//! F3b-1 — the sidebar CLOCK's resolved typography: a faithful port of the clock branch of
//! `applyDashboardTypographySettings` (`app/ui/js/settings-runtime.js:119-126`): the size table
//! `clockSizes` (:121), the `dashboardTypographyNumber` fallbacks (:62-71 — an out-of-table
//! size/weight falls back to the defaults 0 / 600) and `--dash-clock-font` (:122, the area-Clock
//! stack of `render::fontpresets`). The CSS consumers are
//! `app/ui/css/dashboard/sidebar-weather-messages.css:8-14` (`#cdate`/`#ctime`/`#ctime sup`).
use super::model::Settings;
use crate::render::fontpresets::FontSettings;
use serde_json::Value;

/// `clockSizes` (`settings-runtime.js:121`): size key -> `[date px, time px, suffix px]`. The
/// `_` arm doubles as the `dashboardTypographyNumber` fallback (an unknown size lands on 0,
/// whose row is `[28, 82, 28]`).
pub fn clock_sizes(size: i64) -> (f64, f64, f64) {
    match size {
        -2 => (24.0, 72.0, 24.0),
        -1 => (26.0, 77.0, 26.0),
        1 => (30.0, 87.0, 30.0),
        2 => (32.0, 92.0, 32.0),
        _ => (28.0, 82.0, 28.0),
    }
}

/// The clock's resolved CSS typography: the three token sizes, `--dash-clock-weight` and the
/// `--dash-clock-font` stack. `time_fs_cap` is the raw `--dash-clock-time-size`; the `#ctime`
/// width clamp (`min(token, (sidebarwidth - 40px)/4.3)`) stays in `sidebar_geom::clock_height`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockType {
    pub date_fs: f64,
    pub time_fs_cap: f64,
    pub suffix_fs: f64,
    pub weight: u32,
    pub stack: &'static str,
}

impl ClockType {
    /// Resolve from settings: sizes from the `clockTextSize` table (validated at parse time,
    /// `model.rs`), weight from `clockTextWeight`, stack = the area-Clock slot of a
    /// `FontSettings` built from the REAL `fontPreset` + `clockTextFont`.
    pub fn from_settings(s: &Settings) -> ClockType {
        let (date_fs, time_fs_cap, suffix_fs) = clock_sizes(s.clock_text_size);
        let fs = FontSettings { font_preset: s.font_preset.clone(), clock_text_font: s.clock_text_font.clone(), ..Default::default() };
        ClockType { date_fs, time_fs_cap, suffix_fs, weight: s.clock_text_weight, stack: fs.area_stacks().clock }
    }
}

impl Default for ClockType {
    /// The shipped defaults: size 0 / weight 600 / the `default` preset's mono clock stack —
    /// exactly the constants `sidebar_geom` pinned before F3b-1 (Q1's inline boot values).
    fn default() -> ClockType {
        ClockType::from_settings(&Settings::default())
    }
}

/// `weatherSizes` (`settings-runtime.js:128-135`): size key -> the six weather TEXT tokens,
/// `big` as the `clamp(min, Xvw, max)` triple (viewport-dependent, so the px is resolved in
/// geometry) plus `meta/sub/day/desc/temp` px. The `_` arm is the `dashboardTypographyNumber`
/// fallback row (an unknown size lands on 0).
pub fn weather_sizes(size: i64) -> ((f64, f64, f64), f64, f64, f64, f64, f64) {
    match size {
        -2 => ((44.0, 2.55, 48.0), 15.0, 13.0, 18.0, 16.0, 19.0),
        -1 => ((47.0, 2.72, 51.0), 16.0, 14.0, 19.0, 17.0, 20.0),
        1 => ((53.0, 3.08, 57.0), 18.0, 16.0, 21.0, 19.0, 22.0),
        2 => ((56.0, 3.25, 60.0), 19.0, 17.0, 22.0, 20.0, 23.0),
        _ => ((50.0, 2.90, 54.0), 17.0, 15.0, 20.0, 18.0, 21.0),
    }
}

/// The three CSS weight maps (`settings-runtime.js:141-149`) for one validated weight:
/// `(primary, meta, emphasis)`. The secondary weight is the setting itself (`:150`).
pub fn weather_weights(weight: u32) -> (u32, u32, u32) {
    match weight {
        400 => (400, 400, 600),
        500 => (400, 400, 600),
        600 => (500, 400, 700),
        700 => (600, 500, 800),
        800 => (700, 600, 900),
        _ => (500, 400, 700), // the 600 default row
    }
}

/// F3b-2 — the sidebar WEATHER's resolved typography: the weather branch of
/// `applyDashboardTypographySettings` (`settings-runtime.js:127-152`), consumed by
/// `sidebar-weather-messages.css:43-69` (`.big`/`.meta`/`.meta b`/`.meta .sub`/`.wxday .dd`/
/// `.desc`/`.temps`). Same Q1 quirk as the clock: settings-runtime writes the six sizes, the four
/// weights and the two families as INLINE `:root` styles, so every per-tier `--dash-weather-*-size`
/// row in `responsive.css` for these tokens is DEAD; tokens it does not write (the icon sizes,
/// the row padding, the grid columns) keep their tier values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WxType {
    /// `--dash-weather-big-size` as `(min, vw, max)` of `clamp(min, Xvw, max)`; the px is
    /// viewport-dependent, so `sidebar_geom::sb_sizes` resolves it with `clamp_vw`.
    pub big: (f64, f64, f64),
    pub meta_fs: f64,
    pub sub_fs: f64,
    pub day_fs: f64,
    pub desc_fs: f64,
    pub temp_fs: f64,
    pub primary_w: u32,
    pub meta_w: u32,
    pub emph_w: u32,
    pub secondary_w: u32,
    /// `--dash-weather-font` (the area-Weather slot).
    pub stack_sans: &'static str,
    /// `--dash-weather-display-font` (the area-WeatherDisplay slot: the preset's MONO slot while
    /// the effective font is `default`/`mono`, its SANS slot for any other pick).
    pub stack_display: &'static str,
}

impl WxType {
    /// Resolve from settings. `weatherTextSize`/`weatherTextWeight` have NO `Settings` field
    /// (`model.rs` is at its line budget), so they are read from the raw settings JSON with the
    /// `dashboardTypographyNumber` validation (`settings-runtime.js:62-71`: an integer in the
    /// allowed list, else the default 0 / 600); the two stacks come from `area_stacks()` of a
    /// `FontSettings` built from the REAL `fontPreset` + `weatherTextFont`.
    pub fn from_settings(s: &Settings) -> WxType {
        let num = |k: &str| s.raw.get(k).and_then(Value::as_i64);
        let size = match num("weatherTextSize") {
            Some(v @ -2..=2) => v,
            _ => 0,
        };
        let weight = match num("weatherTextWeight") {
            Some(v @ (400 | 500 | 600 | 700 | 800)) => v as u32,
            _ => 600,
        };
        let ((big, meta_fs, sub_fs, day_fs, desc_fs, temp_fs), (primary_w, meta_w, emph_w)) =
            (weather_sizes(size), weather_weights(weight));
        let fs = FontSettings { font_preset: s.font_preset.clone(), weather_text_font: s.weather_text_font.clone(), ..Default::default() };
        let st = fs.area_stacks();
        WxType { big, meta_fs, sub_fs, day_fs, desc_fs, temp_fs, primary_w, meta_w, emph_w, secondary_w: weight, stack_sans: st.weather, stack_display: st.weather_display }
    }
}

impl Default for WxType {
    /// The shipped defaults: size 0 / weight 600 / the `default` preset's weather slots — i.e.
    /// exactly the constants `sidebar_geom` pinned before F3b-2 (the `WX_*_FS`/`WX_*_WEIGHT`
    /// rows and `big_fs: clamp_vw(vw, 2.9, 50.0, 54.0)`), so the default path stays byte-identical.
    fn default() -> WxType {
        WxType::from_settings(&Settings::default())
    }
}

/// F3b-3 — the rotating MESSAGE lane's (`#comptext`) resolved typography: the message branch of
/// `applyDashboardTypographySettings` (`settings-runtime.js:154-157`): `--dash-message-font` = the
/// area-Message stack of `render::fontpresets` (always the preset's SANS slot — Message has no
/// mono slot) and `--dash-message-weight` = the validated `messageTextWeight` (`:17,64,70`:
/// allowed 600/700/800/850/900, anything else -> the 800 default). The CSS consumer is
/// `app/ui/css/dashboard/sidebar-weather-messages.css:125-126` (`#comptext`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MsgType {
    pub weight: u32,
    pub stack: &'static str,
}

impl MsgType {
    /// Resolve from settings. `messageTextWeight`/`messageTextFont` have NO `Settings` field
    /// (`model.rs` is at its line budget), so they are read from the raw settings JSON with the
    /// `dashboardTypographyNumber` validation (`settings-runtime.js:62-71`: an integer in the
    /// allowed list, else the default 800); the stack is the area-Message slot of a `FontSettings`
    /// built from the REAL `fontPreset` + `messageTextFont` (like `ClockType::from_settings`).
    pub fn from_settings(s: &Settings) -> MsgType {
        let weight = match s.raw.get("messageTextWeight").and_then(Value::as_i64) {
            Some(v @ (600 | 700 | 800 | 850 | 900)) => v as u32,
            _ => 800,
        };
        let msg_font = s.raw.get("messageTextFont").and_then(Value::as_str).map(str::to_string);
        let fs = FontSettings { font_preset: s.font_preset.clone(), message_text_font: msg_font, ..Default::default() };
        MsgType { weight, stack: fs.area_stacks().message }
    }
}

impl Default for MsgType {
    /// The shipped defaults: weight 800 / the `default` preset's message (SANS) slot — the face
    /// `face_of` keeps captured from the table when nothing is configured, so the default build
    /// stays byte-identical.
    fn default() -> MsgType {
        MsgType::from_settings(&Settings::default())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::fontpresets::FONT_PRESETS;
    use serde_json::json;

    fn ct(v: serde_json::Value) -> ClockType {
        ClockType::from_settings(&Settings::from_value(&v))
    }

    /// The `clockSizes` table, row for row (settings-runtime.js:121).
    #[test]
    fn sizes_table_matches_the_js_reference() {
        let want: [(i64, (f64, f64, f64)); 5] = [(-2, (24.0, 72.0, 24.0)), (-1, (26.0, 77.0, 26.0)), (0, (28.0, 82.0, 28.0)), (1, (30.0, 87.0, 30.0)), (2, (32.0, 92.0, 32.0))];
        for (k, w) in want {
            let c = ct(json!({ "clockTextSize": k }));
            assert_eq!((c.date_fs, c.time_fs_cap, c.suffix_fs), w, "size {k}");
        }
    }

    /// `dashboardTypographyNumber`: out-of-table sizes/weights fall back to the defaults.
    #[test]
    fn unknown_sizes_and_weights_fall_back() {
        for bad in [3i64, -3, 100, -100, 1000] {
            let c = ct(json!({ "clockTextSize": bad }));
            assert_eq!((c.date_fs, c.time_fs_cap, c.suffix_fs), (28.0, 82.0, 28.0), "size {bad} must fall back to the 0 row");
        }
        // non-integers (the JS `allowed.includes(Number(v))` rejects e.g. 0.5) and wrong types
        for bad in [json!("1"), json!(0.5), json!(null), json!(-1.5)] {
            let c = ct(json!({ "clockTextSize": bad }));
            assert_eq!((c.date_fs, c.time_fs_cap, c.suffix_fs), (28.0, 82.0, 28.0), "size {bad} must fall back");
        }
        for ok in [400u64, 500, 600, 700, 800] {
            assert_eq!(ct(json!({ "clockTextWeight": ok })).weight, ok as u32, "weight {ok} is in the allowed list");
        }
        for bad in [300u64, 450, 850, 900, 0] {
            assert_eq!(ct(json!({ "clockTextWeight": bad })).weight, 600, "weight {bad} must fall back to 600");
        }
        for bad in [json!("700"), json!(600.5), json!(null)] {
            assert_eq!(ct(json!({ "clockTextWeight": bad })).weight, 600, "weight {bad} must fall back to 600");
        }
    }

    /// The stack follows the area-Clock rules: explicit pick beats `fontPreset`;
    /// `default`/`mono` use the mono slot; an unknown raw key uses the default SANS slot
    /// (`area_stack`'s documented raw-key mono quirk).
    #[test]
    fn stack_follows_the_clock_area_rules() {
        let (_, mono) = (FONT_PRESETS[0].1, FONT_PRESETS[0].2);
        assert_eq!(ct(json!({})).stack, mono, "no settings: the default preset's mono slot");
        assert_eq!(ct(json!({ "fontPreset": "mono" })).stack, FONT_PRESETS[4].2, "fontPreset mono falls through to the mono slot");
        assert!(ct(json!({ "clockTextFont": "readable" })).stack.contains("Atkinson Hyperlegible"), "readable -> its sans stack");
        assert_eq!(ct(json!({ "fontPreset": "rounded", "clockTextFont": "default" })).stack, mono, "explicit clockTextFont default beats a rounded fontPreset");
        assert_eq!(ct(json!({ "clockTextFont": "bogus" })).stack, FONT_PRESETS[0].1, "unknown raw key -> the default SANS slot (mono-slot quirk)");
        assert_eq!(ct(json!({ "fontPreset": "bogus" })).stack, FONT_PRESETS[0].1, "unknown global key -> the default SANS slot");
    }

    /// `ClockType::default()` reproduces the pre-F3b-1 constants (28/82/28/600 + the default
    /// mono stack): the geometry/paint default path is unchanged.
    #[test]
    fn default_reproduces_the_pinned_constants() {
        let d = ClockType::default();
        assert_eq!((d.date_fs, d.time_fs_cap, d.suffix_fs), (28.0, 82.0, 28.0));
        assert_eq!(d.weight, 600);
        assert_eq!(d.stack, FONT_PRESETS[0].2);
    }

    fn wt(v: serde_json::Value) -> WxType {
        WxType::from_settings(&Settings::from_value(&v))
    }

    /// `weatherSizes` (`settings-runtime.js:128-135`), row for row: the `.big` clamp triple plus
    /// the five whole-px tokens.
    #[test]
    fn weather_sizes_table_matches_the_js_reference() {
        let want: [(i64, ((f64, f64, f64), f64, f64, f64, f64, f64)); 5] = [
            (-2, ((44.0, 2.55, 48.0), 15.0, 13.0, 18.0, 16.0, 19.0)),
            (-1, ((47.0, 2.72, 51.0), 16.0, 14.0, 19.0, 17.0, 20.0)),
            (0, ((50.0, 2.90, 54.0), 17.0, 15.0, 20.0, 18.0, 21.0)),
            (1, ((53.0, 3.08, 57.0), 18.0, 16.0, 21.0, 19.0, 22.0)),
            (2, ((56.0, 3.25, 60.0), 19.0, 17.0, 22.0, 20.0, 23.0)),
        ];
        for (k, w) in want {
            let t = wt(json!({ "weatherTextSize": k }));
            assert_eq!((t.big, t.meta_fs, t.sub_fs, t.day_fs, t.desc_fs, t.temp_fs), w, "size {k}");
        }
    }

    /// The three weight maps (`settings-runtime.js:141-150`), including `secondary = setting`.
    #[test]
    fn weather_weight_maps_match_the_js_reference() {
        let want: [(u32, (u32, u32, u32, u32)); 5] = [
            (400, (400, 400, 600, 400)), (500, (400, 400, 600, 500)), (600, (500, 400, 700, 600)),
            (700, (600, 500, 800, 700)), (800, (700, 600, 900, 800)),
        ];
        for (k, w) in want {
            let t = wt(json!({ "weatherTextWeight": k }));
            assert_eq!((t.primary_w, t.meta_w, t.emph_w, t.secondary_w), w, "weight {k}");
        }
    }

    /// `dashboardTypographyNumber` for the two weather settings: out-of-table or non-integer
    /// values fall back to the defaults (size 0 row, weight 600 row).
    #[test]
    fn weather_fallbacks_match_the_js_validation() {
        for bad in [3i64, -3, 100, -100, 1000] {
            let t = wt(json!({ "weatherTextSize": bad }));
            assert_eq!((t.big, t.meta_fs, t.sub_fs, t.day_fs, t.desc_fs, t.temp_fs),
                       ((50.0, 2.90, 54.0), 17.0, 15.0, 20.0, 18.0, 21.0), "size {bad} must fall back to the 0 row");
        }
        for bad in [json!("1"), json!(0.5), json!(null), json!(-1.5)] {
            let t = wt(json!({ "weatherTextSize": bad }));
            assert_eq!((t.big.0, t.meta_fs), (50.0, 17.0), "size {bad} must fall back");
        }
        for bad in [300u64, 450, 850, 900, 0] {
            let t = wt(json!({ "weatherTextWeight": bad }));
            assert_eq!((t.primary_w, t.meta_w, t.emph_w, t.secondary_w), (500, 400, 700, 600), "weight {bad} must fall back to 600");
        }
        for bad in [json!("700"), json!(600.5), json!(null)] {
            assert_eq!(wt(json!({ "weatherTextWeight": bad })).secondary_w, 600, "weight {bad} must fall back to 600");
        }
        // A missing key is the JS default path, not a fallback: same rows.
        let t = wt(json!({}));
        assert_eq!((t.big.0, t.meta_fs, t.secondary_w), (50.0, 17.0, 600));
    }

    /// The two weather stacks (`settings-runtime.js:141-142`): `--dash-weather-font` is always the
    /// preset's SANS slot; `--dash-weather-display-font` is the MONO slot while the effective font
    /// is `default`/`mono` and the SANS slot for any other pick (`area_stack`'s WeatherDisplay arm).
    #[test]
    fn weather_stacks_follow_the_area_rules() {
        let (sans, mono) = (FONT_PRESETS[0].1, FONT_PRESETS[0].2);
        let d = wt(json!({}));
        assert_eq!((d.stack_sans, d.stack_display), (sans, mono), "no settings: sans meta slot + mono display slot");
        assert_eq!(wt(json!({ "weatherTextFont": "mono" })).stack_display, FONT_PRESETS[4].2, "mono pick -> its mono slot");
        let r = wt(json!({ "weatherTextFont": "readable" }));
        assert!(r.stack_sans.contains("Atkinson Hyperlegible") && r.stack_display.contains("Atkinson Hyperlegible"), "readable -> both slots its sans stack");
        assert_eq!(r.stack_sans, r.stack_display, "a non-mono pick collapses the display slot onto the sans slot");
        assert_eq!(wt(json!({ "fontPreset": "rounded" })).stack_display, FONT_PRESETS[2].1, "no explicit pick: the rounded preset's sans slot");
        assert_eq!(wt(json!({ "fontPreset": "rounded", "weatherTextFont": "default" })).stack_display, mono, "explicit weatherTextFont default beats a rounded fontPreset");
        assert_eq!(wt(json!({ "weatherTextFont": "bogus" })).stack_sans, sans, "unknown raw key -> the default SANS slot");
    }

    /// `WxType::default()` reproduces the pre-F3b-2 pinned constants exactly (`WX_META_FS` 17,
    /// `WX_SUB_FS` 15, `WX_DAY_FS` 20, `WX_DESC_FS` 18, `WX_TEMP_FS` 21, the four weights and
    /// `big_fs: clamp_vw(vw, 2.9, 50.0, 54.0)`), so the default dashboard path is byte-identical.
    #[test]
    fn default_reproduces_the_pinned_weather_constants() {
        let d = WxType::default();
        assert_eq!(d.big, (50.0, 2.90, 54.0));
        assert_eq!((d.meta_fs, d.sub_fs, d.day_fs, d.desc_fs, d.temp_fs), (17.0, 15.0, 20.0, 18.0, 21.0));
        assert_eq!((d.primary_w, d.meta_w, d.emph_w, d.secondary_w), (500, 400, 700, 600));
        assert_eq!(d.stack_sans, FONT_PRESETS[0].1);
        assert_eq!(d.stack_display, FONT_PRESETS[0].2);
    }

    fn mt(v: serde_json::Value) -> MsgType {
        MsgType::from_settings(&Settings::from_value(&v))
    }

    /// `messageTextWeight` (`settings-runtime.js:17,64,70`): default 800; the allowed list is
    /// 600/700/800/850/900; anything else (out-of-list integers, non-integers, wrong types)
    /// falls back to 800 via `dashboardTypographyNumber`.
    #[test]
    fn message_weight_defaults_and_validates() {
        assert_eq!(mt(json!({})).weight, 800, "no settings: the 800 default");
        for ok in [600u64, 700, 800, 850, 900] {
            assert_eq!(mt(json!({ "messageTextWeight": ok })).weight, ok as u32, "weight {ok} is in the allowed list");
        }
        for bad in [500u64, 650, 1000, 0, 300] {
            assert_eq!(mt(json!({ "messageTextWeight": bad })).weight, 800, "weight {bad} must fall back to 800");
        }
        for bad in [json!("800"), json!(800.5), json!(null)] {
            assert_eq!(mt(json!({ "messageTextWeight": bad })).weight, 800, "weight {bad} must fall back to 800");
        }
    }

    /// The stack (`settings-runtime.js:154-157`): the area-Message slot is ALWAYS the preset's
    /// SANS slot (no mono slot); an explicit `messageTextFont` pick beats the global `fontPreset`;
    /// an unknown raw key lands on the default SANS slot (`area_stack`'s raw-key quirk).
    #[test]
    fn message_stack_follows_the_area_rules() {
        assert_eq!(mt(json!({})).stack, FONT_PRESETS[0].1, "no settings: the default preset's SANS slot");
        assert!(mt(json!({ "messageTextFont": "readable" })).stack.contains("Atkinson Hyperlegible"), "readable -> its sans stack");
        assert_eq!(mt(json!({ "fontPreset": "rounded" })).stack, FONT_PRESETS[2].1, "no explicit pick: the rounded preset's sans slot");
        assert_eq!(mt(json!({ "fontPreset": "rounded", "messageTextFont": "default" })).stack, FONT_PRESETS[0].1, "explicit messageTextFont default beats a rounded fontPreset");
        assert_eq!(mt(json!({ "messageTextFont": "mono" })).stack, FONT_PRESETS[4].1, "a mono pick still uses the MONO preset's SANS slot");
        assert_eq!(mt(json!({ "messageTextFont": "bogus" })).stack, FONT_PRESETS[0].1, "unknown raw key -> the default SANS slot");
    }

    /// `MsgType::default()` = 800 + the `default` preset's message slot — the pair `face_of`
    /// treats as "nothing configured" (keeps the captured family), so the default build holds.
    #[test]
    fn message_default_reproduces_the_pinned_constants() {
        let d = MsgType::default();
        assert_eq!(d.weight, 800);
        assert_eq!(d.stack, FONT_PRESETS[0].1);
    }
}
