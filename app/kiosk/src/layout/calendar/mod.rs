//! `calendar` — T3(C5a) native port of the Dash-Go calendar grid's pure layout core:
//! week-row planning (DST-safe date math, stripe parity, iso badges), multi-day span lane
//! assignment with 3-lane demotion (`buildSpanLayout`, `calendar-span-helpers.js`), per-cell
//! display-row grouping/ordering (`calendarCellDisplayRows`), the "+N more" autofit decision
//! (`calendar-layout-finish.js:applyDayEventListFit` — measured heights are seam inputs),
//! layout signatures / iso weeks (`calendar-grid.js`), and the renderCalendar decision tree
//! (rows/bars/cells, without DOM). Equality proof: `tests/layout_cal.rs` replays every case of
//! `fixtures/layout/cal_core.json` + `cal_tz.json` (real bundle JS recorded through
//! `tools/recorder/cal_cases.mjs`) and compares deep-equal per zone. WebKit box equality for
//! the chrome/cells/chips lives in `cal_geom` + `tests/layout_cal_boxes.rs`.
pub mod cal_autofit;
pub mod cal_cells;
pub mod cal_chip;
pub mod cal_decor;
pub mod cal_clamp;
pub mod cal_dates;
pub mod cal_fit;
pub mod cal_geom;
pub mod cal_plan;
pub mod cal_walk;
pub mod cal_sig;
pub mod cal_spanbar;
pub mod cal_spans_fit;
pub mod cal_spans;
pub mod cal_head;
pub mod cal_wx;
pub mod cal_wx_geom;
pub mod cal_wrap;
pub mod wrap_tables;
pub mod cal_wrap_cache;
pub mod cal_wrap_reference;
pub mod collate;
pub mod agenda;
pub mod agenda_geom;

pub use cal_autofit::{apply_day_event_list_fit, FitInput, FitOutput};
pub use cal_cells::{cell_display_rows, RowRef};
pub use cal_dates as dates;
pub use cal_plan::{build_calendar_plan, PlanConfig};
pub use cal_sig as sig;
pub use cal_spans::{build_span_layout, span_range, CalEvent, SpanItem, SpanLayout, WeekLanes};
pub use cal_spans_fit::{BarGeom, CellSpanOffset, collect_span_offsets};
