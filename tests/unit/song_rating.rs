use std::path::PathBuf;

use crate::play::notes::SongNoteData;
use crate::play::song::chart_notes_from_json;
use crate::play::song::rating::{chart_rating, display_rating, final_rating, rating_bonus};

/// V-Slice's hand-made ratings of the base game charts (song, engine difficulty, rating).
const VSLICE_RATINGS: &[(&str, &str, u32)] = &[
    ("2hot", "easy", 3),
    ("2hot", "normal", 4),
    ("2hot", "hard", 5),
    ("blammed", "erect", 11),
    ("blammed", "nightmare", 12),
    ("blammed", "pico-easy", 3),
    ("blammed", "pico-normal", 4),
    ("blammed", "pico-hard", 5),
    ("blammed", "easy", 1),
    ("blammed", "normal", 2),
    ("blammed", "hard", 3),
    ("blazin", "easy", 3),
    ("blazin", "normal", 4),
    ("blazin", "hard", 5),
    ("bopeebo", "erect", 7),
    ("bopeebo", "nightmare", 8),
    ("bopeebo", "pico-easy", 1),
    ("bopeebo", "pico-normal", 2),
    ("bopeebo", "pico-hard", 3),
    ("bopeebo", "easy", 1),
    ("bopeebo", "normal", 1),
    ("bopeebo", "hard", 2),
    ("cocoa", "erect", 7),
    ("cocoa", "nightmare", 8),
    ("cocoa", "pico-easy", 2),
    ("cocoa", "pico-normal", 3),
    ("cocoa", "pico-hard", 4),
    ("cocoa", "easy", 1),
    ("cocoa", "normal", 2),
    ("cocoa", "hard", 2),
    ("dadbattle", "erect", 9),
    ("dadbattle", "nightmare", 10),
    ("dadbattle", "pico-easy", 3),
    ("dadbattle", "pico-normal", 4),
    ("dadbattle", "pico-hard", 5),
    ("dadbattle", "easy", 1),
    ("dadbattle", "normal", 2),
    ("dadbattle", "hard", 3),
    ("darnell", "bf-easy", 3),
    ("darnell", "bf-normal", 4),
    ("darnell", "bf-hard", 5),
    ("darnell", "erect", 8),
    ("darnell", "nightmare", 9),
    ("darnell", "easy", 2),
    ("darnell", "normal", 3),
    ("darnell", "hard", 4),
    ("eggnog", "erect", 6),
    ("eggnog", "nightmare", 7),
    ("eggnog", "pico-easy", 3),
    ("eggnog", "pico-normal", 4),
    ("eggnog", "pico-hard", 5),
    ("eggnog", "easy", 1),
    ("eggnog", "normal", 2),
    ("eggnog", "hard", 3),
    ("fresh", "erect", 6),
    ("fresh", "nightmare", 7),
    ("fresh", "pico-easy", 2),
    ("fresh", "pico-normal", 3),
    ("fresh", "pico-hard", 4),
    ("fresh", "easy", 1),
    ("fresh", "normal", 1),
    ("fresh", "hard", 2),
    ("guns", "pico-easy", 3),
    ("guns", "pico-normal", 4),
    ("guns", "pico-hard", 5),
    ("guns", "easy", 3),
    ("guns", "normal", 4),
    ("guns", "hard", 5),
    ("high", "erect", 8),
    ("high", "nightmare", 9),
    ("high", "easy", 1),
    ("high", "normal", 2),
    ("high", "hard", 3),
    ("lit-up", "bf-easy", 4),
    ("lit-up", "bf-normal", 5),
    ("lit-up", "bf-hard", 6),
    ("lit-up", "easy", 2),
    ("lit-up", "normal", 3),
    ("lit-up", "hard", 4),
    ("milf", "easy", 2),
    ("milf", "normal", 3),
    ("milf", "hard", 4),
    ("monster", "easy", 1),
    ("monster", "normal", 2),
    ("monster", "hard", 2),
    ("philly-nice", "erect", 8),
    ("philly-nice", "nightmare", 9),
    ("philly-nice", "pico-easy", 2),
    ("philly-nice", "pico-normal", 3),
    ("philly-nice", "pico-hard", 4),
    ("philly-nice", "easy", 1),
    ("philly-nice", "normal", 2),
    ("philly-nice", "hard", 3),
    ("pico", "erect", 9),
    ("pico", "nightmare", 10),
    ("pico", "pico-easy", 2),
    ("pico", "pico-normal", 3),
    ("pico", "pico-hard", 4),
    ("pico", "easy", 1),
    ("pico", "normal", 2),
    ("pico", "hard", 2),
    ("roses", "erect", 8),
    ("roses", "nightmare", 9),
    ("roses", "pico-easy", 2),
    ("roses", "pico-normal", 3),
    ("roses", "pico-hard", 4),
    ("roses", "easy", 2),
    ("roses", "normal", 3),
    ("roses", "hard", 4),
    ("satin-panties", "erect", 11),
    ("satin-panties", "nightmare", 12),
    ("satin-panties", "easy", 1),
    ("satin-panties", "normal", 2),
    ("satin-panties", "hard", 2),
    ("senpai", "erect", 6),
    ("senpai", "nightmare", 7),
    ("senpai", "pico-easy", 1),
    ("senpai", "pico-normal", 2),
    ("senpai", "pico-hard", 3),
    ("senpai", "easy", 1),
    ("senpai", "normal", 2),
    ("senpai", "hard", 3),
    ("south", "erect", 8),
    ("south", "nightmare", 9),
    ("south", "pico-easy", 2),
    ("south", "pico-normal", 3),
    ("south", "pico-hard", 4),
    ("south", "easy", 1),
    ("south", "normal", 2),
    ("south", "hard", 2),
    ("spaghetti", "easy", 2),
    ("spaghetti", "normal", 3),
    ("spaghetti", "hard", 5),
    ("spookeez", "erect", 11),
    ("spookeez", "nightmare", 12),
    ("spookeez", "pico-easy", 1),
    ("spookeez", "pico-normal", 2),
    ("spookeez", "pico-hard", 3),
    ("spookeez", "easy", 1),
    ("spookeez", "normal", 1),
    ("spookeez", "hard", 2),
    ("stress", "pico-easy", 4),
    ("stress", "pico-normal", 5),
    ("stress", "pico-hard", 6),
    ("stress", "easy", 3),
    ("stress", "normal", 4),
    ("stress", "hard", 5),
    ("thorns", "erect", 9),
    ("thorns", "nightmare", 10),
    ("thorns", "easy", 2),
    ("thorns", "normal", 3),
    ("thorns", "hard", 4),
    ("tutorial", "easy", 0),
    ("tutorial", "normal", 0),
    ("tutorial", "hard", 1),
    ("ugh", "erect", 8),
    ("ugh", "nightmare", 9),
    ("ugh", "pico-easy", 2),
    ("ugh", "pico-normal", 3),
    ("ugh", "pico-hard", 4),
    ("ugh", "easy", 2),
    ("ugh", "normal", 3),
    ("ugh", "hard", 4),
    ("winter-horrorland", "easy", 1),
    ("winter-horrorland", "normal", 2),
    ("winter-horrorland", "hard", 2),
];

fn base_notes(song: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets/gameplay/songs")
        .join(song)
        .join("chart/notes.json");
    std::fs::read_to_string(path).unwrap()
}

/// Taps at `(time_ms, lane)`, plus holds at `(time_ms, lane, length_ms)`.
fn notes(taps: &[(f64, usize)], holds: &[(f64, usize, f64)]) -> Vec<SongNoteData> {
    let taps = taps.iter().map(|&(t, d)| (t, d, 0.0));
    taps.chain(holds.iter().copied())
        .enumerate()
        .map(
            |(id, (time_ms, direction, sustain_length_ms))| SongNoteData {
                id,
                time_ms,
                direction,
                sustain_length_ms,
                kind: None,
                low_priority: false,
                scoreable: true,
                params: None,
            },
        )
        .collect()
}

/// `count` notes `gap_ms` apart, cycling through `lanes`.
fn stream(count: usize, gap_ms: f64, lanes: &[usize]) -> Vec<(f64, usize)> {
    (0..count)
        .map(|i| (i as f64 * gap_ms, lanes[i % lanes.len()]))
        .collect()
}

#[test]
fn the_computed_rating_follows_vslice_hand_made_ratings() {
    let mut total_error = 0.0;
    for (song, diff, expected) in VSLICE_RATINGS {
        let chart = chart_notes_from_json(&base_notes(song), diff)
            .unwrap()
            .unwrap_or_else(|| panic!("{song} {diff}"));
        let rating = chart_rating(&chart.player_notes);
        let error = (rating - f64::from(*expected)).abs();
        assert!(
            error < 5.0,
            "{song} {diff}: computed {rating:.2}, V-Slice {expected}"
        );
        total_error += error;
    }
    let mean = total_error / VSLICE_RATINGS.len() as f64;
    assert!(mean < 1.0, "mean error {mean:.3}");
}

#[test]
fn denser_charts_rate_higher() {
    let slow = chart_rating(&notes(&stream(400, 250.0, &[0, 1, 2, 3]), &[]));
    let fast = chart_rating(&notes(&stream(400, 125.0, &[0, 1, 2, 3]), &[]));
    let longer = chart_rating(&notes(&stream(800, 125.0, &[0, 1, 2, 3]), &[]));
    assert!(fast > slow, "fast {fast}, slow {slow}");
    assert!(longer > fast, "longer {longer}, fast {fast}");
}

#[test]
fn jacks_rate_higher_than_alternating_lanes_at_the_same_density() {
    let jacks = chart_rating(&notes(&stream(400, 125.0, &[0]), &[]));
    let alternating = chart_rating(&notes(&stream(400, 125.0, &[0, 1]), &[]));
    assert!(
        jacks > alternating,
        "jacks {jacks}, alternating {alternating}"
    );
}

#[test]
fn chords_rate_higher_than_single_notes() {
    let singles = stream(400, 200.0, &[0, 1, 2, 3]);
    let chords: Vec<(f64, usize)> = singles
        .iter()
        .flat_map(|&(t, d)| [(t, d), (t, (d + 2) % 4)])
        .collect();
    let single = chart_rating(&notes(&singles, &[]));
    let chord = chart_rating(&notes(&chords, &[]));
    assert!(chord > single, "chords {chord}, singles {single}");
}

#[test]
fn notes_pressed_during_a_hold_rate_higher() {
    let taps = stream(200, 200.0, &[1, 2]);
    let held = chart_rating(&notes(&taps, &[(0.0, 0, 40_000.0)]));
    let tapped = chart_rating(&notes(&taps, &[(0.0, 0, 0.0)]));
    assert!(held > tapped, "with hold {held}, without {tapped}");
}

#[test]
fn moving_the_chart_in_time_or_reordering_it_does_not_change_the_rating() {
    let base = stream(300, 150.0, &[0, 2, 1, 3, 3]);
    let shifted: Vec<(f64, usize)> = base.iter().map(|&(t, d)| (t + 12_345.0, d)).collect();
    let mut reversed = base.clone();
    reversed.reverse();
    let rating = chart_rating(&notes(&base, &[]));
    assert_eq!(rating, chart_rating(&notes(&shifted, &[])));
    assert_eq!(rating, chart_rating(&notes(&reversed, &[])));
    assert_eq!(chart_rating(&[]), 0.0);
}

#[test]
fn the_bonus_only_adds_and_the_shown_number_rounds_half_up() {
    let chart = notes(&stream(300, 150.0, &[0, 1, 2, 3]), &[]);
    let computed = chart_rating(&chart);
    assert_eq!(final_rating(&chart, 1.5), computed + 1.5);
    assert_eq!(final_rating(&chart, -3.0), computed);

    assert_eq!(rating_bonus(&serde_json::json!(2)), Ok(2.0));
    assert_eq!(rating_bonus(&serde_json::json!(0.5)), Ok(0.5));
    assert!(rating_bonus(&serde_json::json!(-0.1)).is_err());
    assert!(rating_bonus(&serde_json::json!("1")).is_err());
    assert!(rating_bonus(&serde_json::json!(null)).is_err());

    assert_eq!(display_rating(2.5), 3);
    assert_eq!(display_rating(3.5), 4);
    assert_eq!(display_rating(2.49), 2);
    assert_eq!(display_rating(0.4), 0);
    assert_eq!(display_rating(-1.0), 0);
    assert_eq!(display_rating(f64::NAN), 0);
}
