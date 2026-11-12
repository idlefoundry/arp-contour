//! The golden fixture's text (feature `golden`): each case's name and its JSON, as
//! committed in `fixtures/golden/`. The README describes the format. A user of the crate
//! replays every case through its own wrapper and compares the events.
//!
//! Written by the crate's own test (`ARP_CONTOUR_BLESS=1`, see `tests/all/golden.rs`);
//! not edited by hand.

/// (name, JSON) for every case, in the order of their names.
#[rustfmt::skip]
pub const CASES: &[(&str, &str)] = &[
    ("drawn_64_steps", include_str!("../fixtures/golden/drawn_64_steps.json")),
    ("drawn_by_hand", include_str!("../fixtures/golden/drawn_by_hand.json")),
    ("drawn_invert_reverse", include_str!("../fixtures/golden/drawn_invert_reverse.json")),
    ("drawn_tide", include_str!("../fixtures/golden/drawn_tide.json")),
    ("drawn_zigzag", include_str!("../fixtures/golden/drawn_zigzag.json")),
    ("ends_at_one_beat", include_str!("../fixtures/golden/ends_at_one_beat.json")),
    ("gate_10", include_str!("../fixtures/golden/gate_10.json")),
    ("gate_150", include_str!("../fixtures/golden/gate_150.json")),
    ("gate_37_5_swing_20", include_str!("../fixtures/golden/gate_37_5_swing_20.json")),
    ("hold", include_str!("../fixtures/golden/hold.json")),
    ("keys_join_leave_restart", include_str!("../fixtures/golden/keys_join_leave_restart.json")),
    ("more_keys_than_it_holds", include_str!("../fixtures/golden/more_keys_than_it_holds.json")),
    ("octaves_1", include_str!("../fixtures/golden/octaves_1.json")),
    ("octaves_4_top", include_str!("../fixtures/golden/octaves_4_top.json")),
    ("one_step", include_str!("../fixtures/golden/one_step.json")),
    ("order_invert_reverse", include_str!("../fixtures/golden/order_invert_reverse.json")),
    ("rate_dotted_eighth", include_str!("../fixtures/golden/rate_dotted_eighth.json")),
    ("rate_quarter", include_str!("../fixtures/golden/rate_quarter.json")),
    ("records_change", include_str!("../fixtures/golden/records_change.json")),
    ("rests_ties_skip", include_str!("../fixtures/golden/rests_ties_skip.json")),
    ("rests_ties_wait", include_str!("../fixtures/golden/rests_ties_wait.json")),
    ("settings_change", include_str!("../fixtures/golden/settings_change.json")),
    ("shape_converge", include_str!("../fixtures/golden/shape_converge.json")),
    ("shape_diverge", include_str!("../fixtures/golden/shape_diverge.json")),
    ("shape_down", include_str!("../fixtures/golden/shape_down.json")),
    ("shape_low_up", include_str!("../fixtures/golden/shape_low_up.json")),
    ("shape_random_once", include_str!("../fixtures/golden/shape_random_once.json")),
    ("shape_up", include_str!("../fixtures/golden/shape_up.json")),
    ("shape_up_down", include_str!("../fixtures/golden/shape_up_down.json")),
    ("swing_33", include_str!("../fixtures/golden/swing_33.json")),
    ("swing_60_odd_loop", include_str!("../fixtures/golden/swing_60_odd_loop.json")),
    ("swing_drawn", include_str!("../fixtures/golden/swing_drawn.json")),
    ("tempo_changes", include_str!("../fixtures/golden/tempo_changes.json")),
    ("ties_across_the_loop", include_str!("../fixtures/golden/ties_across_the_loop.json")),
    ("velocity_contour", include_str!("../fixtures/golden/velocity_contour.json")),
    ("velocity_invert_reverse", include_str!("../fixtures/golden/velocity_invert_reverse.json")),
];
