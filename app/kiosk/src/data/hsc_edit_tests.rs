//! F22n — the rule editor model's unit tests (split out to keep `hsc_edit.rs` under the size guard).
use super::*;
use serde_json::json;


    fn doc() -> Schedules {
        Schedules::from_value(&json!({
            "schedules": {
                "paydays": [{"id":"payday","label":"Payday","enabled":true,"kind":"every-weeks","start":"2026-11-20","everyWeeks":2,"days":[],"nth":0,"weekday":"","adjustment":{"mode":"none","weekends":true,"holidayLayers":[]}}],
                "pickups": [{"id":"trash","label":"Trash pickup","enabled":true,"weekday":"monday","everyWeeks":1,"start":"","adjustment":{"mode":"none","days":1,"weekends":false,"holidayLayers":[]}}],
                "overrides": []
            }
        }))
    }

    /// `hscNewPayday`'s id allocation and literals (`:49-53`).
    #[test]
    fn a_new_payday_allocates_the_js_id_and_literal() {
        let d = new_payday(&doc(), "2026-11-20");
        assert_eq!(d.id(), "payday-2");
        assert_eq!(d.label(), "Payday 2");
        assert_eq!(d.kind(), "every-weeks");
        assert_eq!(d.every_weeks(), 2.0);
        assert_eq!(d.start(), "2026-11-20");
        assert_eq!(d.adj().get("weekends"), Some(&json!(true)));
        assert_eq!(d.adj_mode(), "none");
        // An EMPTY document gets the bare id and the bare label.
        let empty = Schedules::from_value(&json!({"schedules": {"paydays": [], "pickups": [], "overrides": []}}));
        let n = new_payday(&empty, "2026-01-02");
        assert_eq!((n.id(), n.label()), ("payday", "Payday"));
    }

    /// `hscNewPickup` (`:54`): trash weekly, recycling every other week, no `kind`.
    #[test]
    fn a_new_pickup_is_the_js_literal() {
        let t = new_pickup("trash");
        assert_eq!((t.id(), t.label(), t.weekday()), ("trash", "Trash pickup", "monday"));
        assert_eq!(t.every_weeks(), 1.0);
        assert_eq!(t.rule.get("kind"), None);
        let r = new_pickup("recycling");
        assert_eq!((r.label(), r.every_weeks()), ("Recycling pickup", 2.0));
        assert_eq!(r.adj_days(), 1);
        assert!(!r.adj_weekends());
    }

    /// `typeBox`'s set: each branch seeds its own defaults (`:91`).
    #[test]
    fn switching_kind_seeds_that_branch() {
        let mut d = new_payday(&doc(), "2026-11-20");
        d.set_kind("nth-weekday");
        assert_eq!((d.nth(), d.weekday()), (1, "friday"));
        d.set_kind("monthly-dates");
        assert!(d.days().is_empty());
        d.toggle_day(15);
        d.toggle_day(1);
        assert_eq!(d.days(), vec![1, 15], "sorted ascending like the JS");
        d.toggle_day(1);
        assert_eq!(d.days(), vec![15]);
        assert_eq!(d.validate(), None);
        d.toggle_day(15);
        assert_eq!(d.validate(), Some("Choose at least one monthly date."));
    }

    /// The clamp helpers and the three validation strings in the JS's order (`:102-105`).
    #[test]
    fn validation_uses_the_js_strings_and_order() {
        let mut d = new_payday(&doc(), "2026-11-20");
        d.set_label("   ");
        assert_eq!(d.validate(), Some("Give this schedule a name."));
        d.set_label("Payday 2");
        d.set_start("2026-1-3");
        assert_eq!(d.validate(), Some("Choose a known payday date."));
        assert!(is_iso_date("2026-01-03"));
        assert!(!is_iso_date("2026-01-03x"));
        d.set_start("2026-01-03");
        assert_eq!(d.validate(), None);
        assert_eq!(clamp_weeks("0"), 1.0);
        assert_eq!(clamp_weeks("99"), 52.0);
        assert_eq!(clamp_weeks("x"), 1.0);
        // A pickup with an empty start never trips the date rule.
        assert_eq!(new_pickup("trash").validate(), None);
    }

    /// The adjustment editor's rules (`:82-90`): a business mode forces weekends on a payday.
    #[test]
    fn the_adjustment_editor_applies_the_js_rules() {
        let mut d = new_payday(&doc(), "2026-11-20");
        d.put_adj("weekends", json!(false));
        d.set_adj_mode("previous-business-day");
        assert!(d.adj_weekends(), "a payday business mode forces weekends = true");
        d.toggle_weekends();
        assert!(!d.adj_weekends());
        d.set_adj_mode("shift-forward");
        d.set_adj_days("9");
        assert_eq!(d.adj_days(), 7);
        d.set_adj_days("");
        assert_eq!(d.adj_days(), 1);
        d.toggle_layer("us-federal");
        d.toggle_layer("school");
        assert_eq!(d.adj_layers(), vec!["us-federal", "school"]);
        d.toggle_layer("us-federal");
        assert_eq!(d.adj_layers(), vec!["school"]);
        // A pickup's business mode does NOT touch weekends.
        let mut p = new_pickup("trash");
        p.set_adj_mode("next-business-day");
        assert!(!p.adj_weekends());
    }

    /// `hscSave`'s document: append a new rule, replace an existing one BY ID (`:106-107`).
    #[test]
    fn the_save_document_appends_or_replaces_by_id() {
        let d = doc();
        let add = new_payday(&d, "2026-11-20").with_label("Bonus");
        let next = add.into_schedules(&d);
        assert_eq!(next["paydays"].as_array().map(Vec::len), Some(2));
        assert_eq!(next["paydays"][1]["label"], json!("Bonus"));
        let edit = draft_for(&d, "trash", true).expect("trash").with_label("Trash day");
        let next = edit.into_schedules(&d);
        assert_eq!(next["pickups"].as_array().map(Vec::len), Some(1));
        assert_eq!(next["pickups"][0]["label"], json!("Trash day"));
        assert_eq!(next["pickups"][0]["weekday"], json!("monday"));
        assert_eq!(next["pickups"][0]["everyWeeks"], json!(1));
        // The source document is untouched (`hscClone`).
        assert_eq!(d.pickups[0].label, "Trash pickup");
    }

    /// The CSS grids' arithmetic: 31 buttons in 7 tracks and 3 choice tracks.
    #[test]
    fn the_grids_are_the_css_tracks() {
        let (cw, step) = month_day_grid(700.0);
        assert!((cw - (700.0 - 30.0) / 7.0).abs() < 1e-9);
        assert!((step - cw - 5.0).abs() < 1e-9);
        let (cw3, step3) = choice_grid(700.0);
        assert!((cw3 - (700.0 - 14.0) / 3.0).abs() < 1e-9);
        assert!((step3 - cw3 - 7.0).abs() < 1e-9);
        assert_eq!(object(vec![("a", json!(1))])["a"], json!(1));
    }
