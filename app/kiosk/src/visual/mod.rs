//! T3 visual gate (design doc `Dash-Go_2.0.0_T3_Visual_Gate_Design.md`, V1): pure pixel metrics
//! used to score a pair of frames over a crop rect — per-crop mean-abs-diff ([`metrics`]) and
//! Sobel edge-map structural violations ([`edges`]).
//!
//! Deliberately independent of the painter: it takes RGBA8 buffers (a `Pixmap`'s data, a PNG-loaded
//! frame, or an image built in a test) so the same numbers come out whichever way a frame was
//! obtained, and so the layout substitute-scoring of V5 (R0 vs R1, both tiny-skia) has no more
//! dependencies than it needs.
pub mod edges;
pub mod feed;
pub mod feed_agenda;
pub mod feed_calendar;
pub mod feed_day;
pub mod feed_launcher;
pub mod feed_osk;
pub mod feed_sidebar;
pub mod metrics;
pub mod palette;
pub mod rowindex;
pub mod styles;
pub mod varcolor;
pub mod substitute;
pub mod theme_ink;
pub mod themepaint;
pub mod themes_gen;

pub use edges::{CropScore, Direction, EdgeParams, EdgeReport, Violation, edge_map, edge_violations, score_crop};
pub use metrics::{Crop, Diff, MAD_GATE, OVER_LIMIT, Rgba, crop_mad, crop_mad_masked, region_mads, worst_region_mad};
pub use styles::{FontStyle, Outline, PaintStyle, StyleError, StyleTable, element_key};
pub use substitute::{Moved, Report, SubError, identity_table, substitute, valid_key};
pub use themepaint::{ThemedStyles, ThemeFixtures, effective_palette, get_field, normalize, substitute as substitute_markers, themed_text, themed_value};
