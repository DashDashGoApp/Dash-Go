//! FX15 (3) — the chalkboard's `Clear all` confirm row (`.cb-actions.show`): the owner reported
//! that it "produces two new buttons that are not aligned properly", and the picture agreed — the
//! two `.cb-action` labels were painted on their buttons' TOP edge while the question sat 11 px
//! lower, the box was 3 px narrower than its content (the label's `padding:0 3px` half-counted) and
//! the row never grew to the box's 46 px, so the foot's other items were 2 px off-centre and the
//! board kept 4 px the DOM puts back.
//!
//! 1.5.26's box model, quoted (`chalkboard.css:8-9`, `chalkboard.js:144-153`):
//! * `.cb-foot{display:flex;gap:10px;align-items:center;padding:10px 14px;border-top:1px;
//!   font-size:14px}` — `#cbactions` is its NEXT flex item, one 10 px gap after `Clear all`, and
//!   `align-items:center` centres it in the row;
//! * `.cb-actions{display:inline-flex;align-items:center;gap:6px;padding:4px 6px;border-radius:14px;
//!   background:var(--card);border:1px solid var(--line)}`;
//! * `.cb-action-label{font-weight:900;color:var(--dim);padding:0 3px}` — the foot's 14 px face;
//! * `.cb-action{border:1px solid;border-radius:11px;padding:7px 9px;font:850 13px/1.1 var(--sans);
//!   min-height:36px}`; `.cb-action.cb-danger{border-color:var(--today);color:var(--today)}`;
//! * `showClearAllConfirm` appends `<span.cb-action-label>` + `Keep board` + `Clear all` in that
//!   order, so the row is 46 px tall (`36 + 2*4 + 2`) and the row's cross size makes the foot grow
//!   by those 4 px — `.cb-board{flex:1}` hands them to the board.
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::kiosk::apps::chalk::Chalk;
use dashgo_kiosk::render::{load_faces, Replay, Scene};
use dashgo_kiosk::scene_build::chalk::{build_themed, ChalkBody};
use dashgo_kiosk::scene_build::chalk_layout::run_w;

/// `.cb-action{padding:7px 9px}` + a 1 px border: the button's box is the run + 20.
const BTN_PAD: f64 = 20.0;
/// The rest of the box model, spelled out from `chalkboard.css:8-9` (never imported from the
/// implementation, so the test pins the CSS rather than mirroring the code):
/// `.cb-actions{padding:4px 6px;border:1px;gap:6px}`, `.cb-action-label{padding:0 3px}`,
/// `.cb-action{min-height:36px}` and the row's `46 = 36 + 2*4 + 2`.
const ACT_PAD_X: f64 = 6.0;
const ACT_GAP: f64 = 6.0;
const ACT_LABEL_PAD: f64 = 3.0;
const ACT_BTN_H: f64 = 36.0;
const ACT_H: f64 = 46.0;
const ACT_FS: f64 = 13.0;

fn replay() -> Option<Replay> {
    let dir = std::env::var("DASHGO_KIOSK_FONTS").ok()?;
    Some(Replay::new(load_faces(&dir)))
}

fn boxes(b: &ChalkBody) -> Vec<(String, [f64; 4])> {
    let sc = Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(b.items.clone());
    dashgo_kiosk::scene_build::box_items(&sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn runs(b: &ChalkBody) -> Vec<(String, String, [f64; 4])> {
    let sc = Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(b.items.clone());
    dashgo_kiosk::scene_build::text_run_boxes(&sc).into_iter().map(|(o, t, r)| (o, t, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect()
}

fn find(bs: &[(String, [f64; 4])], suffix: &str) -> [f64; 4] {
    bs.iter().find(|(o, _)| o.ends_with(suffix)).map(|(_, r)| *r).unwrap_or_else(|| panic!("no painted `{suffix}` box"))
}

fn run_of(rs: &[(String, String, [f64; 4])], suffix: &str) -> ([f64; 4], String) {
    rs.iter().find(|(o, _, _)| o.ends_with(suffix)).map(|(_, t, r)| (*r, t.clone())).unwrap_or_else(|| panic!("no painted `{suffix}` run"))
}

fn centred(a: f64, alen: f64, b: f64, blen: f64) -> bool { centred_up_to(a, alen, b, blen, 0.5) }

fn centred_up_to(a: f64, alen: f64, b: f64, blen: f64, tol: f64) -> bool { ((a + alen / 2.0) - (b + blen / 2.0)).abs() <= tol }

/// The chalkboard surface for one size/theme, with or without the confirm up.
fn body(vw: f64, vh: f64, theme: &str, confirm: bool, rp: &mut Replay) -> ChalkBody {
    let mut c = Chalk::open(None, [0.0, 0.0, vw, vh], true, 0);
    if confirm {
        c.request_clear_all();
    }
    build_themed(&c, vw, vh, "lite", theme, rp)
}

// =============================================================================================
// 1. the row IS the CSS box model, to half a pixel, on both tiers and on a LIGHT theme
// =============================================================================================

#[test]
fn the_confirm_row_is_the_css_box_model() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    for (vw, vh, theme) in [(1920.0, 1080.0, "basic"), (1024.0, 600.0, "basic"), (1920.0, 1080.0, "paper")] {
        let open = body(vw, vh, theme, true, &mut rp);
        let closed = body(vw, vh, theme, false, &mut rp);
        let bs = boxes(&open);
        let rs = runs(&open);
        let act = find(&bs, "div.cb-actions.show#cbactions[0]");
        let keep = find(&bs, "div.cb-actions.show#cbactions[0]>button.cb-action[0]");
        let clear = find(&bs, "div.cb-actions.show#cbactions[0]>button.cb-action[1]");
        let foot = find(&bs, "div.cb-foot[2]");
        let ca = find(&bs, "button.cb-btn.cb-small#cbclearall[1]");
        let (lab, lab_text) = run_of(&rs, "span.cb-action-label[0]~t0");
        let (krun, ktext) = run_of(&rs, "button.cb-action[0]~t0");
        let (crun, ctext) = run_of(&rs, "button.cb-action[1]~t0");
        let ctx = format!("{vw}x{vh} {theme}");

        assert_eq!((keep[3], clear[3]), (ACT_BTN_H, ACT_BTN_H), "{ctx}: `.cb-action` min-height is 36px");
        assert!((act[3] - (ACT_BTN_H + 8.0 + 2.0)).abs() <= 0.5, "{ctx}: `.cb-actions` is the 36 px row + padding 4px 6px + a 1 px border, got {act:?}");
        // The row is the foot's tallEST item, so it grows the foot and `.cb-board{flex:1}` pays for
        // it: the foot is taller by exactly the row's surplus and the board shorter by the same,
        // with the foot's bottom edge pinned to the panel and the board's to the foot's top.
        let grow = ACT_H - closed.geom.foot_content[3];
        assert!(grow > 0.0, "{ctx}: the row is taller than the closed foot's content ({}): it must grow it", closed.geom.foot_content[3]);
        assert!((foot[3] - (closed.geom.foot[3] + grow)).abs() <= 0.5, "{ctx}: adding a 46 px item grows the foot by {grow} (was {}): {foot:?}", closed.geom.foot[3]);
        assert!((foot[1] + foot[3] - (closed.geom.foot[1] + closed.geom.foot[3])).abs() <= 0.5, "{ctx}: the foot keeps its BOTTOM edge");
        assert!((open.board[3] - (closed.board[3] - grow)).abs() <= 0.5, "{ctx}: the board gives the row its {grow} px: {} vs {}", open.board[3], closed.board[3]);
        assert!((open.board[1] + open.board[3] - open.geom.foot[1]).abs() <= 0.5, "{ctx}: the board's bottom IS the foot's top ({:?} vs {:?})", open.board, open.geom.foot);
        // `align-items:center`: the box spans the row exactly, so it starts at the foot's content top.
        assert!((act[1] - (foot[1] + 11.0)).abs() <= 0.5, "{ctx}: centred in the foot's content row (border 1 + padding 10): {act:?} in {foot:?}");
        // The foot grows UPWARD (its bottom edge is the panel's), so its content row rises by the
        // surplus and the shorter items re-centre DOWN by half of it in the 46 px line: `Clear all`
        // ends up `grow / 2` px higher than before, not lower.
        assert!((ca[1] - (closed.geom.clear_all[1] - grow / 2.0)).abs() <= 0.5, "{ctx}: the row's other items re-centre in the taller line (up {} px): {} vs {}", grow / 2.0, ca[1], closed.geom.clear_all[1]);
        // One flex `gap` after `Clear all`.
        assert!((act[0] - (ca[0] + ca[2] + 10.0)).abs() <= 0.5, "{ctx}: `#cbactions` is the next flex item, 10 px after `Clear all`");
        // The width: the label's `padding:0 3px` on BOTH sides, then the two 6 px gaps. The
        // intrinsic run widths are WebKit's HINTED advances (`run_w`'s pinned seam), which is what
        // the boxes are sized from; the painted run's shaped width differs by a fraction of a px.
        let lw = run_w(&mut rp, "Clear the entire chalkboard?", 900, 14.0) + 2.0 * ACT_LABEL_PAD;
        let kw = run_w(&mut rp, "Keep board", 850, ACT_FS) + BTN_PAD;
        let cw = run_w(&mut rp, "Clear all", 850, ACT_FS) + BTN_PAD;
        let want_w = 2.0 * ACT_PAD_X + 2.0 + lw + ACT_GAP + kw + ACT_GAP + cw;
        assert!((act[2] - want_w).abs() <= 0.5, "{ctx}: `.cb-actions` width = padding+border + label(padding:0 3px) + gaps + buttons; got {} want {want_w}", act[2]);
        assert!((keep[2] - kw).abs() <= 0.5 && (clear[2] - cw).abs() <= 0.5, "{ctx}: `.cb-action` width = run + padding 7px 9px + a 1 px border: {keep:?} {clear:?}");
        assert!((lab[2] - (lw - 2.0 * ACT_LABEL_PAD)).abs() <= 1.0, "{ctx}: the painted question is the intrinsic run, within the hinting delta: {} vs {}", lab[2], lw - 2.0 * ACT_LABEL_PAD);
        // The label's text starts 3 px into its padded box, which starts at the box's content edge.
        assert!((lab[0] - (act[0] + 7.0 + ACT_LABEL_PAD)).abs() <= 0.5, "{ctx}: `.cb-action-label` has padding 0 3px: text {lab:?} in {act:?}");
        // The two buttons follow the label's BORDER box, one gap apart, and the trailing padding is
        // the box's own 6 + 1.
        assert!((keep[0] - (act[0] + 7.0 + lw + ACT_GAP)).abs() <= 0.5, "{ctx}: `Keep board` follows the label's padded box one gap later: {keep:?} vs box {act:?} + 7 + {lw} + {ACT_GAP}");
        assert!((clear[0] - (keep[0] + keep[2] + ACT_GAP)).abs() <= 0.5, "{ctx}: the buttons are one 6 px gap apart");
        assert!((act[0] + act[2] - (clear[0] + clear[2]) - 7.0).abs() <= 0.5, "{ctx}: the box's trailing padding (6 + border 1)");
        // THE OWNER'S BUG: every label centred in its own box — the two buttons with each other,
        // and the question with the buttons.
        assert!(centred(krun[1], krun[3], keep[1], keep[3]), "{ctx}: `Keep board`'s label centred in its button ({krun:?} in {keep:?})");
        assert!(centred(crun[1], crun[3], clear[1], clear[3]), "{ctx}: `Clear all`'s label centred in its button ({crun:?} in {clear:?})");
        assert!(centred(krun[1], krun[3], crun[1], crun[3]), "{ctx}: the two buttons' labels share one baseline ({krun:?} vs {crun:?})");
        assert!((lab[1] + lab[3] / 2.0 - (krun[1] + krun[3] / 2.0)).abs() <= 0.5, "{ctx}: the question is centred with the buttons' labels ({lab:?} vs {krun:?})");
        // The faces: `.cb-action{font:850 13px/1.1}` vs the label, which inherits `.cb-foot`'s 14 px.
        assert!(krun[3] < lab[3] - 0.5, "{ctx}: the buttons are 13 px and the question is the foot's 14 px ({krun:?} vs {lab:?})");
        // Horizontal centring is the box model's, up to the hinting delta between the painted run's
        // SHAPED width and the hinted inline box the layout centres (`run_w`).
        assert!(centred_up_to(krun[0], krun[2], keep[0], keep[2], 1.0), "{ctx}: and horizontally centred in the button ({krun:?} in {keep:?})");
        assert!(centred_up_to(crun[0], crun[2], clear[0], clear[2], 1.0), "{ctx}: horizontally centred too ({crun:?} in {clear:?})");
        // Sanity on the copy itself.
        assert_eq!((lab_text.as_str(), ktext.as_str(), ctext.as_str()), ("Clear the entire chalkboard?", "Keep board", "Clear all"));
        // The whole row stays inside the panel.
        assert!(act[0] + act[2] <= open.geom.foot[0] + open.geom.foot[2], "{ctx}: the row does not overflow the foot");
    }
}

// =============================================================================================
// 2. the LOOP: both buttons are hit where they are painted, and each one does its job
// =============================================================================================

#[derive(Clone, Debug)]
struct Req { method: String, path: String, body: String }

struct Stub { port: u16, reqs: Arc<Mutex<Vec<Req>>>, stop: Arc<AtomicBool> }

impl Stub {
    fn start() -> Stub {
        let l = TcpListener::bind("127.0.0.1:0").expect("bind stub");
        let port = l.local_addr().unwrap().port();
        let reqs = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (r2, s2) = (reqs.clone(), stop.clone());
        std::thread::spawn(move || {
            for conn in l.incoming() {
                if s2.load(Ordering::Relaxed) { break }
                let Ok(mut c) = conn else { continue };
                let mut buf = vec![0u8; 262144];
                let n = c.read(&mut buf).unwrap_or(0);
                let text = String::from_utf8_lossy(&buf[..n]).to_string();
                let (head, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
                let mut it = head.lines().next().unwrap_or("").split(' ');
                let method = it.next().unwrap_or("").to_string();
                let path = it.next().unwrap_or("").to_string();
                r2.lock().unwrap().push(Req { method: method.clone(), path: path.clone(), body: body.to_string() });
                let out = if path.starts_with("/api/chalkboard") && method == "GET" {
                    json!({ "board": "dark", "strokes": [] })
                } else { json!({}) };
                let b = serde_json::to_vec(&out).unwrap();
                let _ = c.write_all(format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", b.len()).as_bytes());
                let _ = c.write_all(&b);
            }
        });
        Stub { port, reqs, stop }
    }
    fn posts(&self) -> Vec<Value> {
        self.reqs.lock().unwrap().iter().filter(|r| r.method == "POST" && r.path == "/api/chalkboard")
            .filter_map(|r| serde_json::from_str(&r.body).ok()).collect()
    }
}

impl Drop for Stub {
    fn drop(&mut self) { self.stop.store(true, Ordering::Relaxed); }
}

fn press_tag(s: &mut Session, tag: &str, rp: &mut Replay) -> bool {
    let Some(r) = s.host.hits.iter().find(|h| h.tag == tag).map(|h| h.rect) else { return false };
    s.tap(r[0] + r[2] / 2.0, r[1] + r[3] / 2.0, 2_000, rp);
    true
}

#[test]
fn both_confirm_buttons_are_hit_where_they_are_painted() {
    let Some(mut rp) = replay() else {
        eprintln!("SKIP: DASHGO_KIOSK_FONTS is not set (kiosk fonts are rig-local)");
        return;
    };
    let stub = Stub::start();
    let mut s = Session::open("chalkboard", Some(stub.port), (1920.0, 1080.0), "lite", "basic", &mut rp).expect("chalk session");
    let b = s.chalk.as_ref().unwrap().board_rect;
    for (i, y) in [40.0f64, 80.0].iter().enumerate() {
        assert!(s.chalk_down(b[0] + 100.0, b[1] + y, true, 1_000 + i as i64, &mut rp));
        s.chalk_move(b[0] + 140.0, b[1] + y + 10.0, 1_010, &mut rp);
        s.chalk_up(&mut rp);
    }
    assert_eq!(s.chalk.as_ref().unwrap().strokes.len(), 2, "two strokes before the confirm");

    assert!(press_tag(&mut s, "clear:all", &mut rp));
    assert!(s.chalk.as_ref().unwrap().clear_confirm, "`Clear all` raises the confirm");
    let while_up = s.chalk.as_ref().unwrap().board_rect;
    assert!((while_up[3] - (b[3] - 4.0)).abs() <= 0.5, "the raised row takes its 4 px from the board: {while_up:?} vs {b:?}");
    // The hit table IS the painted picture (≤ 0.5 px), for both buttons and the row itself.
    let ov = s.overlay();
    let sc = Scene::from_json(&json!({ "bodyBg": "rgb(0,0,0)", "items": [] })).with_items(ov.items().to_vec());
    let bs: Vec<(String, [f64; 4])> = dashgo_kiosk::scene_build::box_items(&sc).into_iter().map(|(o, r)| (o, [r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64])).collect();
    let act = find(&bs, "div.cb-actions.show#cbactions[0]");
    for (i, tag) in ["confirm:keep", "confirm:all"].iter().enumerate() {
        let painted = find(&bs, &format!("div.cb-actions.show#cbactions[0]>button.cb-action[{i}]"));
        let hit = s.host.hits.iter().find(|h| h.tag == *tag).map(|h| h.rect).unwrap_or_else(|| panic!("`{tag}` is tappable"));
        for k in 0..4 {
            assert!((hit[k] - painted[k]).abs() <= 0.5, "`{tag}`: the hit box must BE the painted box: {hit:?} vs {painted:?}");
        }
        assert!(painted[0] >= act[0] && painted[0] + painted[2] <= act[0] + act[2], "`{tag}` sits inside the row it is painted in");
    }

    // A press on the 3 px margin outside `Keep board` is not the button (the row's own padding).
    let keep = find(&bs, "div.cb-actions.show#cbactions[0]>button.cb-action[0]");
    let (mx, my) = (keep[0] + keep[2] / 2.0, keep[1] + keep[3] / 2.0);
    let _ = s.tap(mx - keep[2] / 2.0 - 3.0, my, 2_100, &mut rp);
    assert!(s.chalk.as_ref().unwrap().clear_confirm, "but it does not resolve the confirm");

    // `Keep board`: the confirm closes and the board keeps every stroke.
    assert!(press_tag(&mut s, "confirm:keep", &mut rp));
    assert!(!s.chalk.as_ref().unwrap().clear_confirm, "`Keep board` closes the confirm");
    assert_eq!(s.chalk.as_ref().unwrap().strokes.len(), 2, "and keeps the board");
    assert_eq!(s.chalk.as_ref().unwrap().status, "Clear all canceled");
    // ...and the row is gone from the picture (the layout gives the 4 px back to the board).
    let after = s.chalk.as_ref().unwrap().board_rect;
    assert!((after[3] - b[3]).abs() <= 0.5, "closing the confirm gives the board its 4 px back: {after:?} vs {b:?}");

    // `Clear all`: the second press empties the board and PERSISTS it.
    assert!(press_tag(&mut s, "clear:all", &mut rp));
    assert!(press_tag(&mut s, "confirm:all", &mut rp));
    assert!(s.chalk.as_ref().unwrap().strokes.is_empty(), "`Clear all` empties the board");
    assert!(!s.chalk.as_ref().unwrap().clear_confirm);
    // FX38: the save is debounced like 1.5.26's `scheduleSave` — flush it to observe the POST.
    s.chalk_flush_now(&mut rp);
    let posts = stub.posts();
    assert_eq!(posts.last().map(|p| p["strokes"].clone()), Some(json!([])), "the clear is persisted: {posts:?}");
}
