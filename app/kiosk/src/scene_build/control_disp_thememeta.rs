//! F22d — the Theme card's static catalogue metadata, GENERATED from the frozen
//! `app/ui/js/config-theme-meta.js` `THEME_META` table (label + group; the `summary` is
//! `display:none` in `.themesummary`, `control-theme-actions-lite.css:47`, so it is never
//! painted and stays out of the port). `THEME_GROUP_ORDER` and `THEME_GROUP_COLUMNS` are the
//! same file's two constants (`:106`, `:107-109`).
//!
//! Regenerate: parse `THEME_META` with
//! `rg -o '(\w+):\{label:"([^"]*)",group:"([^"]*)"'` and rewrite the rows below.

/// `THEME_META` (`config-theme-meta.js:5-104`) as `(slug, label, group)`.
pub(crate) const THEME_META: &[(&str, &str, &str)] = &[
    ("basic", "Basic", "Core"),
    ("meadow", "Meadow", "Core"),
    ("ocean", "Ocean", "Core"),
    ("forest", "Forest", "Core"),
    ("sunset", "Sunset", "Core"),
    ("midnight", "Midnight", "Core"),
    ("slate", "Slate", "Core"),
    ("coffee", "Coffee", "Core"),
    ("highcontrast", "High Contrast", "Readability"),
    ("paper", "Paper", "Readability"),
    ("lowlight", "Low Light", "Readability"),
    ("warmwall", "Warm Wall", "Readability"),
    ("softmorning", "Soft Morning", "Readability"),
    ("daylight", "Daylight", "Readability"),
    ("rose", "Rose", "Color"),
    ("jade", "Jade", "Color"),
    ("ruby", "Ruby", "Color"),
    ("sapphire", "Sapphire", "Color"),
    ("denim", "Denim", "Color"),
    ("plum", "Plum", "Color"),
    ("desert", "Desert", "Nature & Elements"),
    ("moss", "Moss", "Nature & Elements"),
    ("firefly", "Firefly", "Nature & Elements"),
    ("canyon", "Canyon", "Nature & Elements"),
    ("harbor", "Harbor", "Nature & Elements"),
    ("olive", "Olive", "Nature & Elements"),
    ("glacier", "Glacier", "Nature & Elements"),
    ("ember", "Ember", "Nature & Elements"),
    ("tundra", "Tundra", "Nature & Elements"),
    ("volcano", "Volcano", "Nature & Elements"),
    ("redwood", "Redwood", "Nature & Elements"),
    ("reef", "Reef", "Nature & Elements"),
    ("savanna", "Savanna", "Nature & Elements"),
    ("monsoon", "Monsoon", "Nature & Elements"),
    ("wildflower", "Wildflower", "Nature & Elements"),
    ("fjord", "Fjord", "Nature & Elements"),
    ("prairie", "Prairie", "Nature & Elements"),
    ("noir", "Noir", "Aesthetic"),
    ("terminal", "Terminal", "Aesthetic"),
    ("cyberpunk", "Cyberpunk", "Aesthetic"),
    ("vaporwave", "Vaporwave", "Aesthetic"),
    ("sakura", "Sakura", "Aesthetic"),
    ("matcha", "Matcha", "Aesthetic"),
    ("espresso", "Espresso", "Aesthetic"),
    ("bordeaux", "Bordeaux", "Aesthetic"),
    ("blueprint", "Blueprint", "Aesthetic"),
    ("sepia", "Sepia", "Aesthetic"),
    ("artdeco", "Art Deco", "Aesthetic"),
    ("periwinkle", "Periwinkle", "Aesthetic"),
    ("unicorn", "Unicorn", "Fun"),
    ("galaxy", "Galaxy", "Fun"),
    ("lavender", "Lavender", "Fun"),
    ("mint", "Mint", "Fun"),
    ("flamingo", "Flamingo", "Fun"),
    ("aurora", "Aurora", "Fun"),
    ("cherry", "Cherry", "Fun"),
    ("honey", "Honey", "Fun"),
    ("storm", "Storm", "Fun"),
    ("tropics", "Tropics", "Fun"),
    ("synthwave", "Synthwave", "Fun"),
    ("neapolitan", "Neapolitan", "Fun"),
    ("citrus", "Citrus", "Fun"),
    ("cosmos", "Cosmos", "Fun"),
    ("lagoon", "Lagoon", "Fun"),
    ("orchid", "Orchid", "Fun"),
    ("linen", "Linen", "Materials"),
    ("copper", "Copper", "Materials"),
    ("concrete", "Concrete", "Materials"),
    ("parchment", "Parchment", "Materials"),
    ("eink", "E-Ink", "Practical"),
    ("nightshift", "Night Shift", "Practical"),
    ("brightday", "Bright Day", "Practical"),
    ("amber", "Amber Mono", "Practical"),
    ("spring", "Spring", "Seasons"),
    ("summer", "Summer", "Seasons"),
    ("autumn", "Autumn", "Seasons"),
    ("winter", "Winter", "Seasons"),
    ("christmas", "Christmas", "Seasonal"),
    ("halloween", "Halloween", "Seasonal"),
    ("thanksgiving", "Thanksgiving", "Seasonal"),
    ("valentine", "Valentine", "Seasonal"),
    ("stpatricks", "St. Patrick's", "Seasonal"),
    ("easter", "Easter", "Seasonal"),
    ("newyear", "New Year", "Seasonal"),
    ("america", "Independence Day", "Seasonal"),
    ("pride", "Pride", "Seasonal"),
    ("mardigras", "Mardi Gras", "Seasonal"),
    ("lunar", "Lunar", "Seasonal"),
    ("oktoberfest", "Oktoberfest", "Seasonal"),
    ("earthday", "Earth Day", "Seasonal"),
    ("cincodemayo", "Cinco de Mayo", "Seasonal"),
    ("juneteenth", "Juneteenth", "Seasonal"),
    ("muertos", "Día de los Muertos", "Seasonal"),
    ("memorialday", "Memorial Day", "Holidays & Observances"),
    ("laborday", "Labor Day", "Holidays & Observances"),
    ("veterans", "Veterans Day", "Holidays & Observances"),
    ("mothersday", "Mother's Day", "Holidays & Observances"),
    ("fathersday", "Father's Day", "Holidays & Observances"),
    ("hanukkah", "Hanukkah", "Holidays & Observances"),
    ("kwanzaa", "Kwanzaa", "Holidays & Observances"),
];

/// `THEME_GROUP_ORDER` (`:106`) — the picker's group order; unknown groups follow, sorted.
pub(crate) const THEME_GROUP_ORDER: [&str; 11] = [
    "Readability", "Core", "Color", "Nature & Elements", "Aesthetic", "Fun", "Materials",
    "Practical", "Seasons", "Seasonal", "Holidays & Observances",
];

/// `THEME_GROUP_COLUMNS` (`:107-109`) + `themeGroupColumns` (`:110-114`): a group's natural
/// card count is capped per group, and `Holidays & Observances` uses its full count up to 6.
pub(crate) fn group_columns(group: &str, count: usize) -> usize {
    let total = count.max(1);
    if group == "Holidays & Observances" {
        return if total <= 6 { total } else { 4 };
    }
    let cap = match group {
        "Core" => 4,
        "Readability" | "Color" | "Nature & Elements" | "Aesthetic" | "Holidays & Observances" => 6,
        "Fun" | "Materials" | "Practical" | "Seasons" | "Seasonal" => 4,
        _ => 4,
    };
    total.min(cap)
}

/// `themeInfo(name)` (`:122-126`): the label/group with the `Other` fallback (a name missing from
/// `THEME_META` is title-cased with `[-_]` turned into spaces and grouped under `Other`).
pub(crate) fn theme_info(name: &str) -> (String, String) {
    let raw = if name.is_empty() { "basic" } else { name };
    if let Some((_, l, g)) = THEME_META.iter().find(|(s, _, _)| *s == raw) {
        return ((*l).to_string(), (*g).to_string());
    }
    let mut label = String::new();
    let mut upper = true;
    for ch in raw.chars() {
        if ch == '-' || ch == '_' {
            label.push(' ');
            upper = true;
        } else if upper {
            label.extend(ch.to_uppercase());
            upper = false;
        } else {
            label.push(ch);
        }
    }
    (label, "Other".to_string())
}
