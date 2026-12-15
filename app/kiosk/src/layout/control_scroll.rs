//! `control_scroll` — T3(C8c) port of the Control console scroll decisions (#52/#53):
//! `app/ui/js/control-navigation.js:110-142` (`focusCtrlSection` / `clampMessagesScroll` /
//! `keepMessagesAnchor`, plus the `:144` `ctrlAfterPaint` deferral as explicit steps) and
//! `app/ui/js/control-content-osk.js:76-88` (`restoreMessagesScroll` / `stableMessageAction`).
//!
//! Pure functions of rects + scroll sizes. Two engine seams are modelled, per the C8c gate:
//! - **scrollTop assignment clamp** (WebKit `setScrollTop`): a set is clamped to
//!   `[0, Math.max(0, scrollHeight - clientHeight)]` as `Math.max(0, Math.min(v, max))`, so
//!   NaN propagates (normalized to canonical NaN — V8's `Math.max` emits a sign-flipped NaN
//!   payload that is engine-internal; only NaN-ness replays, finite values replay bit-exact).
//!   Injected *initial* scrollTop values bypass the setter, so a negative top stays readable
//!   — and `clampMessagesScroll` provably never clamps it up (only `max === 0` forces 0).
//! - **scrollIntoView({block:'nearest'})**: standard CSSOM-View near-edge semantics, top check
//!   first — element starting above the scrollport aligns its top (including taller-than-
//!   viewport), else ending below aligns its bottom, else zero delta. The result lands through
//!   the clamped assignment. The `:123` catch path (`scrollIntoView(false)`) aligns top.
use serde_json::json;

pub const CTRL_FOCUS_MARGIN: f64 = 6.0; // control-navigation.js:120 (+/-6 px visible band)

/// JS `Math.min` (NaN propagates; min(+0, -0) === -0) — Rust's `f64::min` differs on both.
pub(crate) fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a < b {
        a
    } else if a > b {
        b
    } else if a == 0.0 && b == 0.0 && a.is_sign_negative() {
        a // Math.min(+0, -0) === -0
    } else {
        b
    }
}

/// JS `Math.max` (NaN propagates; max(+0, -0) === +0).
pub(crate) fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    if a > b {
        a
    } else if a < b {
        b
    } else if a == 0.0 && b == 0.0 && !a.is_sign_negative() {
        a // Math.max(+0, -0) === +0
    } else {
        b
    }
}

/// WebKit scrollTop assignment: `set` clamps to [0, max]; NaN survives as canonical NaN
/// (matches the recorder stub's `if (s !== s) s = NaN`).
pub(crate) fn engine_set(target: f64, scroll_height: f64, client_height: f64) -> f64 {
    let max = js_max(0.0, scroll_height - client_height);
    let s = js_max(0.0, js_min(target, max));
    if s.is_nan() { f64::NAN } else { s }
}

/// clampMessagesScroll's doClamp (control-navigation.js:129-133). Negative tops are NOT
/// clamped up (no engine assignment happens for them); max === 0 does force 0.
pub fn clamp_messages_scroll(scroll_top: f64, scroll_height: f64, client_height: f64) -> f64 {
    let max = js_max(0.0, scroll_height - client_height);
    let mut v = scroll_top;
    if v > max {
        v = max;
    }
    if max == 0.0 {
        v = 0.0;
    }
    v
}

/// restoreMessagesScroll's rAF body (control-content-osk.js:79-82). `saved == None` models
/// `top == null` -> keeps the current (read at defer time, i.e. after any action moved it).
pub fn restore_messages_scroll(saved: Option<f64>, current: f64, scroll_height: f64, client_height: f64) -> f64 {
    let max = js_max(0.0, scroll_height - client_height);
    let t = match saved {
        Some(x) => x,
        None => current,
    };
    engine_set(js_max(0.0, js_min(t, max)), scroll_height, client_height)
}

pub struct FocusIn {
    pub d_exists: bool,
    pub open0: bool,        // d.open at call time (:111)
    pub page_exists: bool,
    pub page_is_messages: bool, // page.id === "ctrlpage-content" (:113)
    pub shown0: bool,       // .ctrlpage.show matched by closest() at call time
    pub open1: bool,        // d.open at the after-paint step (:117)
    pub shown1: bool,       // page still .show at the after-paint step (:117)
    pub token_stale: bool,  // token !== CTRL_SECTION_FOCUS_TOKEN (:117)
    pub state_exists: bool, // scrollRootState(page, "control-page") (:114)
    pub epoch_before: f64,
    pub epoch_now: f64,     // state.inputEpoch at the after-paint step (:118)
    /// `ctrlLiteProfile()` at `:121` — a recorded INPUT, not a paint decision: the kiosk always
    /// passes `false` (D52 paints the base tier everywhere), but the 1.5.26 replay fixture carries
    /// both branches and the gate must still reproduce the lite one.
    pub lite: bool,
    pub pr_top: f64,
    pub pr_bottom: f64,
    pub dr_top: f64,
    pub dr_bottom: f64,
    pub scroll_top: f64,
    pub scroll_height: f64,
    pub client_height: f64,
    pub siu_throws: bool, // options form throws -> scrollIntoView(false) fallback (:122-123)
}

/// Everything focusCtrlSection leaves observable: the deferred-queue length (`q`: 0 = a
/// synchronous skip happened, 1 = the after-paint step was scheduled), the scrollIntoView
/// call shape, and scrollTop before/after (None when there is no page).
#[derive(Debug, Clone)]
pub struct FocusObs {
    pub q: usize,
    pub before: Option<f64>,
    pub behavior: Option<&'static str>,
    pub block: Option<&'static str>,
    pub inline: Option<&'static str>,
    pub delta: Option<f64>,
    pub target: Option<f64>, // scrollTop + delta *before* the engine clamp
    pub final_top: Option<f64>,
}

pub fn focus_ctrl_section(i: &FocusIn) -> FocusObs {
    let before = if i.page_exists { Some(i.scroll_top) } else { None };
    let mut o = FocusObs {
        q: 0,
        before,
        behavior: None,
        block: None,
        inline: None,
        delta: None,
        target: None,
        final_top: before, // no scroll happened => scrollTop untouched
    };
    if !i.d_exists || !i.open0 {
        return o; // :111
    }
    if !i.page_exists || !i.shown0 || i.page_is_messages {
        return o; // :112-113 closest(".ctrlpage.show") null / Messages owns its anchor
    }
    o.q = 1; // ctrlAfterPaint scheduled (:116)
    if i.token_stale || !i.open1 || !i.shown1 {
        return o; // :117
    }
    if i.state_exists && i.epoch_now != i.epoch_before {
        return o; // :118 user began scrolling; never fight it (JS !== on numbers)
    }
    if i.dr_top >= i.pr_top + CTRL_FOCUS_MARGIN && i.dr_bottom <= i.pr_bottom - CTRL_FOCUS_MARGIN {
        return o; // :120 already visible inside the +/-6 px band
    }
    let (behavior, block, inline) = if i.siu_throws {
        (None, Some("start"), None) // :123 catch -> scrollIntoView(false): legacy, aligns top
    } else {
        // `:121` — `behavior: ctrlLiteProfile() ? "auto" : "smooth"`. D52 makes the predicate false
        // on every device, so the live console always asks for SMOOTH; the input stays here because
        // the recorded matrix covers both branches of the JS and is replayed bit-exactly.
        (Some(if i.lite { "auto" } else { "smooth" }), Some("nearest"), Some("nearest")) // :121-122
    };
    let a = i.dr_top - i.pr_top;
    let b = i.dr_bottom - i.pr_bottom;
    // legacy scrollIntoView(false) === block 'start': always align top. 'nearest': top check
    // first (taller-than-viewport aligns top), else bottom when it ends below, else 0 delta.
    let delta = if i.siu_throws || a < 0.0 { a } else if b > 0.0 { b } else { 0.0 };
    let target = i.scroll_top + delta;
    o.behavior = behavior;
    o.block = block;
    o.inline = inline;
    o.delta = Some(delta);
    o.target = Some(target);
    o.final_top = Some(engine_set(target, i.scroll_height, i.client_height));
    o
}

pub struct AnchorIn {
    pub page: bool,
    pub anchor: bool,
    pub before_top_null: bool, // beforeTop == null guard (:137)
    pub rect_throws: bool,     // anchor.getBoundingClientRect() throws (:139 try/catch)
    pub scroll_top: f64,
    pub anchor_top: f64,
    pub before_top: f64,
    pub scroll_height: f64,
    pub client_height: f64,
}

/// keepMessagesAnchor (control-navigation.js:136-142): guard, then two deferral steps —
/// step 1 `scrollTop += anchorTop - beforeTop` (engine clamped), step 2 the nested
/// clampMessagesScroll's doClamp. `mid` = queue length seen between the steps (always 1).
#[derive(Debug, Clone)]
pub struct AnchorObs {
    pub q: usize,
    pub mid: usize,
    pub before: Option<f64>,
    pub after1: Option<f64>,
    pub after2: Option<f64>,
}

pub fn keep_messages_anchor(i: &AnchorIn) -> AnchorObs {
    if !i.page || !i.anchor || i.before_top_null {
        return AnchorObs { q: 0, mid: 0, before: None, after1: None, after2: None };
    }
    let after1 = if i.rect_throws {
        i.scroll_top // catch(_) {} — the += never assigned
    } else {
        engine_set(i.scroll_top + (i.anchor_top - i.before_top), i.scroll_height, i.client_height)
    };
    let after2 = clamp_messages_scroll(after1, i.scroll_height, i.client_height);
    AnchorObs { q: 1, mid: 1, before: Some(i.scroll_top), after1: Some(after1), after2: Some(after2) }
}

/// stableMessageAction (control-content-osk.js:84-88): saved top is captured synchronously
/// (`page ? page.scrollTop : 0`); the action's effects (sizes + scrollTop move, engine
/// clamped) happen before the finally-restore. Rejections take the identical path — the
/// restore happens on resolve *and* reject; the caller observes `rejected`.
pub struct StableIn {
    pub page: bool,
    pub top_at_capture: f64,
    pub top_after_raw: f64, // what the action assigned (engine clamp applies)
    pub scroll_height_after: f64,
    pub client_height_after: f64,
}

#[derive(Debug, Clone)]
pub struct StableObs {
    pub captured: f64,
    pub q: usize,
    pub after_action: Option<f64>,
    pub final_top: Option<f64>,
}

pub fn stable_message_action(i: &StableIn) -> StableObs {
    let captured = if i.page { i.top_at_capture } else { 0.0 };
    if !i.page {
        return StableObs { captured, q: 0, after_action: None, final_top: None }; // restoreMessagesScroll early-return
    }
    let after = engine_set(i.top_after_raw, i.scroll_height_after, i.client_height_after);
    StableObs {
        captured,
        q: 1,
        after_action: Some(after),
        final_top: Some(restore_messages_scroll(Some(captured), after, i.scroll_height_after, i.client_height_after)),
    }
}

pub fn info() -> serde_json::Value {
    json!({ "ctrl_focus_margin": CTRL_FOCUS_MARGIN, "port": "control-navigation.js:110-142 + control-content-osk.js:76-88" })
}
