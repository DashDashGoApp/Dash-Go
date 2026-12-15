//! F22a — the Dashboard Control console's six-page nav model, split out of `apps/control.rs` for the
//! 400-line guard. `index.html:85-90` is the markup order; `slug` is each button's `data-ctrlpage`.
/// The six console pages in `index.html:85-90` order; `slug` is `data-ctrlpage`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Overview,
    Display,
    Calendars,
    Content,
    Settings,
    System,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Overview, Tab::Display, Tab::Calendars, Tab::Content, Tab::Settings, Tab::System];

    /// FX25: this page's slot in the console's per-page arrays (`Control::page_max`).
    pub fn idx(self) -> usize {
        match self {
            Tab::Overview => 0,
            Tab::Display => 1,
            Tab::Calendars => 2,
            Tab::Content => 3,
            Tab::Settings => 4,
            Tab::System => 5,
        }
    }

    pub fn slug(self) -> &'static str {
        match self {
            Tab::Overview => "overview",
            Tab::Display => "display",
            Tab::Calendars => "calendars",
            Tab::Content => "content",
            Tab::Settings => "control",
            Tab::System => "system",
        }
    }

    /// The button's visible label (`index.html:85-90`) — note `content` reads "Messages".
    pub fn label(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Display => "Display",
            Tab::Calendars => "Calendars",
            Tab::Content => "Messages",
            Tab::Settings => "Settings",
            Tab::System => "System",
        }
    }

    pub fn from_slug(slug: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.slug() == slug)
    }
}
