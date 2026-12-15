//! `pick` — the rotate step as a pure function: the readable-drop loop of
//! `pickReadableCompliment` (`app/ui/js/messages-schedule.js:165-205`) plus the history push
//! of `recordMessagePick` (`messages-core.js:202-207), driven by `fairMessageCandidates`
//! and `adjustedMessageWeights` (`messages-core.js:208-247`). Injected clock and RNG; no
//! global state. `super`'s module comment is the decision table with every citation.

use super::item::{MessageItem, MessageKind};
use super::jsval::{code_points, display_text, or_one};
use super::state::{MESSAGE_EXACT_COOLDOWN, RotationState};

/// `weight *= 0.05` for the exact item just shown (`messages-core.js:239`).
pub const MESSAGE_EXACT_PENALTY: f64 = 0.05;
/// `weight *= 0.60` for the last pick's category, non-priority items only (:240).
pub const LAST_CATEGORY_PENALTY: f64 = 0.60;
/// `weight *= 0.42` for feed items when the recent window is feed-heavy (:242).
pub const FEED_DIET_PENALTY: f64 = 0.42;
/// `weight *= 1.85` for default/custom items when the recent window is feed-heavy (:243).
pub const DEFAULTISH_BOOST: f64 = 1.85;
/// Feed-heaviness is measured over the last 8 picks; 5+ feed categories is heavy (:242).
pub const FEED_DIET_WINDOW: usize = 8;
pub const FEED_HEAVY_MIN: usize = 5;
/// The category-spacing rule looks at the last 2 picks (:217-222).
pub const LAST_CATEGORY_WINDOW: usize = 2;
/// `Math.min(3, candidates.length)` / `candidates.length <= 4` in the cooldown filter (:214).
pub const COOLDOWN_KEEP_MIN: usize = 3;
pub const SMALL_POOL_MAX: usize = 4;
/// Weight floor applied twice by design: once in `adjustedMessageWeights`, once in the
/// cumulative subtraction loop (`messages-schedule.js:176-178`).
pub const WEIGHT_FLOOR: f64 = 0.01;
/// Weighted attempts before the shortest-non-priority fallback (`messages-schedule.js:183`).
pub const READABLE_ATTEMPTS: usize = 4;

/// `mulberry32` — the seeded `Math.random` the recorder drives the JS lane with, so the
/// *sequence* of draws matches; V8's own `Math.random` is not reproducible and is not
/// ported. Only the count and order of draws (`messages-schedule.js:177`) are the contract.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PickRng {
    a: u32,
}

impl PickRng {
    pub fn new(seed: u32) -> PickRng {
        PickRng { a: seed }
    }

    /// The generator's internal state, for resuming a session across process restarts.
    pub fn state(&self) -> u32 {
        self.a
    }

    /// One `[0, 1)` draw. `Math.imul` keeps only the low 32 bits of the product, which is
    /// what `wrapping_mul` does; the signed/unsigned round-trips in JS are bit-preserving.
    pub fn next_f64(&mut self) -> f64 {
        self.a = self.a.wrapping_add(0x6D2B_79F5);
        let a = self.a;
        let t = a ^ (a >> 15);
        let t = t.wrapping_mul(1 | a);
        let u = t ^ (t >> 7);
        let t = u.wrapping_mul(61 | t).wrapping_add(t) ^ t;
        ((t ^ (t >> 14)) as f64) / 4294967296.0
    }
}

/// The readable verdict: in 1.5.26 this is `complimentLiteFit(displayText, metrics, 1,
/// {priority}).readable` (`messages-schedule.js:186`), i.e. the Lite fit planner. G6a ports
/// only the *gate logic*, so the planner arrives as an injected trait; the recorder's rule
/// is [`CodePointReadable`]. Priority items are never dropped by the gate, only by
/// eligibility — the gate itself sees the same text either way.
pub trait Readable {
    /// FX42: `&mut` so a gate may consult the engine (the lane's planner measures text) on a
    /// memo miss; a memo-only gate simply ignores the mutability.
    fn readable(&mut self, item: &MessageItem) -> bool;
}

/// The recorder's stand-in gate: readable iff the display text fits `max_chars` code points.
pub struct CodePointReadable(pub usize);

impl Readable for CodePointReadable {
    fn readable(&mut self, item: &MessageItem) -> bool {
        code_points(&display_text(&item.text)) <= self.0
    }
}

/// What one rotate step did, for tests and diagnostics: the candidate keys and adjusted
/// weights of the *last* weighted attempt (the JS evidence wrappers record the same), every
/// draw in order, the chosen candidate's index in that last attempt, and the keys dropped
/// as unreadable.
#[derive(Clone, Debug, Default)]
pub struct PickTrace {
    pub candidates: Vec<String>,
    pub weights: Vec<f64>,
    pub draws: Vec<f64>,
    pub attempts: usize,
    pub used_fallback: bool,
    pub chosen_index: i64,
    pub dropped: Vec<String>,
}

/// The rotate step's result: the item to render (`None` = keep the current message, which
/// is what 1.5.26 does when nothing readable is left, `messages-schedule.js:204`).
#[derive(Clone, Debug)]
pub struct PickOutcome {
    pub choice: Option<MessageItem>,
    pub trace: PickTrace,
}

fn is_excluded(state: &RotationState, dropped: &[String], key: &str) -> bool {
    state.is_unreadable(key) || dropped.iter().any(|k| k == key)
}

/// `fairMessageCandidates` (`messages-core.js:208-224`): the recent-history candidate
/// filter. The exact-repeat cooldown is a *preference* — it only removes recent keys while
/// enough alternatives remain — and the last-two-category rule only fires when the last two
/// picks shared a category.
pub fn fair_message_candidates<'a>(state: &RotationState, pool: &[&'a MessageItem]) -> Vec<&'a MessageItem> {
    let recent = state.recent();
    let mut candidates: Vec<&MessageItem> = pool.to_vec();
    if candidates.len() > 1 {
        let start = recent.len().saturating_sub(MESSAGE_EXACT_COOLDOWN);
        let keys = &recent[start..];
        let no_recent: Vec<&MessageItem> =
            candidates.iter().copied().filter(|c| !keys.iter().any(|e| e.key == c.key)).collect();
        if no_recent.len() >= COOLDOWN_KEEP_MIN.min(candidates.len())
            || (candidates.len() <= SMALL_POOL_MAX && !no_recent.is_empty())
        {
            candidates = no_recent;
        }
    }
    if recent.len() >= LAST_CATEGORY_WINDOW {
        let n = recent.len();
        let (a, b) = (&recent[n - 2], &recent[n - 1]);
        if a.category == b.category {
            let alt: Vec<&MessageItem> = candidates
                .iter()
                .copied()
                .filter(|c| c.priority || c.category != a.category)
                .collect();
            if !alt.is_empty() {
                candidates = alt;
            }
        }
    }
    if candidates.is_empty() { pool.to_vec() } else { candidates }
}

/// `adjustedMessageWeights` (`messages-core.js:225-247`), a parallel array in candidate
/// order. `last_key` is JS's `_lastCompItem && _lastCompItem.key`, i.e. the item the lane
/// actually rendered last (not merely the last history entry).
pub fn adjusted_message_weights(
    state: &RotationState,
    candidates: &[&MessageItem],
    last_key: Option<&str>,
) -> Vec<f64> {
    let recent = state.recent();
    let last_cat = recent.last().map(|e| e.category.as_str()).unwrap_or("");
    let start = recent.len().saturating_sub(FEED_DIET_WINDOW);
    let feed_heavy =
        recent[start..].iter().filter(|e| e.category.starts_with("feed:")).count() >= FEED_HEAVY_MIN;
    let has_defaultish = candidates
        .iter()
        .any(|c| matches!(c.kind, MessageKind::Default | MessageKind::Custom));
    candidates
        .iter()
        .map(|c| {
            let mut weight = WEIGHT_FLOOR.max(or_one(c.weight));
            if Some(c.key.as_str()) == last_key {
                weight *= MESSAGE_EXACT_PENALTY;
            }
            if c.category == last_cat && !c.priority {
                weight *= LAST_CATEGORY_PENALTY;
            }
            if let Some(pref) = state.less_for(&c.category)
                && pref != 0.0 && !pref.is_nan() {
                    weight *= 0.25f64.max(1.0f64.min(or_one(pref)));
                }
            if feed_heavy && has_defaultish && c.category.starts_with("feed:") {
                weight *= FEED_DIET_PENALTY;
            }
            if feed_heavy && matches!(c.kind, MessageKind::Default | MessageKind::Custom) {
                weight *= DEFAULTISH_BOOST;
            }
            weight
        })
        .collect()
}

/// The weighted draw of `choose` inside `pickReadableCompliment`
/// (`messages-schedule.js:174-180`): one `Math.random` per call, cumulative subtraction in
/// candidate order, first index whose running remainder reaches 0 wins, and the last
/// candidate wins if floating-point drift never gets there.
fn choose<'a>(
    state: &RotationState,
    list: &[&'a MessageItem],
    rng: &mut PickRng,
    trace: &mut PickTrace,
) -> Option<(&'a MessageItem, usize, Vec<*const MessageItem>)> {
    if list.is_empty() {
        return None;
    }
    let candidates = fair_message_candidates(state, list);
    let weights = adjusted_message_weights(state, &candidates, state.last_key.as_deref());
    trace.candidates = candidates.iter().map(|c| c.key.clone()).collect();
    trace.weights = weights.clone();
    let ptrs: Vec<*const MessageItem> = candidates.iter().map(|c| *c as *const MessageItem).collect();
    let total = weights.iter().fold(0.0f64, |s, w| s + WEIGHT_FLOOR.max(or_one(*w)));
    let draw = rng.next_f64();
    trace.draws.push(draw);
    let mut r = draw * total;
    let mut idx = candidates.len() - 1;
    for (i, w) in weights.iter().enumerate() {
        r -= WEIGHT_FLOOR.max(or_one(*w));
        if r <= 0.0 {
            idx = i;
            break;
        }
    }
    Some((candidates[idx], idx, ptrs))
}

/// One rotate step: `pickReadableCompliment()` immediately followed by the
/// `recordMessagePick(chosen)` the call site performs (`messages-schedule.js:211-213`,
/// `messages-rotation.js`' swap). History and the drop memory are updated in `state`;
/// `now_ms` is both the eligibility clock and the history timestamp (`Date.now()`).
/// Returns the choice — `None` means the caller keeps the current message — and the new state
/// is the mutated `state` (`pick_next(state, pool, now, rng)` in the task's shape).
pub fn pick_next<G: Readable + ?Sized>(
    state: &mut RotationState,
    pool: &[MessageItem],
    now_ms: f64,
    rng: &mut PickRng,
    gate: &mut G,
) -> PickOutcome {
    let mut trace = PickTrace { chosen_index: -1, ..Default::default() };
    if pool.is_empty() {
        state.last_key = None;
        return PickOutcome { choice: None, trace };
    }
    let mut dropped_now: Vec<String> = Vec::new();
    let mut last_ptrs: Vec<*const MessageItem> = Vec::new();
    let mut choice: Option<&MessageItem> = None;
    for _attempt in 0..READABLE_ATTEMPTS {
        let list: Vec<&MessageItem> =
            pool.iter().filter(|c| !is_excluded(state, &dropped_now, &c.key)).collect();
        let picked = choose(state, &list, rng, &mut trace);
        trace.attempts += 1;
        let Some((item, idx, ptrs)) = picked else { break };
        last_ptrs = ptrs;
        if gate.readable(item) {
            trace.chosen_index = idx as i64;
            choice = Some(item);
            break;
        }
        trace.dropped.push(item.key.clone());
        dropped_now.push(item.key.clone());
        state.mark_unreadable(&item.key);
    }
    if choice.is_none() {
        // Every weighted attempt dropped: the shortest remaining eligible non-priority
        // message is the last chance (`messages-schedule.js:196-203`).
        let mut cands: Vec<&MessageItem> = pool
            .iter()
            .filter(|c| !c.priority && !is_excluded(state, &dropped_now, &c.key))
            .collect();
        cands.sort_by_key(|c| c.text_length()); // stable, like V8's Array#sort
        if let Some(fallback) = cands.first() {
            trace.used_fallback = true;
            if gate.readable(fallback) {
                trace.chosen_index = last_ptrs
                    .iter()
                    .position(|p| *p as usize == *fallback as *const MessageItem as usize)
                    .map_or(-1, |i| i as i64);
                choice = Some(fallback);
            } else {
                trace.dropped.push(fallback.key.clone());
                state.mark_unreadable(&fallback.key);
            }
        }
    }
    let Some(item) = choice else {
        return PickOutcome { choice: None, trace };
    };
    state.last_key = Some(item.key.clone());
    state.record_pick(item, now_ms);
    PickOutcome { choice: Some(item.clone()), trace }
}

/// `CONFIG.complimentSeconds` (`app/ui/js/config-defaults.js:40`): the minimum dwell.
pub const DELAY_MIN_SEC: f64 = 18.0;
/// Words below this cost no extra dwell (`config-defaults.js:42`).
pub const DELAY_WORD_THRESHOLD: usize = 10;
/// ... and each further step of 8 words (`config-defaults.js:43`) adds 2 s (:44) up to 45 s (:45).
pub const DELAY_WORD_STEP: usize = 8;
pub const DELAY_STEP_SEC: f64 = 2.0;
pub const DELAY_MAX_SEC: f64 = 45.0;

/// `messageWordCount` (`messages-schedule.js:71-74`): `/[A-Za-z0-9]+(?:['’][A-Za-z0-9]+)?/g`.
pub fn message_word_count(text: &str) -> usize {
    let b: Vec<char> = text.trim().chars().collect();
    let is_word = |c: char| c.is_ascii_alphanumeric();
    let is_apos = |c: char| c == '\'' || c == '\u{2019}';
    let mut n = 0;
    let mut i = 0;
    while i < b.len() {
        if !is_word(b[i]) {
            i += 1;
            continue;
        }
        let mut j = i + 1;
        while j < b.len() && is_word(b[j]) {
            j += 1;
        }
        if j + 1 < b.len() && is_apos(b[j]) && is_word(b[j + 1]) {
            j += 2;
            while j < b.len() && is_word(b[j]) {
                j += 1;
            }
        }
        n += 1;
        i = j;
    }
    n
}

/// `complimentDelayMs` (`messages-schedule.js:75-83`) with the shipped defaults.
pub fn compliment_delay_ms(text: &str) -> f64 {
    let extra_words = message_word_count(text).saturating_sub(DELAY_WORD_THRESHOLD);
    let extra = if extra_words > 0 {
        extra_words.div_ceil(DELAY_WORD_STEP) as f64 * DELAY_STEP_SEC
    } else {
        0.0
    };
    DELAY_MAX_SEC.min(DELAY_MIN_SEC + extra) * 1000.0
}

/// `clockSafeComplimentDelay` (`messages-fit.js:386-397`): when the seconds clock is live,
/// land the fade 60-120 ms after a second boundary so no fade frame shares a tick.
pub fn clock_safe_compliment_delay(now_ms: f64, delay: f64, show_seconds: bool, lite_profile: bool) -> f64 {
    let delay = if delay == 0.0 || delay.is_nan() { 500.0 } else { delay };
    let delay = 500.0f64.max(delay);
    if !(show_seconds && lite_profile) {
        return delay;
    }
    let projected = (now_ms + delay) % 1000.0;
    if projected < 60.0 || projected > 120.0 {
        return delay + (1000.0 - projected) + 60.0;
    }
    delay
}
