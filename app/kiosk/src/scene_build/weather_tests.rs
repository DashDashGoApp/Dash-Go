//! Soak fixround P1 (2026-12-08) — unit tests for `now_text`'s hum-row selector.
//! Font-free by design (the painted-text integration gate lives in
//! `tests/weather_now_text_paint.rs`); split out per the 400-line size guard.
use super::*;
use serde_json::json;

/// The C7b `#wxnow` tree shape exactly as `layout::weather_now::render_weather` builds it:
/// meta kids = [b(desc), span.sub.wx-current-metrics[feels, wind(sep, text)], span.sub(hum)].
/// The metrics wrapper SHARES the `sub` token and comes first — the soak bug (2026-12-08)
/// was the any-token match selecting it and painting feels+sep+wind into the hum row.
fn tree() -> Value {
    json!({"e":"div","kids":[
        {"e":"div","c":"ico","kids":[]},
        {"e":"div","c":"big","txt":"72°","kids":[]},
        {"e":"div","c":"meta","kids":[
            {"e":"b","txt":"Clear","kids":[]},
            {"e":"span","c":"sub wx-current-metrics","kids":[
                {"e":"span","c":"wx-metric-token wx-feels-token","txt":"Feels\u{a0}22°","kids":[]},
                {"e":"span","c":"wx-metric-token wx-wind-token","kids":[
                    {"e":"span","c":"wx-metric-sep","txt":"·","kids":[]},
                    {"t":"4\u{a0}mph"}]}]},
            {"e":"span","c":"sub","txt":"62% humidity","kids":[]}]}]})
}

#[test]
fn hum_is_the_bare_sub_span_not_the_metrics_wrapper() {
    let now = tree();
    let t = now_text(&now);
    assert_eq!(t.hum, "62% humidity", "hum row must paint the humidity span, not feels+wind");
    assert_eq!(t.feels, "Feels\u{a0}22°");
    assert_eq!(t.wind, "4\u{a0}mph");
    assert_eq!(t.desc, "Clear");
    assert_eq!(t.big, "72°");
}

#[test]
fn layout_and_paint_pick_the_same_hum_node() {
    let now = tree();
    let meta = find_cls(&now, "meta").unwrap();
    let painted = now_text(&now).hum;
    let measured = crate::layout::sidebar_wx::hum_node(meta).map(txt).unwrap_or_default();
    assert_eq!(painted, measured, "the two paths must select the SAME node");
    assert_eq!(measured, "62% humidity");
}

#[test]
fn hum_absent_renders_empty_not_the_wrapper() {
    let now = json!({"e":"div","kids":[
        {"e":"div","c":"meta","kids":[
            {"e":"b","txt":"Clear","kids":[]},
            {"e":"span","c":"sub wx-current-metrics","kids":[
                {"e":"span","c":"wx-metric-token wx-feels-token","txt":"Feels\u{a0}22°","kids":[]}]}]}]});
    assert_eq!(now_text(&now).hum, "");
}