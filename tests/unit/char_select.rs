use std::path::PathBuf;

use crate::animations::BaseAnimationData;
use crate::ui::char_select::atlas::{PieceStyle, Playback, WHOLE_TIMELINE, parse_atlas};
use crate::ui::char_select::model::*;
use crate::ui::char_select::veil::blue_fade_factor;

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() < 0.01
}

fn wanted(list: &[(&str, Option<i64>)]) -> Vec<(String, Option<i64>)> {
    list.iter().map(|(id, p)| ((*id).to_string(), *p)).collect()
}

fn slot_of(slots: &[Option<String>], id: &str) -> Option<usize> {
    slots.iter().position(|s| s.as_deref() == Some(id))
}

#[test]
fn characters_take_their_position_or_the_next_free_slot() {
    let slots = layout_slots(&wanted(&[
        ("bf", Some(4)),
        ("pico", Some(3)),
        ("clash", Some(3)),
        ("anywhere", None),
        ("negative", Some(-5)),
    ]));
    assert_eq!(slots.len(), SLOTS_PER_PAGE);
    assert_eq!(slot_of(&slots, "bf"), Some(4));
    assert_eq!(slot_of(&slots, "pico"), Some(3));
    assert_eq!(slot_of(&slots, "clash"), Some(5));
    assert_eq!(slot_of(&slots, "anywhere"), Some(0));
    assert_eq!(slot_of(&slots, "negative"), Some(1));
}

#[test]
fn the_grid_grows_by_pages_for_any_number_of_characters() {
    let many: Vec<_> = (0..200).map(|i| (format!("c{i}"), Some(0))).collect();
    let slots = layout_slots(&many);
    assert_eq!(slots.len(), 207);
    assert!((0..200).all(|i| slot_of(&slots, &format!("c{i}")) == Some(i)));

    let far = layout_slots(&wanted(&[("bf", Some(20))]));
    assert_eq!((far.len(), slot_of(&far, "bf")), (27, Some(20)));
    let typo = layout_slots(&wanted(&[("bf", Some(i64::MAX))]));
    assert_eq!(
        typo.len(),
        900,
        "one mod's typo does not take all the memory"
    );
}

#[test]
fn moving_wraps_in_the_row_and_goes_through_the_pages() {
    assert_eq!(step_slot(3, -1, 0, 9), 5);
    assert_eq!(step_slot(5, 1, 0, 9), 3);
    assert_eq!(step_slot(1, 0, -1, 9), 7);
    // From the last row of a page to the first of the next, and around.
    assert_eq!(step_slot(7, 0, 1, 18), 10);
    assert_eq!(step_slot(16, 0, 1, 18), 1);
    assert_eq!(step_slot(1, 0, -1, 18), 16);
}

#[test]
fn a_held_direction_repeats_on_the_steps_of_the_music() {
    let right = [false, false, false, true];
    let none = [false; 4];
    let mut repeat = DirectionRepeat::default();
    assert_eq!(repeat.update(right, right, 0.1, false), Some((1, 0)));
    assert_eq!(repeat.update(none, right, 0.1, true), None);
    assert_eq!(repeat.update(none, right, 0.5, false), None);
    assert_eq!(repeat.update(none, right, 0.1, true), Some((1, 0)));
    assert_eq!(repeat.update(none, none, 0.1, true), None);
    assert_eq!(repeat.update(none, right, 0.1, true), None);
}

#[test]
fn the_scene_slides_in_rests_and_slides_out() {
    let start = pose(0.0, None);
    assert!(close(start.camera_y, -150.0) && close(start.fade, 0.0));
    let rest = pose(3.0, None);
    assert!(close(rest.camera_y, 0.0) && close(rest.fade, 1.0) && close(rest.icons_y, 0.0));
    assert!(close(rest.gradient_y, -720.0));
    let gone = pose(3.0, Some(EXIT_S));
    assert!(close(gone.fade, 0.0) && close(gone.icons_y, 300.0) && close(gone.cursor_alpha, 0.0));
}

#[test]
fn other_pages_show_only_the_row_next_to_the_current_one() {
    assert_eq!(icon_alpha(4, 0), 1.0);
    assert_eq!(icon_alpha(10, 0), 0.5);
    assert_eq!(icon_alpha(13, 0), 0.0);
    assert_eq!(icon_alpha(7, 9), 0.5);
    assert_eq!(icon_alpha(1, 9), 0.0);
    assert_eq!(page_scroll_y(8), 0.0);
    // The second page lands where the first one was.
    assert_eq!(icon_pos(9)[1] + page_scroll_y(9), icon_pos(0)[1]);
}

#[test]
fn nametag_lock_and_icon_effects_follow_their_tables() {
    assert_eq!(nametag_mosaic(0.0, 100.0, 50.0), Some([10.0, 5.0]));
    assert_eq!(nametag_mosaic(1.0, 100.0, 50.0), None);
    assert_eq!(nametag_mosaic(f32::INFINITY, 100.0, 50.0), None);
    assert_eq!(lock_tint(8), lock_tint(9), "the colours are walked back");
    assert_eq!(
        parse_icon_bop("0 0 1 1.5 2\nbad line\n0 0 1 1 1\n"),
        [[0.5, 1.0], [0.0, 0.0]]
    );
    assert!(parse_icon_bop("").is_empty());
    assert_eq!(blue_fade_factor(0.5), [0.25, 0.25, 0.5]);
}

#[test]
fn a_clip_reports_every_frame_it_goes_over() {
    let mut playback = Playback::start("unlock", false);
    assert!(!playback.step(0.5, 24.0, 40));
    assert!(playback.crossed("unlock", 2) && playback.crossed("unlock", 12));
    assert!(!playback.crossed("unlock", 13) && !playback.crossed("idle", 2));
    assert!(!playback.step(0.01, 24.0, 40));
    assert!(!playback.crossed("unlock", 12), "each frame counts once");
    assert!(playback.step(5.0, 24.0, 40), "it ends on its last frame");
    assert!(playback.crossed("unlock", 39) && playback.finished);
}

#[test]
fn the_games_atlases_have_the_labels_the_screen_plays() {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/ui/character-select");
    let label = |prefix: &str| BaseAnimationData {
        name: prefix.to_string(),
        prefix: prefix.to_string(),
        ..Default::default()
    };
    let sheets: [(&str, &[&str]); 5] = [
        (
            "characters/bf",
            &["idle", "select", "deselect", "slidein", "slideout"],
        ),
        (
            "characters/pico",
            &["idle", "unlock", "select", "slidein", "slideout"],
        ),
        ("characters/gf", &["idle", "confirm", "deselect"]),
        ("characters/nene", &["idle", "confirm", "deselect"]),
        ("characters/locked", &["idle", "unlock", "cannot select"]),
    ];
    for (path, names) in sheets {
        let animations: Vec<_> = names.iter().map(|n| label(n)).collect();
        let parsed = parse_atlas(dir.join(path), &animations, None, &[]).unwrap();
        for name in names {
            assert!(
                parsed.clip_len(name).is_some_and(|n| n > 0),
                "{path}: {name}"
            );
        }
    }
    let lock = ["idle", "selected", "clicked", "unlock"].map(label);
    let lock = parse_atlas(dir.join("interface/lock"), &lock, Some("color"), &[]).unwrap();
    assert!(lock.has_style(PieceStyle::Tint));
    assert!(lock.clip_len("unlock").is_some_and(|n| n > 38));
    let stage = parse_atlas(dir.join("interface/char-select-stage"), &[], None, &[]).unwrap();
    assert!(stage.clip_len(WHOLE_TIMELINE).is_some_and(|n| n > 0));
}
