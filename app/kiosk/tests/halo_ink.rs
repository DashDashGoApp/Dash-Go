//! FX100 — the ring-ink shadow blit is byte-identical to the whole-layer blit.
//!
//! `render::halo` blits only the four ink spans of a cached blurred-shadow layer instead of the whole
//! pixmap. The claim "the skipped pixels are transparent, so the frames cannot differ" is checked
//! here as FRAME BYTES: the same scene is painted twice, once with the span blit
//! (`halo::set_spans(Some(true))`) and once with the whole-layer oracle (`Some(false)`), over
//!
//! * a full-frame paint (every halo pixel the Control open pays for), and
//! * a partial repaint whose window lies INSIDE the panel (the Control scroll step's shape, where the
//!   span blit touches nothing at all).
//!
//! No fixture files and no fonts: the scene is the display-list JSON shape, written inline, with the
//! shipped panel halo string.
use dashgo_kiosk::render::{halo, Replay, Scene};
use serde_json::{json, Value};

const VP: (i64, i64) = (1920, 1080);
const PANEL: [i64; 4] = [220, 80, 1480, 920];
const PANEL_SHADOW: &str = "rgba(0, 0, 0, 0.52) 0px 18px 55px 0px";

fn bx(owner: &str, r: [i64; 4], rad: i64, bg: &str, sh: &str, clip: [i64; 4]) -> Value {
    json!({ "k": "b", "owner": owner, "o": 0, "z": 0, "pos": 0, "op": 1, "zp": [], "clip": clip, "r": r,
            "bg": bg, "bw": [0, 0, 0, 0], "bs": ["none", "none", "none", "none"],
            "bc": ["rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)", "rgb(0, 0, 0)"], "rad": [rad, rad, rad, rad], "sh": sh })
}

/// The Control-open shape at 1920x1080: full-frame scrim, the haloed panel, one shadowed card. No text.
fn scene() -> Scene {
    let vp = [0, 0, VP.0, VP.1];
    let dl = json!({ "bodyBg": "rgb(18, 18, 24)", "items": [
        bx("html[0]>body[0]>div.scrim", vp, 0, "rgba(0, 0, 0, 0.6)", "", vp),
        bx("html[0]>body[0]>div#panel", PANEL, 14, "rgb(10, 10, 13)", PANEL_SHADOW, vp),
        bx("html[0]>body[0]>div#panel>button.card", [300, 300, 268, 139], 11, "rgb(30, 33, 40)",
           "rgba(0, 0, 0, 0.22) 0px 1px 2px 0px", [249, 108, 1671, 971]),
    ]});
    Scene::from_json(&dl)
}

fn painted(sc: &Scene, spans: bool) -> Vec<u8> {
    halo::set_spans(Some(spans));
    let mut rp = Replay::new(Vec::new());
    rp.paint(sc);
    let out = rp.pm.data().to_vec();
    halo::set_spans(None);
    out
}

#[test]
fn span_blit_matches_whole_layer_on_a_full_frame() {
    let sc = scene();
    assert_eq!(sc.items.len(), 3, "the inline scene must carry the scrim, the panel and the card");
    let (a, b) = (painted(&sc, true), painted(&sc, false));
    let diff = a.iter().zip(&b).filter(|(x, y)| x != y).count();
    if diff > 0 {
        let mut bb = (i64::MAX, i64::MAX, i64::MIN, i64::MIN);
        for i in (0..a.len()).step_by(4) {
            if a[i..i + 4] != b[i..i + 4] {
                let (x, y) = ((i / 4) as i64 % VP.0, (i / 4) as i64 / VP.0);
                bb = (bb.0.min(x), bb.1.min(y), bb.2.max(x), bb.3.max(y));
            }
        }
        println!("DEBUG diff bbox {:?} a[?]={:?} b[?]={:?}", bb, &a[(bb.1 * VP.0 + bb.0) as usize * 4..][..4], &b[(bb.1 * VP.0 + bb.0) as usize * 4..][..4]);
    }
    assert_eq!(diff, 0, "full-frame paint: {diff} bytes differ between the ink-span blit and the whole-layer oracle");
    // non-vacuity: the halo's ink IS on the frame (an empty layer would pass trivially)
    let ink = a.chunks_exact(4).filter(|p| p[3] != 0).count();
    assert_eq!(ink, (VP.0 * VP.1) as usize, "the opaque scrim covers the frame");
    // and the halo is outside the panel too, i.e. the layer really blitted ink across the ring
    let at = |x: usize, y: usize| a[(y * VP.0 as usize + x) * 4..][..4].to_vec();
    assert!(at(1705, 600)[0] < at(1905, 600)[0],
        "the halo darkens the pixels just outside the panel's right edge ({} vs {})", at(1705, 600)[0], at(1905, 600)[0]);
}

#[test]
fn span_blit_matches_whole_layer_on_an_interior_repaint() {
    // the Control scroll step's damage: the page port, wholly inside the panel's cleared interior
    let port = [249, 108, 1671, 971];
    // the layer the panel's 0 18px 55px halo builds: pad = ceil(3*27.5)+2 = 85, so the layer's
    // origin is (220-85, 80+18-85) = (135, 13) and its size 1651+1 x 1091+1 (halo_tests prints it)
    let spans = halo::ink_spans(PANEL[0] as f32, PANEL[1] as f32, (PANEL[0] + PANEL[2]) as f32, (PANEL[1] + PANEL[3]) as f32,
        [14.0; 4], 135.0, 13.0, 1652, 1092);
    // the spans are layer-local; the window is in frame coordinates
    let pl = [port[0] - 135, port[1] - 13, port[2] - 135, port[3] - 13];
    assert!(!spans.iter().any(|s| s[2] > s[0] && s[3] > s[1] && s[2] > pl[0] && s[0] < pl[2] && s[3] > pl[1] && s[1] < pl[3]),
        "non-vacuity: the port window {pl:?} must miss every ink span {spans:?} (else this is not the halo's zero-cost case)");
    let sc = scene();
    let mut out = Vec::new();
    for spans_on in [true, false] {
        halo::set_spans(Some(spans_on));
        let mut rp = Replay::new(Vec::new());
        rp.paint(&sc);
        let before = rp.pm.data().to_vec();
        // a real step: the card moves one pixel inside the port, so the window has work to do
        let moved: Vec<Value> = vec![
            bx("html[0]>body[0]>div.scrim", [0, 0, VP.0, VP.1], 0, "rgba(0, 0, 0, 0.6)", "", [0, 0, VP.0, VP.1]),
            bx("html[0]>body[0]>div#panel", PANEL, 14, "rgb(10, 10, 13)", PANEL_SHADOW, [0, 0, VP.0, VP.1]),
            bx("html[0]>body[0]>div#panel>button.card", [300, 301, 268, 139], 11, "rgb(30, 33, 40)",
               "rgba(0, 0, 0, 0.22) 0px 1px 2px 0px", [249, 108, 1671, 971]),
        ];
        let next = Scene::from_json(&json!({ "bodyBg": "rgb(18, 18, 24)", "items": moved }));
        rp.repaint(&next, &[port]);
        let after = rp.pm.data().to_vec();
        assert!(before != after, "the window paint must change pixels (spans_on={spans_on})");
        out.push(after);
        halo::set_spans(None);
    }
    let diff = out[0].iter().zip(&out[1]).filter(|(x, y)| x != y).count();
    assert_eq!(diff, 0, "interior-window repaint: {diff} bytes differ between the ink-span blit and the whole-layer oracle");
}

/// The oracle switch really selects the whole-layer arm: pinned here so a later "optimisation" that
/// keeps spans on when told not to cannot pass the two gates above by not having an oracle at all.
#[test]
fn the_oracle_switch_is_still_wired() {
    assert!(halo::spans_on(), "the ink-span blit is the default");
    halo::set_spans(Some(false));
    assert!(!halo::spans_on(), "set_spans(Some(false)) must select the whole-layer oracle");
    halo::set_spans(None);
    assert!(halo::spans_on(), "set_spans(None) restores the env/default decision");
}
