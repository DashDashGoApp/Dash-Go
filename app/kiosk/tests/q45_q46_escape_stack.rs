//! Q45/Q46 (owner ruling D51, 2026-11-30) at the LIVE seam: `Escape` closes only the TOP surface.
//!
//! 1.5.26 has no `stopPropagation()` on any Escape handler, so one press acted on every open
//! surface. Two of those stackings exist in the native kiosk, and both used to fall through to the
//! slot's own `Escape` (`kiosk::overinput::on_key` → `OverlaySlot::close`):
//!
//! * **Q46** — a Lists text prompt (`lists-actions.js:99-102` capture) sits over `#lists`, and the
//!   shell's document-bubble listener (`:337-342`, guard `!LISTS_STATE.prompt`) saw the prompt
//!   already cleared, so the same press also closed the app. `Session::escape` (`kiosk/app_route_act.rs`)
//!   now CONSUMES the key when it cancels a prompt.
//! * **Q45** — the Control console's Quick-visibility popup (`F22k`, `c.calvis`) is the topmost
//!   surface while raised; dismissing it used to return `false`, so the slot closed the console too
//!   (`kiosk/control_route_lane.rs::escape_control`).
//!
//! Mutation check: restore either `return false` and the corresponding assertion below fails (the
//! call would then report "not consumed", which is exactly what lets `overinput::on_key` close the
//! surface underneath).
use std::io::{Read, Write};
use std::net::TcpListener;
use std::thread;

use dashgo_kiosk::data::calvis::CalVis;
use dashgo_kiosk::kiosk::app_route::Session;
use dashgo_kiosk::render::{load_faces, Replay};
use dashgo_kiosk::scene_build::lists_body::Prompt;

const VP: (f64, f64) = (1920.0, 1080.0);

fn replay() -> Replay {
    let Ok(dir) = std::env::var("DASHGO_KIOSK_FONTS") else {
        panic!("DASHGO_KIOSK_FONTS must point at the kiosk font dir (same posture as the other gates)");
    };
    Replay::new(load_faces(&dir))
}

/// A loopback server that answers every request `[]`: the two sessions below need a PORT (their
/// request lanes dial one at open), but neither assertion reads a payload — an empty list and an
/// empty calendar document are the states this test wants.
fn stub() -> u16 {
    let l = TcpListener::bind("127.0.0.1:0").expect("loopback bind");
    let port = l.local_addr().expect("local_addr").port();
    thread::spawn(move || {
        for c in l.incoming() {
            let Ok(mut c) = c else { continue };
            let mut buf = [0u8; 8192];
            let _ = c.read(&mut buf);
            let body = "[]";
            let resp = format!("HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            let _ = c.write_all(resp.as_bytes());
        }
    });
    port
}

#[test]
fn q46_escape_in_a_lists_prompt_cancels_only_the_prompt() {
    let port = stub();
    let mut rp = replay();
    let mut s = Session::open("todo", Some(port), VP, "balanced", "basic", &mut rp).expect("the To Do app opens");
    s.lists.st.prompt = Some(Prompt::add("To Do"));
    assert!(s.escape(&mut rp), "Escape is consumed by the prompt (Q46: it must not reach the shell)");
    assert!(s.lists.st.prompt.is_none(), "the prompt is gone");
    // Only ONE surface was closed: the app is still up, so its own Escape is the next press.
    assert!(!s.escape(&mut rp), "a second Escape now reaches the slot (the app closes)");
}

#[test]
fn q45_escape_closes_the_quick_visibility_popup_and_leaves_the_console() {
    let port = stub();
    let mut rp = replay();
    let mut s = Session::open("dashboard-control", Some(port), VP, "balanced", "basic", &mut rp).expect("the console opens");
    s.control.as_mut().expect("control state").calvis = Some(CalVis::default());
    assert!(s.escape(&mut rp), "the popup's dismissal consumes the key (Q45)");
    let c = s.control.as_ref().expect("control state");
    assert!(c.calvis.is_none(), "the popup is closed");
    assert!(!c.closed, "the console itself is still open — one Escape, one surface");
}

#[test]
fn q45_a_second_escape_closes_the_console_itself() {
    // Non-vacuity for the arm above: with no popup raised the console's own Escape still closes it.
    let port = stub();
    let mut rp = replay();
    let mut s = Session::open("dashboard-control", Some(port), VP, "balanced", "basic", &mut rp).expect("the console opens");
    assert!(s.escape(&mut rp), "Escape closes the console when nothing sits above it");
    assert!(s.control.as_ref().is_some_and(|c| c.closed));
}
