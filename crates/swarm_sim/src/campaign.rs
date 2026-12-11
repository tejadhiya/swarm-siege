//! The shipped campaign: level RON files embedded at compile time, in play
//! order. Both the game and `tools/level_check` load levels from here, so
//! there is one list.

use crate::level::LevelDef;

/// `(file name, RON source)` for every campaign level, in order.
pub const LEVELS: &[(&str, &str)] = &[
    (
        "01_first_shot.ron",
        include_str!("../../../data/levels/01_first_shot.ron"),
    ),
    (
        "02_pick_a_side.ron",
        include_str!("../../../data/levels/02_pick_a_side.ron"),
    ),
    (
        "03_red_means_no.ron",
        include_str!("../../../data/levels/03_red_means_no.ron"),
    ),
    (
        "04_moving_target.ron",
        include_str!("../../../data/levels/04_moving_target.ron"),
    ),
    (
        "05_hold_the_line.ron",
        include_str!("../../../data/levels/05_hold_the_line.ron"),
    ),
];

/// Number of campaign levels.
pub fn len() -> usize {
    LEVELS.len()
}

/// Parse campaign level `i` (0-based).
///
/// # Panics
/// If `i` is out of range or the embedded RON is invalid (`level_check` and
/// the sim tests catch that before it ships).
pub fn level(i: usize) -> LevelDef {
    let (file, src) = LEVELS[i];
    LevelDef::from_ron(src).unwrap_or_else(|e| panic!("{file}: {e}"))
}
