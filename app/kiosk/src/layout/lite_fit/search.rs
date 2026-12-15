//! The fit search: `complimentLiteLargestForLines` (binary search) and `complimentLiteFit`
//! (messages-lite-fit.js:159-218), the fixture-visible result object, and the width-seam
//! re-assertion helper used by the replay test.
use serde_json::{Number, Value};

use crate::layout::tier::js_number;
use crate::render::Replay;

use super::metrics::*;
use super::walk::{line_count, MeasureCtx};
/// omitted — it echoes the input metrics, which the replay test asserts by construction.
#[derive(Debug, Clone)]
pub struct LiteFit {
    pub size: i64,
    pub lines: i64,
    pub max_lines: i64,
    pub fits: bool,
    pub readable: bool,
    pub preferred_floor: f64,
    pub target_lines: i64,
}

impl LiteFit {
    /// The fixture-visible object (JS key order/content) minus `box`.
    pub fn to_value(&self) -> Value {
        Value::Object(serde_json::map::Map::from_iter([
            ("size".into(), Value::Number(Number::from(self.size))),
            ("lines".into(), Value::Number(Number::from(self.lines))),
            (
                "maxLines".into(),
                Value::Number(Number::from(self.max_lines)),
            ),
            ("fits".into(), Value::Bool(self.fits)),
            ("readable".into(), Value::Bool(self.readable)),
            ("preferredFloor".into(), js_num(self.preferred_floor)),
            (
                "targetLines".into(),
                Value::Number(Number::from(self.target_lines)),
            ),
            ("lite".into(), Value::Bool(true)),
        ]))
    }
}

/// JSON number in the shape `JSON.stringify` emits: integer when integral (48, not 48.0).
fn js_num(x: f64) -> Value {
    if x.is_finite() && x == x.trunc() && x.abs() < 9.0e15 {
        Value::Number(Number::from(x as i64))
    } else {
        Number::from_f64(x)
            .map(Value::Number)
            .unwrap_or(Value::Null) // NaN/Inf → null, like JSON.stringify
    }
}

/// `complimentLiteLargestForLines` (messages-lite-fit.js:181-192): binary search the largest size
/// in [floor, cap] that wraps into <= `target` lines and fits the height budget.
pub fn largest_for_lines(
    ctx: &mut MeasureCtx,
    text: &str,
    m: &LiteMetrics,
    target: i64,
    floor: f64,
    cap: f64,
) -> i64 {
    let fits = |ctx: &mut MeasureCtx, size: i64| -> bool {
        let sf = size as f64;
        let lines = line_count(ctx, text, sf, m, target);
        let ratio = fit_line_height(lines as f64);
        let available = js_max(
            18.0,
            m.content_height - vertical_fit_reserve(sf, lines as f64, true),
        );
        lines <= target && (lines as f64) * sf * ratio <= available
    };
    let mut low = js_floor(floor); // `let low=floor` (floors arrive integral; the search is integer)
    let mut high = js_max(low, js_floor(cap));
    let mut best: i64 = 0;
    if !fits(ctx, low as i64) {
        return 0;
    }
    while low <= high {
        let mid = ((low + high) / 2.0).floor() as i64;
        if fits(ctx, mid) {
            best = mid;
            low = (mid + 1) as f64;
        } else {
            high = (mid - 1) as f64;
        }
    }
    best
}

/// `complimentLiteFit` (messages-lite-fit.js:193-218) — the fixture anchor. Non-priority text is
/// readable only at/above the tier thresholds (else `readable:false`, i.e. dropped); priority text
/// gets floors 1-3, the priority floor on line 4, then the clamp/ellipsis emergency size.
pub fn fit(
    ctx: &mut MeasureCtx,
    text: &str,
    m: &LiteMetrics,
    minimum_lines: &Value,
    priority: bool,
    multiplier: f64,
) -> LiteFit {
    let floors = reading_floors(&m.tier, multiplier);
    let caps = visual_caps(m, multiplier);
    let max_target = if priority {
        MAX_LINES
    } else {
        MAX_TARGET_LINES
    };
    let min = js_number(minimum_lines);
    let first_target = js_max(
        1.0,
        js_min(
            max_target as f64,
            if min == 0.0 || min.is_nan() { 1.0 } else { min },
        ),
    ) as i64;
    for target in first_target..=max_target {
        let floor = if target <= 3 {
            floors[(target - 1) as usize]
        } else {
            js_max(
                floors[2],
                readable_threshold(&m.tier, "priority", multiplier),
            )
        };
        let size = largest_for_lines(ctx, text, m, target, floor, caps[(target - 1) as usize]);
        if size != 0 {
            let lines = js_min(
                target as f64,
                line_count(ctx, text, size as f64, m, target) as f64,
            );
            return LiteFit {
                size,
                lines: lines as i64,
                max_lines: if target <= 3 { 3 } else { 4 },
                fits: true,
                readable: true,
                preferred_floor: floor,
                target_lines: target,
            };
        }
    }
    if !priority {
        // Three-line reading floor one last time; below the drop threshold the pick is dropped.
        let drop_floor = readable_threshold(&m.tier, "drop", multiplier);
        let size = largest_for_lines(ctx, text, m, 3, drop_floor, caps[2]);
        if size != 0 {
            let lines = js_min(3.0, line_count(ctx, text, size as f64, m, 3) as f64);
            return LiteFit {
                size,
                lines: lines as i64,
                max_lines: 3,
                fits: true,
                readable: true,
                preferred_floor: drop_floor,
                target_lines: 3,
            };
        }
        return LiteFit {
            size: 0,
            lines: 3,
            max_lines: 3,
            fits: false,
            readable: false,
            preferred_floor: drop_floor,
            target_lines: 3,
        };
    }
    let priority_floor = readable_threshold(&m.tier, "priority", multiplier);
    let reserve = vertical_fit_reserve(priority_floor, 4.0, true);
    let emergency = js_max(
        HARD_FLOOR,
        js_min(
            priority_floor,
            js_floor(js_max(18.0, m.content_height - reserve) / (4.0 * fit_line_height(4.0))),
        ),
    );
    LiteFit {
        size: emergency as i64,
        lines: 4,
        max_lines: 4,
        fits: false,
        readable: true,
        preferred_floor: priority_floor,
        target_lines: 4,
    }
}

/// Float fields of a LiteFit as IEEE-754 big-endian hex (the replay compares bit-exactly).
pub fn float_fields_hex(f: &LiteFit) -> [String; 1] {
    [format!("{:016x}", f.preferred_floor.to_bits())]
}

/// `radar::f64_from_hex` counterpart for f32 width-probe bits.
pub fn f32_from_hex(s: &str) -> f32 {
    f32::from_bits(u32::from_str_radix(s, 16).expect("fixture hex field"))
}

/// The seam check: T2 `measure` must return the width bits the recorder's oracle answered with.
pub fn assert_width_probe(m: &mut Replay, probes: &Value) -> usize {
    let arr = probes.as_array().expect("widthProbe array");
    for p in arr {
        let (text, stack) = (p["text"].as_str().unwrap(), p["stack"].as_str().unwrap());
        let px = p["px"].as_f64().unwrap() as f32;
        let want = f32_from_hex(p["wHex"].as_str().unwrap());
        let got: f32 = m.measure(text, stack, 800, px, 0.0).width; // measured run width is f32
        assert_eq!(
            got.to_bits(),
            want.to_bits(),
            "width probe {text:?} @{px}px {stack}: rust {got} oracle {}",
            want
        );
    }
    arr.len()
}