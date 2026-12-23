//! Genesis-style menu screens: shared helpers, Story Mode title stacking, Freeplay flicker,
//! Options tabs/list windowing and the pause menu layout.

use bevy::prelude::*;

use crate::play::pausesunscene::{format_song_time, menu_target_coords};
use crate::ui::AppScene;
use crate::ui::freeplay_menu::flicker_alpha;
use crate::ui::genesis_style::{flx, lerp_rgb, parse_hex_rgb, pixel_snapped_center, week_rgb};
use crate::ui::main_menu::{
    MainMenuState, OptionsAction, build_options_items, display_options_items, options_category_jump,
};
use crate::ui::options_menu::list_window_start;
use crate::ui::screen_fade::ScreenFade;
use crate::ui::story_menu::{title_targets, tracks_width};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

#[test]
fn parses_week_colours() {
    assert_eq!(parse_hex_rgb("#FFFFFF"), Some([1.0, 1.0, 1.0]));
    assert_eq!(parse_hex_rgb("0x000000"), Some([0.0, 0.0, 0.0]));
    assert_eq!(parse_hex_rgb("nope"), None);
    let weekend = week_rgb("#413CAE");
    assert!((weekend[2] - 174.0 / 255.0).abs() < 1e-6);
    let fallback = week_rgb("");
    assert!((fallback[0] - 249.0 / 255.0).abs() < 1e-6);
    assert_eq!(lerp_rgb([0.0; 3], [1.0; 3], 0.5), [0.5; 3]);
}

#[test]
fn flixel_origin_maps_to_the_top_left_corner() {
    assert_eq!(
        flx(0.0, 0.0, 3.0),
        Vec3::new(-SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5, 3.0)
    );
    assert_eq!(
        flx(SCREEN_WIDTH * 0.5, SCREEN_HEIGHT * 0.5, 0.0),
        Vec3::ZERO
    );
}

#[test]
fn story_titles_stack_around_the_selected_week() {
    let heights = [100.0, 60.0, 80.0];
    let y = title_targets(&heights, 1);
    assert_eq!(y[1], 520.0);
    assert_eq!(y[2], 520.0 + 30.0 + 40.0 + 30.0);
    assert_eq!(y[0], 520.0 - 30.0 - 50.0 - 30.0);
    // An out-of-range selection clamps instead of panicking.
    assert_eq!(title_targets(&heights, 9)[2], 520.0);
    assert!(title_targets(&[], 0).is_empty());
}

#[test]
fn freeplay_confirm_flicker_ends_visible() {
    assert_eq!(flicker_alpha(0.0), 0.0);
    assert_eq!(flicker_alpha(0.1), 1.0);
    assert_eq!(flicker_alpha(0.2), 0.0);
    assert_eq!(flicker_alpha(1.05), 1.0);
    assert_eq!(flicker_alpha(5.0), 1.0);
}

#[test]
fn freeplay_defaults_to_normal_without_difficulties() {
    let menu = MainMenuState::default();
    assert_eq!(menu.freeplay_diff(), "normal");
    assert!(menu.freeplay_visible().is_empty());
    assert_eq!(menu.story_diff(), "normal");
    assert!(!menu.confirming());
}

#[test]
fn story_levels_offer_only_difficulties_every_song_has() {
    use crate::ui::main_menu::level_difficulties;

    let diffs = |list: &[&str]| Some(list.iter().map(|d| (*d).to_string()).collect::<Vec<_>>());
    let full = diffs(&[
        "easy",
        "normal",
        "hard",
        "erect",
        "nightmare",
        "pico-easy",
        "pico-hard",
    ]);
    // Erect, nightmare and variation keys are not offered; the order is easy, normal, hard.
    assert_eq!(
        level_difficulties(&[full.clone(), diffs(&["hard", "normal", "easy"])]),
        ["easy", "normal", "hard"]
    );
    // A week whose songs only chart hard (feat. Bad Bunny) offers hard alone.
    let hard = diffs(&["hard"]);
    assert_eq!(
        level_difficulties(&[hard.clone(), hard.clone(), hard]),
        ["hard"]
    );
    // Only what every song has; unreadable songs are skipped.
    assert_eq!(
        level_difficulties(&[full, None, diffs(&["normal", "hard"])]),
        ["normal", "hard"]
    );
    // Nothing left (or nothing readable): normal.
    assert_eq!(level_difficulties(&[diffs(&["erect"])]), ["normal"]);
    assert_eq!(level_difficulties(&[None]), ["normal"]);
}

#[test]
fn story_difficulty_cycles_within_the_week_and_survives_week_changes() {
    use crate::ui::main_menu::StoryWeekEntry;

    let week = |id: &str, list: &[&str]| StoryWeekEntry {
        id: id.to_string(),
        name: id.to_string(),
        songs: vec![format!("{id}-song")],
        track_names: Vec::new(),
        title_asset: String::new(),
        background: String::new(),
        capsule: Default::default(),
        props: Vec::new(),
        difficulties: list.iter().map(|d| (*d).to_string()).collect(),
    };
    let mut menu = MainMenuState {
        weeks: vec![
            week("week1", &["easy", "normal", "hard"]),
            week("ftbb", &["hard"]),
            week("two", &["normal", "hard"]),
        ],
        ..MainMenuState::default()
    };
    menu.settle_story_difficulty();
    assert_eq!(menu.story_diff(), "normal");
    assert!(menu.step_story_difficulty(-1));
    assert_eq!(menu.story_diff(), "easy");
    assert!(menu.step_story_difficulty(-1));
    assert_eq!(menu.story_diff(), "hard");

    // One difficulty: left/right change nothing.
    menu.week_idx = 1;
    menu.settle_story_difficulty();
    assert_eq!(menu.story_diff(), "hard");
    assert!(!menu.step_story_difficulty(1));
    assert!(!menu.step_story_difficulty(-1));
    assert_eq!(menu.story_diff(), "hard");

    // Two difficulties: cycles between them only.
    menu.week_idx = 2;
    menu.settle_story_difficulty();
    assert_eq!(menu.story_diff(), "hard");
    assert!(menu.step_story_difficulty(1));
    assert_eq!(menu.story_diff(), "normal");
    assert!(menu.step_story_difficulty(1));
    assert_eq!(menu.story_diff(), "hard");

    // A week without the selected difficulty shows its last one, which is then kept.
    menu.story_difficulty = "easy".to_string();
    menu.week_idx = 2;
    assert_eq!(menu.story_diff(), "hard");
    menu.settle_story_difficulty();
    menu.week_idx = 0;
    assert_eq!(menu.story_diff(), "hard");
}

#[test]
fn options_tabs_jump_between_categories() {
    let items = build_options_items(&AppScene::default(), None);
    assert!(items.len() > 2);
    let first = items[0].category;
    let next = options_category_jump(&items, 0, 1);
    assert_ne!(items[next].category, first);
    assert!(next == 0 || items[next - 1].category != items[next].category);
    // Back from the second category lands on the first row.
    assert_eq!(options_category_jump(&items, next, -1), 0);
    // Back from the first category wraps to the start of the last one.
    let last = options_category_jump(&items, 0, -1);
    assert_eq!(items[last].category, items[items.len() - 1].category);
}

#[test]
fn options_rebinding_row_shows_the_prompt() {
    let items = display_options_items(Some((2, 1)), &AppScene::default(), None);
    let row = items
        .iter()
        .find(|i| i.action == OptionsAction::KeybindLane(2))
        .expect("keybind row");
    assert_eq!(row.value, "[PRESS KEY FOR ALT...]");
}

#[test]
fn mod_key_preferences_are_rebound_under_controls() {
    use crate::core::preferences::registry::SettingCategory;
    use crate::core::preferences::{ModPrefDef, ModPrefKind, UserPreferences};
    use crate::ui::main_menu::{ModKeyRebind, display_options_items_for_caps};

    let prefs = UserPreferences::in_memory();
    for (key, kind, default_value) in [
        ("dodge", ModPrefKind::Key, serde_json::json!(["Space", ""])),
        (
            "saw",
            ModPrefKind::Enum {
                options: vec!["default".into(), "disabled".into()],
                labels: Vec::new(),
            },
            serde_json::json!("default"),
        ),
    ] {
        prefs.register_mod_pref(ModPrefDef {
            mod_id: "qt-rewired".into(),
            key: key.into(),
            label: key.into(),
            description: String::new(),
            kind,
            default_value,
        });
    }
    let action = |key: &str| OptionsAction::ModPref {
        mod_id: "qt-rewired".into(),
        key: key.into(),
    };
    let items = build_options_items(&AppScene::default(), Some(&prefs));
    let category_of = |key: &str| {
        items
            .iter()
            .find(|i| i.action == action(key))
            .map(|i| i.category)
    };
    assert_eq!(category_of("dodge"), Some(SettingCategory::Controls));
    assert_eq!(category_of("saw"), Some(SettingCategory::Mods));

    let rebind = ModKeyRebind {
        mod_id: "qt-rewired".into(),
        key: "dodge".into(),
        slot: 0,
    };
    let shown = display_options_items_for_caps(
        None,
        Some(&rebind),
        &AppScene::default(),
        Some(&prefs),
        Default::default(),
    );
    let row = shown
        .iter()
        .find(|i| i.action == action("dodge"))
        .expect("dodge row");
    assert_eq!(row.value, "[PRESS KEY FOR PRIMARY...]");
}

#[test]
fn each_mod_gets_its_own_options_tab() {
    use crate::core::preferences::registry::SettingCategory;
    use crate::core::preferences::{ModPrefDef, ModPrefKind, UserPreferences};

    let prefs = UserPreferences::in_memory();
    // Registered interleaved: each mod's rows still end up together, in registration order.
    for (mod_id, key) in [
        ("zeta", "a"),
        ("qt-rewired", "lang"),
        ("zeta", "b"),
        ("qt-rewired", "saw"),
    ] {
        prefs.register_mod_pref(ModPrefDef {
            mod_id: mod_id.into(),
            key: key.into(),
            label: format!("Label {key}"),
            description: String::new(),
            kind: ModPrefKind::Bool,
            default_value: serde_json::json!(false),
        });
    }
    let items = build_options_items(&AppScene::default(), Some(&prefs));
    let mod_rows: Vec<(usize, Option<&str>, &str)> = items
        .iter()
        .enumerate()
        .filter(|(_, i)| i.category == SettingCategory::Mods)
        .map(|(n, i)| (n, i.tab().mod_id, i.label.as_str()))
        .collect();
    let order: Vec<(Option<&str>, &str)> = mod_rows.iter().map(|(_, m, l)| (*m, *l)).collect();
    assert_eq!(
        order,
        [
            (Some("qt-rewired"), "Label lang"),
            (Some("qt-rewired"), "Label saw"),
            (Some("zeta"), "Label a"),
            (Some("zeta"), "Label b"),
        ]
    );
    // Q/E steps from one mod's tab to the next.
    let qt_first = mod_rows[0].0;
    let zeta_first = mod_rows[2].0;
    assert_eq!(options_category_jump(&items, qt_first + 1, 1), zeta_first);
    assert_eq!(options_category_jump(&items, zeta_first, -1), qt_first);
}

#[test]
fn options_list_window_keeps_the_selection_visible() {
    assert_eq!(list_window_start(5, 4, 7), 0);
    assert_eq!(list_window_start(20, 0, 7), 0);
    assert_eq!(list_window_start(20, 10, 7), 7);
    assert_eq!(list_window_start(20, 19, 7), 13);
}

#[test]
fn pause_entries_step_left_away_from_the_selection() {
    let (x0, y0) = menu_target_coords(2, 2);
    let (x1, y1) = menu_target_coords(3, 2);
    let (x2, _) = menu_target_coords(0, 2);
    assert_eq!(x0, 80.0);
    assert_eq!(x1, 55.0);
    assert_eq!(x2, 30.0);
    assert_eq!(y1 - y0, 115.0);
}

#[test]
fn pause_time_is_minutes_and_seconds() {
    assert_eq!(format_song_time(0.0), "0:00");
    assert_eq!(format_song_time(-50.0), "0:00");
    assert_eq!(format_song_time(65_900.0), "1:05");
    assert_eq!(format_song_time(600_000.0), "10:00");
}

/// Odd-sized images centred on a whole pixel would start at x.5 and be blurred by filtering;
/// the snapped centre puts both edges on whole pixels (Story Mode difficulty images).
#[test]
fn pixel_snapped_center_puts_edges_on_whole_pixels() {
    // 265 px wide centred at 1070: edges at 937.5..1202.5 before snapping.
    let cx = pixel_snapped_center(1070.0, 265.0);
    assert_eq!(cx - 265.0 * 0.5, 938.0);
    assert_eq!(cx + 265.0 * 0.5, 1203.0);
    // Even sizes centred on a whole pixel are already aligned and do not move.
    assert_eq!(pixel_snapped_center(525.0, 66.0), 525.0);
    // Fractional centres (mid-tween) also snap.
    let cy = pixel_snapped_center(517.3, 63.0);
    assert_eq!((cy - 31.5).fract(), 0.0);
    // Converted to world space the edge stays whole (screen origin is whole).
    let left_world = flx(cx, 0.0, 0.0).x - 265.0 * 0.5;
    assert_eq!(left_world.fract(), 0.0);
}

#[test]
fn story_props_scale_around_their_frame_centre() {
    use crate::ui::story_menu::prop_center;

    // V-Slice `LevelProp`: scale without `updateHitbox`, so the drawn centre stays at the
    // unscaled frame centre whatever the scale (Cocoro uses 0.5).
    let top_left = Vec2::new(100.0, 40.0);
    let size = Vec2::new(400.0, 300.0);
    assert_eq!(prop_center(top_left, size), Vec2::new(300.0, 190.0));
}

#[test]
fn story_prop_slots_keep_equal_props_across_weeks() {
    use crate::animations::BaseAnimationData;
    use crate::ui::main_menu::LevelPropData;
    use crate::ui::story_menu::{PropSlotChange, prop_slot_change};

    let prop = |path: &str, x: f32| LevelPropData {
        asset_path: path.to_string(),
        offsets: [x, 80.0],
        animations: vec![BaseAnimationData {
            name: "idle".to_string(),
            prefix: "idle".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    };
    let bf = prop("ui/story-mode/props/bf", 150.0);

    // Same data in the same slot (bf from week 1 to week 2): the sprite and its animation stay.
    assert_eq!(
        prop_slot_change(&bf, Some(&bf.clone())),
        PropSlotChange::Keep
    );
    // Another character, or the same one at other offsets (tutorial's bf), is rebuilt.
    let pico = prop("ui/story-mode/props/pico-player", 150.0);
    assert_eq!(prop_slot_change(&bf, Some(&pico)), PropSlotChange::Rebuild);
    let moved = prop("ui/story-mode/props/bf", 100.0);
    assert_eq!(prop_slot_change(&bf, Some(&moved)), PropSlotChange::Rebuild);
    // A slot the week does not use, or cannot draw, is hidden.
    assert_eq!(prop_slot_change(&bf, None), PropSlotChange::Hide);
    let no_anims = LevelPropData {
        animations: Vec::new(),
        ..bf.clone()
    };
    assert_eq!(prop_slot_change(&bf, Some(&no_anims)), PropSlotChange::Hide);
}

#[test]
fn prop_idle_suffix_switches_only_dance_animations() {
    use crate::animations::AnimationController;
    use crate::play::plugin::script_commands::suffixed_dance_anim;

    let mut ctrl = AnimationController::default();
    for name in [
        "danceLeft",
        "danceRight",
        "danceLeft-scared",
        "danceRight-scared",
        "hey",
    ] {
        ctrl.add_anim(name, vec![0], 24.0, false);
    }
    ctrl.play("danceRight", true, false, 0);
    assert_eq!(
        suffixed_dance_anim(&ctrl, "-scared").as_deref(),
        Some("danceRight-scared")
    );
    ctrl.play("danceRight-scared", true, false, 0);
    assert_eq!(
        suffixed_dance_anim(&ctrl, "").as_deref(),
        Some("danceRight")
    );
    // Already suffixed, missing variant or not a dance: nothing to switch.
    assert_eq!(suffixed_dance_anim(&ctrl, "-scared"), None);
    assert_eq!(suffixed_dance_anim(&ctrl, "-sad"), None);
    ctrl.play("hey", true, false, 0);
    assert_eq!(suffixed_dance_anim(&ctrl, "-scared"), None);
}

#[test]
fn story_tracks_wrap_before_the_screen_edge_and_the_week_titles() {
    let center = SCREEN_WIDTH * 0.5 - SCREEN_WIDTH * 0.33;
    // Narrow titles: the screen edge is the limit.
    let free = tracks_width(&[100.0], &[80.0], 0);
    assert!((free - (center - 12.0) * 2.0).abs() < 0.01);
    // A wide title beside the list narrows it; its right edge stays clear of the title.
    let narrow = tracks_width(&[100.0, 480.0], &[80.0, 80.0], 0);
    assert!(narrow < free);
    assert!(center + narrow * 0.5 <= SCREEN_WIDTH * 0.5 - 240.0);
    // The wide title scrolled above the list does not count, nor can it leave no room.
    assert_eq!(tracks_width(&[480.0, 100.0], &[80.0, 80.0], 1), free);
    assert_eq!(tracks_width(&[1200.0], &[80.0], 0), 240.0);
}

#[test]
fn screen_fade_covers_waits_while_held_and_reveals() {
    let mut fade = ScreenFade::default();
    assert_eq!(fade.pose(), None);
    fade.start();
    // Black rises from below the screen, soft edge first.
    assert_eq!(
        fade.pose(),
        Some((SCREEN_HEIGHT * 2.0, SCREEN_HEIGHT, false))
    );
    assert!(fade.blocks_input() && !fade.is_covered());
    fade.step(0.3);
    fade.step(0.3);
    assert!(fade.is_covered());
    fade.hold();
    for _ in 0..100 {
        fade.step(0.1);
    }
    assert!(fade.is_covered());
    assert_eq!(fade.pose().map(|p| p.0), Some(0.0));
    fade.release();
    fade.step(0.1);
    assert!(!fade.blocks_input());
    fade.step(0.6);
    assert_eq!(fade.pose(), None);
}
