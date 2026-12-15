//! `messages` — how 1.5.26 chooses the next rotating message, ported as pure functions.
//! G6a is the picking logic only: nothing here is wired into the run loop or painting, and
//! the Lite fit planner (`complimentLiteFit`) is an injected [`pick::Readable`] gate.
//! Proven against the real lane by `tests/message_pick.rs` replaying
//! `fixtures/messages/pick_replay.json`, recorded by `tools/recorder/record_message_pick.mjs`.
//!
//! ## Decision table
//!
//! Inputs, per rotate step: the pool for this instant (`pool::eligible_pool` from
//! `assemble_comp_list` + the eligibility filter, `messages-core.js:66-111`), the persisted
//! recent history and per-category prefs (`state`, `messages-core.js:131-204`), the last
//! rendered item (`_lastCompItem`), the wall clock, and one seeded draw stream.
//!
//! | Question | Answer | Cite |
//! | --- | --- | --- |
//! | Which source wins? | None is privileged: temp, scheduled, custom, edited default, feed and birthday entries are concatenated into one `COMP_LIST` (temp, scheduled, custom, default, feed, birthday) and enter the same weighted draw. | `messages-schedule.js:146-149` |
//! | Priority | `kind` temporary/scheduled/birthday ⇒ `priority: true`: exempt from the category-spacing penalty and never eligible for the last-chance fallback. | `messages-core.js:56`, `messages-schedule.js:196` |
//! | Time of day | item `when` must contain the local bucket (`latenight` <4, `earlymorning` <8, `morning` <12, `afternoon` <17, `evening` <21, else `night`). | `messages-core.js:10-18,76` |
//! | Date pin | item `date` (`MM-DD`) must equal today. | `messages-core.js:69,77` |
//! | Holiday | a `holiday` item needs a today calendar context; `holidayOverlap:true` needs ≥2 contexts, `false` opts out of them; `%holiday%` is replaced by the display name, and the item is dropped if there is no name. A holiday day re-scales holiday weights to 40% of the rotation (60% if a `holidayMajor` entry is eligible). | `messages-holidays.js:39-67`, `messages-core.js:78-83,100-102` |
//! | `share` | an entry with numeric `share` gets `1.55·f·fixedSum/(1−f)` where `f = clamp(share, 0.01, 0.9)` and `fixedSum` is the weight total of the non-share entries; `share` is then deleted. | `messages-core.js:86-98` |
//! | Fallback pool | if nothing is eligible at all, the anytime/undated/non-holiday built-ins are used. | `messages-core.js:104-109` |
//! | Cooldown | drop candidates whose key is among the last `MESSAGE_EXACT_COOLDOWN=24` history keys — but only if ≥`min(3, len)` alternatives remain, or the pool is ≤4 and any remain; otherwise keep the whole pool. | `messages-core.js:211-216` |
//! | Category spacing | if the last **two** picks shared a category, keep only priority items or items of another category (when any exist). | `messages-core.js:217-222` |
//! | Weights | `max(0.01, weight‖1)`, then ×0.05 if it is the exact last-rendered item, ×0.60 if it shares the last pick's category (non-priority), ×`clamp(prefs.less[category], 0.25, 1)` when that pref is set, and in a feed-heavy window (≥5 of the last 8 picks are `feed:*`) ×0.42 for feed items plus ×1.85 for default/custom items — the feed discount only when the pool also has a default/custom item. | `messages-core.js:233-243` |
//! | Draw | `total = Σ max(0.01, wᵢ)`; one `Math.random()`; `r = draw·total`; subtract `max(0.01, wᵢ)` in candidate order and take the first `r ≤ 0`, else the last candidate. **One draw per `choose()` call, and `choose()` runs once per readable attempt.** | `messages-schedule.js:174-180` |
//! | Readable gate | up to `READABLE_ATTEMPTS=4` attempts over the pool minus (`COMP_UNREADABLE` ∪ this step's drops); an unreadable pick is remembered and retried. If all attempts drop, the shortest remaining non-priority message (UTF-16 length, stable sort) is the last chance; if that too is unreadable the step returns `None` and the caller keeps the current message. | `messages-schedule.js:181-204`, `messages-fit.js:19-32` |
//! | History | a rendered pick pushes `{key, category, kind, ts}` and the store keeps the last `MESSAGE_RECENT_LIMIT=50` entries with empty key/category dropped. | `messages-core.js:143-147,202-207` |
//! | Dwell | `min(45, 18 + ceil(max(0, words−10)/8)·2)` seconds, then `clockSafeComplimentDelay` nudges the start to +60 ms past a second boundary. | `messages-schedule.js:75-83`, `config-defaults.js:40-45`, `messages-fit.js:386-397` |
//!
//! RNG contract: the JS lane is replayed with a seeded `mulberry32` standing in for
//! `Math.random`; [`pick::PickRng`] implements the same generator, so a recorded decision
//! sequence replays bit-for-bit. The ported contract is the *count and order* of draws.

pub mod holidays;
pub mod item;
pub mod jsval;
pub mod pick;
pub mod pool;
pub mod poolcache;
pub mod schedule;
pub mod state;

pub use holidays::HolidayContext;
pub use item::{MessageItem, MessageKind};
pub use pick::{CodePointReadable, PickOutcome, PickRng, PickTrace, Readable, pick_next};
pub use pool::{PoolPayloads, assemble_comp_list, eligible_from, eligible_pool, rest_values};
pub use poolcache::PoolCache;
pub use state::{MESSAGE_CATEGORY_PREF_STORE, MESSAGE_EXACT_COOLDOWN, MESSAGE_RECENT_LIMIT, MESSAGE_ROTATION_STORE, RotationState};
