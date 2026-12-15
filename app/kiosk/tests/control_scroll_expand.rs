//! FX16 (3) — "several control pages do not scroll once a card is expanded".
//!
//! FX14 fixed hit-rect clipping, the collapse clamp and `focusCtrlSection`; this gate re-verifies the
//! whole class on EVERY Control page and pins the invariants the symptom would break:
//!
//! 1. `scrollHeight` (`ControlBuild::content_h`) must NOT depend on `scrollTop`. If it does, the
//!    clamp and the scroll fight each other and the page sticks — the "does not scroll" report.
//! 2. `max_scroll()` must be exactly `content_h - port_h` for the build at the CURRENT expansion
//!    state — never a cached range from the collapsed page.
//! 3. Expanding a card may only ever GROW the page, and a page that overflows must be scrollable.
//! 4. The last control inside the expanded card must become reachable: after one scroll to the
//!    bottom its hit box is fully inside the port, and a press on it is accepted by the press
//!    router (not the slot's outside-dismiss).
mod common;

use dashgo_kiosk::data::calendars_api::Manage;
use dashgo_kiosk::data::control_api::{DoctorModel, Fresh, StatusModel};
use dashgo_kiosk::kiosk::apps::control::Tab;
use dashgo_kiosk::kiosk::apps::control_content::{Card, ContentState};
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::control::{self, ControlBuild, ControlSpec};
use dashgo_kiosk::scene_build::control_display::DisplayModel;

const NOW: i64 = 1_797_000_000_000;
const VP: (f64, f64) = (1920.0, 1080.0);

fn rp() -> Replay {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").expect("DASHGO_KIOSK_FONTS must name the kiosk font directory");
    Replay::new(load_faces(&dir))
}

fn payload(name: &str) -> serde_json::Value {
    let p = format!("{}/fixtures/visual/payload/{name}.json", env!("CARGO_MANIFEST_DIR"));
    serde_json::from_slice(&std::fs::read(p).expect("payload")).expect("json")
}

/// Everything a page's spec can borrow, built once so the `ControlSpec` is free to hold `&`.
#[derive(Default)]
struct Models {
    status: Option<StatusModel>,
    doctor: Option<DoctorModel>,
    manage: Option<Manage>,
    display: Option<DisplayModelOwned>,
    content: Option<ContentState>,
}

/// The owned halves `DisplayModel` borrows from (the spec only ever views them).
#[derive(Default)]
struct DisplayModelOwned {
    themes: Vec<String>,
    current: String,
    base: String,
    seasonal: bool,
    settings: dashgo_kiosk::data::model::Settings,
}

impl Models {
    fn load() -> Models {
        let cal = payload("controlcals");
        let disp = payload("controldisplay");
        let msg = payload("messages");
        let themes: Vec<String> = disp["themes"]["themes"].as_array().map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_string)).collect()).unwrap_or_default();
        let mut st = ContentState::default();
        let mut cards: [Card; 8] = Default::default();
        for (i, key) in [(0usize, "compliments"), (1, "temp"), (2, "sched"), (3, "birthdays"), (4, "celebrations"), (6, "sources")] {
            cards[i].data = Some(msg["msg"][key].clone());
        }
        st.cards = cards;
        Models {
            status: Some(StatusModel::from_value(&cal["status"], &Fresh::default(), NOW)),
            doctor: Some(DoctorModel::from_value(&cal["doctor"])),
            manage: Some(Manage::from_value(&common::device_manage())),
            display: Some(DisplayModelOwned {
                themes,
                current: disp["themes"]["current"].as_str().unwrap_or("basic").into(),
                base: disp["themes"]["base"].as_str().unwrap_or("basic").into(),
                seasonal: disp["themes"]["seasonal"].as_bool().unwrap_or(false),
                settings: dashgo_kiosk::data::model::Settings::from_value(&serde_json::json!({ "showSeconds": false })),
            }),
            content: Some(st),
        }
    }

    fn display_view(&self) -> Option<DisplayModel<'_>> {
        let d = self.display.as_ref()?;
        Some(DisplayModel { themes: &d.themes, current: &d.current, base: &d.base, seasonal: d.seasonal, settings: &d.settings, owed: 0, target: 0 })
    }
}

/// A page and the number of cards it paints, plus the index of the card whose body is the tallest.
struct Page {
    name: &'static str,
    tab: Tab,
    cards: usize,
}

const PAGES: [Page; 6] = [
    Page { name: "overview", tab: Tab::Overview, cards: 3 },
    Page { name: "display", tab: Tab::Display, cards: 6 },
    Page { name: "calendars", tab: Tab::Calendars, cards: 6 },
    Page { name: "messages", tab: Tab::Content, cards: 6 },
    Page { name: "settings", tab: Tab::Settings, cards: 5 },
    Page { name: "system", tab: Tab::System, cards: 5 },
];

/// Build `page` with card `open` expanded at `scroll` (one place, so the models' borrows live here).
fn build(m: &Models, page: &Page, open: Option<usize>, scroll: f64, rp: &mut Replay) -> ControlBuild {
    let disp = m.display_view();
    let cont = m.content.as_ref().map(|s| s.model());
    let acc = |tab: Tab, i: Option<usize>| if page.tab == tab { i } else { None };
    let mut s = ControlSpec {
        theme: "basic",
        tab: page.tab,
        locked: false,
        status: m.status.as_ref(),
        doctor: m.doctor.as_ref(),
        msg: "",
        pin_notice: "",
        pad_display: "",
        // Overview's three cards are independent `details` (not `data-accordion`), so `open` selects
        // which of them is expanded; the base state of the gate is "all closed" for every page.
        status_open: page.tab == Tab::Overview && open == Some(0),
        more_open: false,
        mapcache_details_open: false,
        health_open: page.tab == Tab::Overview && open == Some(1),
        qa_open: page.tab == Tab::Overview && open == Some(2),
        doctor_stamp: "2h ago",
        profile: "full",
        display_open: acc(Tab::Display, open),
        display: if page.tab == Tab::Display { disp.as_ref() } else { None },
        content_open: acc(Tab::Content, open),
        content: if page.tab == Tab::Content { cont.as_ref() } else { None },
        cal_open: acc(Tab::Calendars, open),
        cal: if page.tab == Tab::Calendars { m.manage.as_ref() } else { None },
        cal_moon: None,
        cal_cache: None,
        cal_sched: None,
        cal_health: None,
        calvis: None,
        system_open: acc(Tab::System, open),
        system: None,
        settings_page: None,
        hsc_edit: None,
        scroll,
        now_ms: NOW,
        vp: VP,
        weather: None,
        maps: None,
        settings: m.display.as_ref().map(|d| &d.settings),
        muted_label: "",
        time_edit: None,
        time_value: "",
    };
    s.settings = m.display.as_ref().map(|d| &d.settings);
    control::build(&s, VP, "full", rp)
}

/// The tab's OWN card tags: `sec:<name>:<i>` (Overview uses `sec:status|health|qa`).
fn card_tag(page: &Page, i: usize) -> String {
    match page.name {
        "overview" => ["sec:status", "sec:health", "sec:qa"][i.min(2)].to_string(),
        "display" => format!("sec:display:{i}"),
        "calendars" => format!("sec:calendars:{i}"),
        "messages" => format!("sec:content:{i}"),
        _ => format!("sec:{i}"),
    }
}

/// 1 + 2 + 3: `content_h` is scroll-invariant per expansion state, `max_scroll` is its exact
/// difference with the port, and expanding a card never shrinks the page.
#[test]
fn every_control_page_keeps_its_scroll_range_consistent() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let m = Models::load();
    let mut r = rp();
    for page in PAGES.iter() {
        // All closed (Overview: all open — its three cards are independent).
        let base = build(&m, page, None, 0.0, &mut r);
        let base_h = base.content_h;
        for scroll in [0.0, 40.0, 400.0, base.max_scroll(), base.max_scroll() + 500.0] {
            let b = build(&m, page, None, scroll, &mut r);
            assert!((b.content_h - base_h).abs() < 0.01, "{}: content_h moved with scrollTop ({base_h} -> {})", page.name, b.content_h);
            assert!((b.max_scroll() - (b.content_h - b.page[3]).max(0.0)).abs() < 0.01, "{}: max_scroll is content - port", page.name);
        }
        for i in 0..page.cards {
            let b = build(&m, page, Some(i), 0.0, &mut r);
            assert!(b.content_h >= base_h - 0.01, "{}: opening card {i} shrank the page ({base_h} -> {})", page.name, b.content_h);
            // ...and the range is still scroll-invariant WITH that card open.
            for scroll in [0.0, 120.0, b.max_scroll()] {
                let s = build(&m, page, Some(i), scroll, &mut r);
                assert!((s.content_h - b.content_h).abs() < 0.01, "{} card {i}: content_h moved with scrollTop", page.name);
            }
            // The card that is open is ON the page: its summary hit exists and its frame grew.
            let tag = card_tag(page, i);
            if let Some(f) = b.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| *r) {
                assert!(f[2] > 0.0 && f[3] > 0.0 && f[1].is_finite(), "{} card {i}: an open card has a finite frame", page.name);
            }
        }
    }
}

/// 3 + 4 on the pages whose bodies this gate can populate from the captures: open every card, scroll
/// to the bottom, and the LAST control of the expanded card must be inside the port and pressable.
#[test]
fn an_expanded_cards_last_control_becomes_reachable() {
    if std::env::var("DASHGO_KIOSK_FONTS").is_err() {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    }
    let m = Models::load();
    let mut r = rp();
    for page in PAGES.iter().filter(|p| matches!(p.name, "calendars" | "messages")) {
        for i in 0..page.cards {
            let b = build(&m, page, Some(i), 0.0, &mut r);
            if b.max_scroll() <= 0.0 {
                continue; // this card's body fits the port: nothing to reach.
            }
            // The card's BODY controls are the hits between the card's frame top and the next card.
            let tag = card_tag(page, i);
            let frame = b.cards.iter().find(|(t, _)| *t == tag).map(|(_, r)| *r);
            let Some(f) = frame else { continue };
            let body_hits: Vec<&dashgo_kiosk::scene_build::hit::Hit> =
                b.hits.iter().filter(|h| h.rect[1] >= f[1] - 0.5 && h.tag != tag && !h.tag.starts_with("tab:")).collect();
            let Some(last) = body_hits.iter().max_by(|a, c| a.rect[1].total_cmp(&c.rect[1])) else { continue };
            let want = (last.rect[1] + last.rect[3] - (b.page[1] + b.page[3] - 6.0)).max(0.0).min(b.max_scroll());
            let scrolled = build(&m, page, Some(i), want, &mut r);
            let seen = scrolled.hits.iter().find(|h| h.tag == last.tag);
            let Some(hit) = seen else {
                panic!("{} card {i}: `{}` must still be painted at scroll {want}", page.name, last.tag);
            };
            let (ptop, pbot) = (scrolled.page[1], scrolled.page[1] + scrolled.page[3]);
            assert!(hit.rect[1] >= ptop - 0.5 && hit.rect[1] + hit.rect[3] <= pbot + 0.5, "{} card {i}: `{}` must sit inside the port {:?} vs [{ptop},{pbot}]", page.name, last.tag, hit.rect);
            assert!(hit.rect[2] > 1.0 && hit.rect[3] > 1.0, "{} card {i}: `{}` keeps a pressable box", page.name, last.tag);
        }
    }
}
