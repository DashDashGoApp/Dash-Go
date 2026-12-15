//! `scroll_policy` — T3(C6c) glue: shared JS-number semantics for the scroll-policy ports, the
//! D32 skipped-workaround list, and the boot "go to current week" decision (T3a #51).
//!
//! The three state machines live in `scroll_anchor` (settings-scroll-lifecycle.js capture/restore),
//! `scroll_idle` (settings-idle-scroll.js idle-return controller) and `scroll_geo`
//! (settings-calendar-geometry.js Control geometry anchors + transaction). They are gated by
//! `tests/layout_scroll_idle.rs` + `tests/layout_scroll_policy.rs` against fixtures recorded by the
//! `scroll-anchor`, `idle-scroll` and `scroll-geo` recorder presets (fake clock, metric tables).
//!
//! ## Skipped WebKit workarounds (owner rule D32 — NOT parity targets)
//! The fixtures record what 1.5.26 JS does, including these WebKit-only mechanics. The Rust gate
//! filters these decision kinds out of the comparison; the list is explicit (see `skip_decision`):
//! 1. `arm|cancel|fire` with delay == 400 (DASH_SCROLL_RETURN_PREWARM_MS): settings-idle-scroll.js:111
//!    re-arms the idle timer 400 ms after warming the week-cull window before a FAR return, because a
//!    native-smooth scroll of >1.5 viewports janks on WebKitGTK until the rows are prebuilt. Native
//!    scrolling has no such cost, so the Rust controller returns at the idle deadline itself.
//!    User-visible policy kept: after the configured idle seconds the calendar returns to today.
//! 2. `arm|cancel|fire` with delay == `D - min(400, max(1, D-1))` where D is the idle delay
//!    (settings-idle-scroll.js:135-138): the prewarm-lead timer that warms cull rows 400 ms before
//!    the deadline fires. Same reason; the deadline (comparable `arm` with delay D) is unchanged.
//! 3. `prewarm` (settings-idle-scroll.js:109/:127 opts.prewarm -> calendarWeekCullPrewarmAt) and
//!    4. `clearPrewarm` (:62): the week-cull warm-window calls. Native cull warming is a scroll-engine
//!    concern (T4) built on the already-ported C6a `cull` decisions; scheduling them here is only for
//!    WebKit smooth-scroll smoothness. User-visible behaviour unchanged.
//! 5. `jump`: verifyReturn's "native smooth scroll was interrupted, jump to the numeric target"
//!    fallback (settings-idle-scroll.js:100-102 + the 700 ms verify timer's fallback use). The 700 ms
//!    timer itself is kept as an arrival CHECK (arm/cancel/fire with d=700 stay comparable); only the
//!    fallback scrollTop write is skipped. The recorder asserts fixtures never leave a smooth return
//!    un-arrived when the check fires, so this kind never appears in a fixture stream.
//! Not ported at all (never in fixtures): boot.js:133-137 `scrollTop = home + 1` then a rAF back
//! ("tiny nudge to force scroll init" — WebKitGTK defers scroll-layer setup until first touch; native
//! scrolling is initialized) and its boot.js:137-138 retry loop (`setTimeout` up to 40 tries waiting
//! for first render — native renders synchronously). The user-visible boot decision that remains is
//! exactly `boot_current_week`, below.
use serde_json::Value;

/// `Number(x)` for the fixture JSON value domains (numbers, strings, null, booleans).
pub fn js_num(v: &Value) -> f64 {
    match v {
        Value::Number(n) => n.as_f64().unwrap_or(f64::NAN),
        Value::String(s) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else if let Ok(i) = t.parse::<i64>() {
                i as f64
            } else if let Ok(f) = t.parse::<f64>() {
                if f.is_finite() || t.to_lowercase().contains("inf") { f } else { f64::NAN }
            } else {
                f64::NAN
            }
        }
        Value::Bool(true) => 1.0,
        Value::Bool(false) => 0.0,
        Value::Null => 0.0,
        _ => f64::NAN,
    }
}

/// `Math.round` is half-toward-+inf; Rust's `f64::round` is half-away. Same rule as C5a.
pub fn js_round(x: f64) -> f64 {
    (x + 0.5).floor()
}

/// The idle-return delay `dashboardScrollReturnDelay()` (settings-idle-scroll.js:28-31):
/// `Math.max(1, isFinite(s) && s > 0 ? s : 35) * 1000`.
/// FX75 (Q20, owner-approved deliberate delta): an explicit `snapBackSeconds: 0` means SNAP-BACK
/// OFF, resolved to the `0.0` sentinel that `scroll_idle::IdleCtl::arm` reads as "never arm"
/// (1.5.26's `> 0` test sent 0 to the 35 s default, so a user who set 0 got a 35 s auto-return).
/// A missing/null/junk/negative value keeps the 35 s default; the Control console offers no field
/// for this key, so 0 only ever arrives from a hand-edited `settings.json`.
pub fn return_delay_ms(seconds: f64) -> f64 {
    if return_off(seconds) {
        return 0.0; // off: no idle timer at all (see `IdleCtl::arm`)
    }
    let s = if seconds.is_finite() && seconds > 0.0 { seconds } else { 35.0 };
    s.max(1.0) * 1000.0
}

/// FX75/Q20: `true` when a resolved delay means snap-back is OFF (the `0` setting), not "return
/// immediately" — `arm` must not schedule anything.
pub fn return_off(seconds: f64) -> bool {
    seconds == 0.0
}

/// D32 filter: decisions the Rust port intentionally does not emit. `delay_policy.0` is the
/// case's idle delay D (ms) used for the lead-timer delay of item 2 in the module docs.
pub fn skip_decision(d: &Value, idle_delay: f64) -> bool {
    let t = d.get("t").and_then(Value::as_str).unwrap_or("");
    let lead = idle_delay - 400.0f64.min((idle_delay - 1.0).max(1.0));
    match t {
        "prewarm" | "clearPrewarm" | "jump" => true,
        "arm" | "cancel" | "fire" => {
            let ms = d.get("d").and_then(Value::as_f64).unwrap_or(f64::NAN);
            ms == 400.0 || ms == lead
        }
        _ => false,
    }
}

/// Boot "go to current week" (boot.js:130-142, T3a #51) as the surviving decision: when the
/// calendar content first exists (scrollHeight > clientHeight) the list is positioned at the top of
/// `#currentweek`; the home target for the idle controller becomes that same top
/// (`setCalendarScrollHomeTop(#currentweek.offsetTop)`). The `scrollTop = home + 1` nudge + rAF
/// settle + the 40-try wait-for-render loop are WebKit-only boot mechanics and are NOT ported
/// (see the module docs; the user-visible result — list lands on the current week at boot — is).
#[derive(Debug, PartialEq)]
pub struct BootScrollDecision {
    pub scroll_top: f64,
    pub home_top: f64,
}

pub fn boot_current_week(scroll_height: f64, client_height: f64, current_week_offset_top: f64) -> Option<BootScrollDecision> {
    if !(scroll_height > client_height) {
        return None; // content not present yet; the nudge/retry loop that waits is not ported
    }
    let home = current_week_offset_top;
    Some(BootScrollDecision { scroll_top: home, home_top: home })
}

/// Strict JSON reader for the layout fixtures: numbers go through `f64::from_str` (correctly
/// rounded). serde_json 1.0.154's fast float path parses one of the literals recorded in these
/// fixtures one ulp low (`1.0001000000000033`, scroll_anchor's edgeBottom rel), which would show
/// up as a false port failure against the bit-exact f64 the Rust port emits. Everything the
/// fixture's shortest-form numbers round-trip to is identical to `serde_json::from_str`.
pub fn load_json_strict(text: &str) -> Value {
    let b: Vec<char> = text.chars().collect();
    let mut p = 0usize;
    fn skip(b: &[char], p: &mut usize) {
        while *p < b.len() && b[*p].is_whitespace() {
            *p += 1;
        }
    }
    fn val(b: &[char], p: &mut usize) -> Value {
        skip(b, p);
        match b[*p] {
            '{' => {
                *p += 1;
                let mut map = serde_json::Map::new();
                skip(b, p);
                if b[*p] == '}' {
                    *p += 1;
                    return Value::Object(map);
                }
                loop {
                    skip(b, p);
                    let k = match b[*p] {
                        '"' => {
                            *p += 1;
                            str_of(b, p)
                        }
                        c => panic!("object key starts with {c}"),
                    };
                    skip(b, p);
                    assert_eq!(b[*p], ':');
                    *p += 1;
                    map.insert(k, val(b, p));
                    skip(b, p);
                    match b[*p] {
                        ',' => *p += 1,
                        '}' => {
                            *p += 1;
                            return Value::Object(map);
                        }
                        c => panic!("object after value: {c}"),
                    }
                }
            }
            '[' => {
                *p += 1;
                let mut arr: Vec<Value> = vec![];
                skip(b, p);
                if b[*p] == ']' {
                    *p += 1;
                    return Value::Array(arr);
                }
                loop {
                    arr.push(val(b, p));
                    skip(b, p);
                    match b[*p] {
                        ',' => *p += 1,
                        ']' => {
                            *p += 1;
                            return Value::Array(arr);
                        }
                        c => panic!("array after value: {c}"),
                    }
                }
            }
            '"' => {
                *p += 1;
                Value::String(str_of(b, p))
            }
            't' => {
                assert!(b[*p..].starts_with(&['t', 'r', 'u', 'e']));
                *p += 4;
                Value::Bool(true)
            }
            'f' => {
                assert!(b[*p..].starts_with(&['f', 'a', 'l', 's', 'e']));
                *p += 5;
                Value::Bool(false)
            }
            'n' => {
                assert!(b[*p..].starts_with(&['n', 'u', 'l', 'l']));
                *p += 4;
                Value::Null
            }
            _ => {
                let st = *p;
                while *p < b.len() && "-+.eE0123456789".contains(b[*p]) {
                    *p += 1;
                }
                let tok: String = b[st..*p].iter().collect();
                let x: f64 = tok.parse().unwrap_or_else(|_| panic!("bad number token {tok:?}"));
                if x.fract() == 0.0 && x.abs() < 9.0e15 {
                    Value::Number(serde_json::Number::from(x as i64))
                } else {
                    Value::Number(serde_json::Number::from_f64(x).unwrap())
                }
            }
        }
    }
    fn str_of(b: &[char], p: &mut usize) -> String {
        let mut s = String::new();
        loop {
            match b[*p] {
                '"' => {
                    *p += 1;
                    return s;
                }
                '\\' => {
                    *p += 1;
                    s.push(match b[*p] {
                        'n' => '\n',
                        't' => '\t',
                        'r' => '\r',
                        'b' => '\u{8}',
                        'f' => '\u{c}',
                        'u' => {
                            let hex: String = b[*p + 1..*p + 5].iter().collect();
                            *p += 4;
                            char::from_u32(u32::from_str_radix(&hex, 16).unwrap()).unwrap_or('\u{fffd}')
                        }
                        c => c,
                    });
                    *p += 1;
                }
                c => s.push(c),
            }
            *p += 1;
        }
    }
    let v = val(&b, &mut p);
    skip(&b, &mut p);
    assert_eq!(p, b.len(), "trailing JSON");
    v
}
