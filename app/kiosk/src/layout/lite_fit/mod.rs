//! `lite_fit` — port of the Lite message-fit algorithm (messages-lite-fit.js:117-218
//! plus the messages-fit.js tables it reads), split as `metrics` (inputs/tables/text),
//! `walk` (widths + greedy line walk) and `search` (largest-for-lines + fit result).
mod metrics;
mod search;
mod walk;

pub use metrics::*;
pub use search::*;
pub use walk::*;
