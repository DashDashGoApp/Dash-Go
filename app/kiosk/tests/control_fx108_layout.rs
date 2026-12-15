//! FX108 — control-panel layout fixes, one gate per reported defect (Chris, 2026-12-11):
//!
//! 1. "More device details" did nothing — the strip's tiles were laid out clipped inside the
//!    49 px frame. OPEN now grows the strip and the card; CLOSED lays no body (FX26d's rule).
//! 2. Quick actions' balanced grid laid all five buttons on ONE row — items 4/5 (cols 1/3)
//!    overlapped items 1-3 (cols 0/2/4). Two rows now, per `layout.css:249-252`.
//! 3. The map-cache "Cache details" disclosure had no state, no hit and no height: its rows
//!    painted under a 50 px frame, overrunning the card.
//! 4. The Calendar source health table was a fixed 150 px (two rows) — a third calendar
//!    overran the card. Now 32 + 59 per row.
//! 5. The Default-messages drawer painted its 248 rows even when CLOSED (layout-only in the
//!    capture; unclipped here) — overrunning the card.
//! 6. Feed providers & API keys' "Provider details" same: rows painted when closed.
//! 7. Power & updates returned an ABSOLUTE bottom where `section()` expects a RELATIVE height
//!    — the OPEN card carried a several-hundred-px blank below the buttons.
//!
//! The captures never saw these states (QA/more/cache-details/power were closed or absent in
//! every witness), so these are geometry gates over direct `ControlSpec` builds — the same
//! seam `control_messages_surface.rs` uses. Closed-state assertions double as the witness for
//! the capture gates' layout-only exemptions (the port paints no body rows when closed).
use dashgo_kiosk::data::calhealth::Health;
use dashgo_kiosk::data::control_api::{Fresh, StatusModel};
use dashgo_kiosk::data::display_api::MapCache;
use dashgo_kiosk::data::model::Settings;
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::ContentState;
use dashgo_kiosk::scene_build::control::{self, ControlSpec};
use dashgo_kiosk::scene_build::control_system::SystemView;
use serde_json::json;

#[path = "control_unit/mod.rs"]
mod control_unit;
use control_unit::{payload, replay, NOW};

/// A base spec for direct builds: every model `None`, every card closed, balanced tier.
macro_rules! spec {
    ($tab:expr, $vp:expr) => {
        ControlSpec {
            theme: "basic",
            tab: $tab,
            locked: false,
            status: None,
            doctor: None,
            msg: "",
            pin_notice: "",
            pad_display: "",
            status_open: false,
            more_open: false,
            mapcache_details_open: false,
            health_open: false,
            qa_open: false,
            doctor_stamp: "",
            profile: "balanced",
            display_open: None,
            display: None,
            content_open: None,
            content: None,
            cal_open: None,
            cal: None,
            cal_moon: None,
            cal_cache: None,
            cal_sched: None,
            cal_health: None,
            calvis: None,
            system_open: None,
            system: None,
            scroll: 0.0,
            now_ms: NOW,
            vp: $vp,
            weather: None,
            maps: None,
            settings: None,
            muted_label: "",
            time_edit: None,
            time_value: "",
            settings_page: None,
            hsc_edit: None,
        }
    };
}

fn fonts() -> std::cell::RefCell<dashgo_kiosk::render::Replay> {
    replay().unwrap_or_else(|| panic!("DASHGO_KIOSK_FONTS must name the kiosk font directory"))
}

fn boxes(b: &control::ControlBuild) -> Vec<(String, [f64; 4])> {
    b.items
        .iter()
        .filter_map(|i| {
            let o = i.owner.clone()?;
            let (r, _, _, _) = i.box_geom()?;
            Some((o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64]))
        })
        .collect()
}

fn find<'a>(bs: &'a [(String, [f64; 4])], suffix: &str) -> &'a [f64; 4] {
    bs.iter()
        .find(|(o, _)| o.ends_with(suffix))
        .map(|(_, r)| r)
        .unwrap_or_else(|| panic!("no painted box ends with {suffix}"))
}

fn overlaps(a: &[f64; 4], b: &[f64; 4]) -> bool {
    a[0] < b[0] + b[2] && b[0] < a[0] + a[2] && a[1] < b[1] + b[3] && b[1] < a[1] + a[3]
}

/// Defect 2 — the Quick actions balanced grid is two rows; no button overlaps another.
#[test]
fn fx108_quick_actions_grid_is_two_rows_without_overlap() {
    let mut rp = fonts();
    let mut sp = spec!(Tab::Overview, (1920.0, 1080.0));
    sp.qa_open = true;
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let btns: Vec<&(String, [f64; 4])> = bs
        .iter()
        .filter(|(o, _)| o.contains("actiongroup-grid") && o.contains("button.cbtn.actionbtn"))
        .collect();
    assert_eq!(btns.len(), 5, "the Quick actions grid paints five buttons");
    for i in 0..btns.len() {
        for j in (i + 1)..btns.len() {
            assert!(
                !overlaps(&btns[i].1, &btns[j].1),
                "buttons {} ({:?}) and {} ({:?}) overlap",
                btns[i].0, btns[i].1, btns[j].0, btns[j].1
            );
        }
    }
    let r1 = find(&bs, "actionbtn[0]");
    let r2 = find(&bs, "actionbtn[3]");
    assert!(
        r2[1] >= r1[1] + r1[3] + 11.0,
        "row 2 starts below row 1 plus the 12 px grid gap (row1 {:?}, row2 {:?})",
        r1, r2
    );
}

/// Defect 1 — the OPEN "More device details" strip grows over its tiles and the card covers them.
#[test]
fn fx108_more_device_details_opens_into_its_card() {
    let mut rp = fonts();
    let pay = payload("control");
    let st = StatusModel::from_value(&pay["status"], &Fresh::default(), NOW);
    let mut sp = spec!(Tab::Overview, (1920.0, 1080.0));
    sp.status_open = true;
    sp.more_open = true;
    sp.status = Some(&st);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let frame = *find(&bs, "details.ctrlstatus-more[0]");
    let tiles: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("ctrlstatus-more-body")).map(|(_, r)| *r).collect();
    assert!(!tiles.is_empty(), "an OPEN strip lays its tiles");
    assert!(frame[3] > 60.0, "the open strip grows past its 49 px summary (h={})", frame[3]);
    let fb = frame[1] + frame[3];
    for t in &tiles {
        assert!(t[1] >= frame[1] - 0.5 && t[1] + t[3] <= fb + 0.5, "tile {:?} escapes the strip frame {:?}", t, frame);
    }
    let card = *find(&bs, "details.ctrlsec[0]");
    let last = tiles.iter().map(|t| t[1] + t[3]).fold(0.0, f64::max);
    assert!(card[1] + card[3] >= last - 0.5, "the Device-status card covers its tiles (bottom {}, tiles bottom {})", card[1] + card[3], last);
}

/// Defect 3 — the "Cache details" disclosure: CLOSED lays no rows, OPEN grows the frame and the card.
#[test]
fn fx108_cache_details_disclosure_is_contained_and_grows() {
    let mut rp = fonts();
    let pay = payload("controldisplaym");
    let mp = MapCache::from_value(&pay["maps"]);
    let settings = Settings::from_value(&json!({}));
    let mut sp = spec!(Tab::Display, (1920.0, 1080.0));
    sp.display_open = Some(4);
    sp.maps = Some(&mp);
    sp.settings = Some(&settings);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let leaked = bs.iter().map(|(o, _)| o).filter(|o| o.contains("mapproviderrow") || o.contains("ctrlmini")).count();
    assert_eq!(leaked, 0, "a CLOSED Cache-details lays no body rows (found {leaked})");
    sp.mapcache_details_open = true;
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let frame = *find(&bs, "details.mapcachedetails[0]");
    let rows: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("mapproviderrow")).map(|(_, r)| *r).collect();
    assert_eq!(rows.len(), mp.providers.len(), "an OPEN Cache-details lays one row per provider");
    assert!(frame[3] > 50.0, "the open frame grows (h={})", frame[3]);
    let fb = frame[1] + frame[3];
    for t in &rows {
        assert!(t[1] + t[3] <= fb + 0.5, "provider row {:?} escapes the frame {:?}", t, frame);
    }
    let card = *find(&bs, "details.ctrlsec[4]");
    let last = rows.iter().map(|t| t[1] + t[3]).fold(0.0, f64::max);
    assert!(card[1] + card[3] >= last - 0.5, "the card covers the rows (bottom {}, rows bottom {})", card[1] + card[3], last);
}

/// Defect 4 — the Calendar source health table is as tall as its rows (four calendars).
#[test]
fn fx108_calhealth_table_is_as_tall_as_its_rows() {
    let mut rp = fonts();
    let pay = payload("controlcals");
    let mut hv = pay.pointer("/routes/~1api~1cache~1status").cloned().expect("the cache-status payload");
    let cals = hv["calendars"].as_array().cloned().expect("the calendars array");
    assert!(cals.len() >= 2, "the payload carries at least two calendars");
    let mut four = cals.clone();
    four.push(cals[0].clone());
    four.push(cals[1].clone());
    hv["calendars"] = json!(four);
    let health = Health::from_value(&hv);
    assert_eq!(health.rows.len(), 4, "the fixture parses four rows");
    let mut sp = spec!(Tab::Calendars, (1920.0, 1080.0));
    sp.cal_open = Some(3);
    sp.cal_health = Some(&health);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let table = *find(&bs, "table.ctrltable.calhealthtable[0]");
    let want = 32.0 + 59.0 * 4.0;
    assert!((table[3] - want).abs() < 0.5, "the table is as tall as its rows (h={}, want {want})", table[3]);
    let tb = table[1] + table[3];
    let cells: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("calrow")).map(|(_, r)| *r).collect();
    assert!(!cells.is_empty(), "the rows paint");
    for c in &cells {
        assert!(c[1] + c[3] <= tb + 0.5, "cell {:?} escapes the table (bottom {})", c, tb);
    }
}

/// Defects 5 — the Default-messages drawer: CLOSED lays no rows; OPEN keeps FX67-2's grown card.
#[test]
fn fx108_builtins_drawer_closed_lays_no_rows_open_grows() {
    let mut rp = fonts();
    let pay = payload("messages");
    let mut st = ContentState::default();
    st.cards[5].data = Some(pay["msg"]["compliments"].clone());
    st.builtins = dashgo_kiosk::data::default_builtins::values();
    assert!(!st.builtins.is_empty(), "the generated catalog is non-empty");
    let n_rows = st.builtins.len();
    {
        let model = st.model();
        let mut sp = spec!(Tab::Content, (1920.0, 1080.0));
        sp.content_open = Some(5);
        sp.content = Some(&model);
        let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
        let bs = boxes(&built);
        let closed_rows = bs.iter().filter(|(o, _)| o.contains("builtinrow")).count();
        assert_eq!(closed_rows, 0, "a CLOSED drawer lays no rows (found {closed_rows})");
    }
    st.drawer = true;
    let model = st.model();
    let mut sp = spec!(Tab::Content, (1920.0, 1080.0));
    sp.content_open = Some(5);
    sp.content = Some(&model);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let drawer = *find(&bs, "details.builtinlistdrawer[0]");
    let rows: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("builtinrow")).map(|(_, r)| *r).collect();
    assert!(rows.len() >= n_rows, "an OPEN drawer lays every row ({} boxes for {n_rows} rows — each row paints a frame + its toggle)", rows.len());
    assert!(drawer[3] > 1000.0, "the open drawer grows to the list (h={})", drawer[3]);
    let db = drawer[1] + drawer[3];
    let last = rows.iter().map(|r| r[1] + r[3]).fold(0.0, f64::max);
    assert!(last <= db + 0.5, "the last row stays inside the drawer (bottom {last}, drawer bottom {db})");
    let card = *find(&bs, "details.ctrlsec[5]");
    assert!(card[1] + card[3] >= db - 0.5, "the card covers the drawer (bottom {}, drawer bottom {})", card[1] + card[3], db);
}

/// Defect 6 — "Provider details": CLOSED lays no rows; OPEN grows the frame over them.
#[test]
fn fx108_provider_details_closed_lays_no_rows_open_grows() {
    let mut rp = fonts();
    let pay = payload("messages");
    let mut st = ContentState::default();
    st.cards[7].data = Some(pay["msg"]["sources"].clone());
    {
        let model = st.model();
        let mut sp = spec!(Tab::Content, (1920.0, 1080.0));
        sp.content_open = Some(7);
        sp.content = Some(&model);
        let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
        let bs = boxes(&built);
        let closed_rows = bs.iter().filter(|(o, _)| o.contains("sourceproviderrow")).count();
        assert_eq!(closed_rows, 0, "a CLOSED Provider-details lays no rows (found {closed_rows})");
    }
    st.providers_open = true;
    let model = st.model();
    let mut sp = spec!(Tab::Content, (1920.0, 1080.0));
    sp.content_open = Some(7);
    sp.content = Some(&model);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let frame = *find(&bs, "details.sourceproviderdetails[0]");
    let rows: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("sourceproviderrow")).map(|(_, r)| *r).collect();
    assert!(!rows.is_empty(), "an OPEN Provider-details lays its rows");
    assert!(frame[3] > 50.0, "the open frame grows (h={})", frame[3]);
    let fb = frame[1] + frame[3];
    for t in &rows {
        assert!(t[1] + t[3] <= fb + 0.5, "provider row {:?} escapes the frame {:?}", t, frame);
    }
}

/// Defect 7 — the OPEN Power & updates card hugs its group (no blank below the buttons).
#[test]
fn fx108_power_card_open_hugs_its_group() {
    let mut rp = fonts();
    let sv = SystemView {
        update: None, pkg: None, terminal: None, history: None,
        update_log: None, pkg_log: None, mem_log: None,
        backups_open: false, armed: None,
    };
    let mut sp = spec!(Tab::System, (1920.0, 1080.0));
    sp.system_open = Some(5);
    sp.system = Some(&sv);
    let built = control::build(&sp, (1920.0, 1080.0), "balanced", &mut rp.borrow_mut());
    let bs = boxes(&built);
    let card = *find(&bs, "details.ctrlsec.ctrlsec-power[5]");
    assert!(card[3] < 250.0, "the OPEN Power card hugs its group (h={})", card[3]);
    let group = *find(&bs, "div.actiongroup.actiongroup-danger[0]");
    let btns: Vec<[f64; 4]> = bs.iter().filter(|(o, _)| o.contains("requiresconfirm")).map(|(_, r)| *r).collect();
    assert_eq!(btns.len(), 3, "the power group paints three buttons");
    let cb = card[1] + card[3];
    for b in &btns {
        assert!(b[1] + b[3] <= cb + 0.5, "button {:?} escapes the card (bottom {})", b, cb);
    }
    assert!(group[1] + group[3] <= cb + 0.5, "the group stays inside the card");
}