//! F23-5 gate — the day popup's LIST view at `@media (max-width:640px)`
//! (`app/ui/css/dashboard/day-timeline-popup.css:175-180`):
//! `.dt-list-top` becomes a column (time under the title, left-aligned), and `.dt-card-cal`
//! drops to 11 px, so a `.dt-list-card` is taller than the 69 px wide-tier card.
//!
//! Numeric gate on `layout::day_boxes::list_boxes` — the same call `popup_day` lays its list
//! out with, so the card rects and the scroll height cannot disagree with the paint.
//!
//! Mutations run by hand (each must fail this file):
//! * `list_compact` 640 -> 639: the 640 px card falls back to the 69 px wide card.
//! * `list_time_lh` dropped from `list_card_h_at`: the stacked card is 17.5 px short.
use dashgo_kiosk::layout::day_boxes::{
    list_boxes, list_card_h, list_card_h_at, list_compact, list_meta_h_compact, list_time_fs, list_time_lh,
    list_time_lh_at, list_title_fs,
};

#[test]
fn card_height_edges() {
    assert_eq!(list_card_h(), 69 * 64, "wide card: 26 + 22 + (6 + 15)");
    assert_eq!(list_time_lh(), 1123, "floor(13 x 1.35) in 1/64 px");
    assert_eq!(list_meta_h_compact(), 880, "11 x 1.25");
    // <=900: title 17 px (20.046875 line), time 12 px (16.1875), meta 15.
    assert_eq!(list_title_fs(900.0), 17.0);
    assert_eq!(list_title_fs(901.0), 19.0);
    assert_eq!(list_time_fs(900.0), 12.0);
    assert_eq!(list_time_lh_at(900.0), 1036, "floor(12 x 1.35) in 1/64 px");
    assert_eq!(list_card_h_at(901.0), list_card_h());
    assert_eq!(list_card_h_at(900.0), 4291);
    // <=640: 2 + 24 + title 20.046875 + gap 5 + time 16.1875 + 6 + 13.75.
    assert_eq!(list_card_h_at(641.0), 4291);
    assert_eq!(list_card_h_at(640.0), 5567);
    assert!(list_compact(640.0), "`max-width:640px` is inclusive");
    assert!(!list_compact(641.0));
}

#[test]
fn list_boxes_use_the_compact_card() {
    let above = list_boxes(901.0, 600.0, 97.0, 2, 0);
    assert_eq!(above.cards[0][3], list_card_h(), "901 px keeps the 19 px title / 69 px card");

    let wide = list_boxes(641.0, 600.0, 97.0, 2, 0);
    assert!(!wide.compact);
    assert_eq!(wide.cards[0][3], 4291, "17 px title above the 640 branch");
    assert_eq!(wide.cards[1][1] - (wide.cards[0][1] + wide.cards[0][3]), 10 * 64, "10 px stack gap");

    let small = list_boxes(640.0, 480.0, 97.0, 2, 0);
    assert!(small.compact);
    assert_eq!(small.cards[0][3], 5567, "the stacked card");
    assert_eq!(small.cards[1][1] - (small.cards[0][1] + small.cards[0][3]), 10 * 64);
    // The stacked card's extra line pushes the second card down by the difference.
    assert_eq!(small.cards[1][1] - small.cards[0][1], 5567 + 640);
}
