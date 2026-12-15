//! `time` — device-local civil time (T3 chunk C3b): a small TZif v1/v2/v3 reader (RFC 8536)
//! plus the POSIX TZ footer evaluator, reproducing JS `Date` local-time semantics (V8) from
//! the system tz database. Consumers: `layout::day_timeline` (day-popup timeline), which must
//! see the same wall clock the 1.5.26 browser's `new Date(y,m,d)` / `getHours()` see on device.
pub mod civil;
pub mod posix;
pub mod tz;
pub mod tzif;
