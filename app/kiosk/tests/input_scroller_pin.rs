// K1 review pin (D38 re-pin): the fling is no longer placeholder physics — it is the WebKit
// closed form at tag webkitgtk-2.52.6 — but an accidental change to the decay/integration or
// the frame clock must still show up. This pins the end state (wall stop time, fling service
// frame count and bit-exact landed offset) of one standard flick pumped on the kiosk main-loop
// timeline (one 4 ms tick; events applied at their tick, then step): 3×(40 px/16 ms) samples ⇒
// the 150 ms window velocity is 120 px / 0.032 s = 3750 px/s from top 120. 63 service frames =
// the first frame k with |offset_k − offset_{k−1}| < 1 px; top = round(120 + 937.5·(1−e^−4.2))
// = round(1043.44) = 1043. If FRAME_MS, TICK_MS or the port ever changes, re-derive all three
// values from the closed form, don't just re-run.
use dashgo_kiosk::input::scroll_tuning as tune;
use dashgo_kiosk::input::scroller::Scroller;

#[test]
fn standard_flick_end_state_is_pinned() {
    let mut sc = Scroller::new(5000.0, 500.0);
    sc.on_down(0, 900.0);
    let moves: [(u64, f64); 3] = [(16, 860.0), (32, 820.0), (48, 780.0)];
    let mut m = 0;
    let mut t = 0;
    let mut frames = 0;
    let mut prev = sc.top();
    let mut stop_t = 0;
    loop {
        t += tune::TICK_MS;
        while m < moves.len() && moves[m].0 == t { sc.on_move(t, moves[m].1); m += 1; }
        if t == 64 { sc.on_up(t, 780.0); }
        let now = sc.step(t);
        if t > 64 && now != prev { frames += 1; } // drag-phase moves are not fling frames
        prev = now;
        if t > 64 && !sc.is_moving() { stop_t = t; break; }
        assert!(t < 20_000);
    }
    eprintln!("PIN stop_t={stop_t} frames={frames} top_bits={:#x} top={}", sc.top().to_bits(), sc.top());
    assert_eq!((stop_t, frames, sc.top().to_bits()), (PIN_T, PIN_FRAMES, PIN_TOP_BITS));
}
const PIN_T: u64 = 1112;           // wall ms the stop rule fires on the 4 ms tick accumulator
const PIN_FRAMES: u32 = 63;        // display frames serviced (elapsed = 63 * 1000/60 ms)
const PIN_TOP_BITS: u64 = 0x40904c0000000000; // 1043.0 px — integer landing (kinetic :107)
