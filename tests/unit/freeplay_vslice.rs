use std::path::Path;

use bevy::prelude::Color;

use crate::core::save::GameSave;
use crate::mods::ModRegistry;
use crate::ui::freeplay::model::{
    FreeplayModel, FreeplayViewMode, HoldScroll, LetterSort, resolve_freeplay_view,
};
use crate::ui::freeplay::vslice::{
    TitleSheet, arrow_pressed, capsule_bpm_digits, capsule_rating_digit, capsule_target_pos,
    difficulty_dot_color, difficulty_dot_pos, difficulty_slide_x, flame_frame, flx_frame_center,
    parse_hex_color, parse_star_frames, parse_stars_layout, pixel_icon_origin_x, pixel_icon_path,
    schedule_flames, score_digit_frame, select_difficulty, smooth_lerp_precision, star_piece_pose,
    title_window,
};
use crate::ui::results::data::load_playable_character;
use bevy::math::{Quat, Vec2, Vec3};

#[test]
fn letter_sort_matches_titles_and_favorites() {
    assert!(LetterSort::All.matches("Bopeebo", false));
    assert!(LetterSort::Fav.matches("Bopeebo", true));
    assert!(!LetterSort::Fav.matches("Bopeebo", false));
    assert!(LetterSort::Hash.matches("2hot", false));
    assert!(!LetterSort::Hash.matches("Bopeebo", false));
    assert!(LetterSort::AB.matches("Bopeebo", false));
    assert!(LetterSort::AB.matches("apple", false));
    assert!(!LetterSort::AB.matches("Cocoa", false));
    assert!(LetterSort::UZ.matches("Zavodila", false));
    assert!(LetterSort::EH.matches("High", false));
    assert!(!LetterSort::S.matches("Tutorial", false));
    assert!(LetterSort::T.matches("tutorial", false));
    // `#` is `^[0-9]`: other symbols match no filter but ALL.
    assert!(!LetterSort::Hash.matches("!test", false));

    // V-Slice order: # · fav · ALL · A-B ... U-Z, wrapping; ALL is the default.
    assert_eq!(LetterSort::default(), LetterSort::All);
    assert_eq!(LetterSort::All.step(-1), LetterSort::Fav);
    assert_eq!(LetterSort::All.step(1), LetterSort::AB);
    assert_eq!(LetterSort::Hash.step(-1), LetterSort::UZ);
    assert_eq!(LetterSort::UZ.step(1), LetterSort::Hash);
    assert!(LetterSort::AB.sorts_alphabetically());
    assert!(!LetterSort::Fav.sorts_alphabetically());
}

#[test]
fn freeplay_view_mode_defaults_to_vslice_and_respects_override() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(manifest_dir.join("assets"), manifest_dir.join("no-mods"));

    use FreeplayViewMode::{Genesis, VSlice};
    assert_eq!(
        resolve_freeplay_view(&mods, None, VSlice),
        FreeplayViewMode::VSlice
    );
    assert_eq!(
        resolve_freeplay_view(&mods, Some("genesis"), VSlice),
        FreeplayViewMode::Genesis
    );
    assert_eq!(
        resolve_freeplay_view(&mods, Some("v-slice"), VSlice),
        FreeplayViewMode::VSlice
    );
    assert_eq!(
        resolve_freeplay_view(&mods, Some("unknown"), VSlice),
        FreeplayViewMode::VSlice
    );
    // The player's preference applies when neither a script nor a mod asks for a view.
    assert_eq!(resolve_freeplay_view(&mods, None, Genesis), Genesis);
    assert_eq!(
        resolve_freeplay_view(&mods, Some("vslice"), Genesis),
        VSlice
    );
}

#[test]
fn save_favorites_toggle_cleanly() {
    let mut save = GameSave::default();
    assert!(!save.is_favorite("bopeebo"));
    assert!(save.toggle_favorite("bopeebo"));
    assert!(save.is_favorite("bopeebo"));
    assert!(!save.toggle_favorite("bopeebo"));
    assert!(!save.is_favorite("bopeebo"));
}

#[test]
fn playable_characters_parse_freeplay_dj_from_base_assets() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(manifest_dir.join("assets"), manifest_dir.join("no-mods"));

    let bf = load_playable_character(&mods, "bf").expect("bf playable character");
    let bf_dj = bf.freeplay_dj.expect("bf freeplayDJ");
    assert_eq!(
        bf_dj.asset_path.as_deref(),
        Some("ui/freeplay/dj/bf/freeplay-boyfriend")
    );
    assert_eq!(bf_dj.animation_prefix("idle"), Some("Idle"));
    assert_eq!(bf_dj.animation_prefix("fistPump"), Some("Fist Pump"));
    assert_eq!(bf_dj.animation_prefix("loss"), Some("Fist Pump Loss"));

    let pico = load_playable_character(&mods, "pico").expect("pico playable character");
    let pico_dj = pico.freeplay_dj.expect("pico freeplayDJ");
    assert_eq!(
        pico_dj.asset_path.as_deref(),
        Some("ui/freeplay/dj/pico/freeplay-pico")
    );
}

#[test]
fn capsule_positions_and_hex_colors() {
    let (x0, y0) = capsule_target_pos(2, 2);
    let (x1, y1) = capsule_target_pos(3, 2);
    assert!(y1 > y0);
    assert!(x1 > x0);

    assert_eq!(
        parse_hex_color("#00ccff", Color::WHITE),
        Color::srgb_u8(0x00, 0xcc, 0xff)
    );
    assert_eq!(parse_hex_color("bad", Color::BLACK), Color::BLACK);
}

fn assert_close(actual: f32, expected: f32) {
    assert!(
        (actual - expected).abs() < 0.01,
        "expected {expected}, got {actual}"
    );
}

#[test]
fn capsule_targets_follow_vslice_intended_x_and_y() {
    // Selected capsule: index 1, `FreeplayState.originalPos.y` 235.6.
    let (x, y) = capsule_target_pos(4, 4);
    assert_close(x, 270.0 + 60.0 * 1.0_f32.sin());
    assert_close(y, 235.6);
    // The one above it (index 0) and five below (index 6, 10 px lower than the curve).
    let (x, y) = capsule_target_pos(3, 4);
    assert_close(x, 270.0);
    assert_close(y, 120.0);
    let (_, y) = capsule_target_pos(9, 4);
    assert_close(y, 6.0 * 115.6 + 120.0 + 10.0);
    // Two above (index -1): 50 px for the edge plus 100 px for being above the selection.
    let (_, y) = capsule_target_pos(2, 4);
    assert_close(y, -115.6 + 120.0 - 150.0);
}

#[test]
fn smooth_lerp_covers_99_percent_in_its_duration() {
    assert_close(smooth_lerp_precision(0.0, 100.0, 0.256, 0.256), 99.0);
    assert_close(smooth_lerp_precision(10.0, 100.0, 0.0, 0.256), 10.0);
}

#[test]
fn capsule_numbers_match_song_menu_item() {
    // `updateBPM`: 1xx starts at 186, '1' digits are nudged by -4 then +4 by their offset.
    let xs = |bpm| capsule_bpm_digits(bpm).map(|(d, x)| (d, (x * 10.0).round() / 10.0));
    assert_eq!(xs(100), [(1, 190.0), (0, 197.0), (0, 208.0)]);
    assert_eq!(xs(115), [(1, 190.0), (1, 197.0), (5, 204.0)]);
    assert_eq!(xs(90), [(0, 191.0), (9, 202.0), (0, 213.0)]);
    assert_eq!(xs(121), [(1, 190.0), (2, 197.0), (1, 208.0)]);
    assert_eq!(
        (capsule_rating_digit(7, 0), capsule_rating_digit(7, 1)),
        (0, 7)
    );
    assert_eq!(
        (capsule_rating_digit(12, 0), capsule_rating_digit(12, 1)),
        (1, 2)
    );
}

#[test]
fn trimmed_capsule_frames_keep_one_canvas() {
    // `capsule-bf.xml` frames 0 and 4: different trims of the same 612 x 132 canvas, so the
    // untrimmed top-left must not move between them (the capsule used to wobble).
    let canvas_top_left = |off: [f32; 2], size: [f32; 2]| {
        let c = flx_frame_center([0.0, 0.0], [306.0, 66.0], [0.8, 0.8], off, size, 0.0);
        (
            c.x - 0.8 * (size[0] * 0.5 + off[0]),
            -c.y - 0.8 * (size[1] * 0.5 + off[1]),
        )
    };
    let a = canvas_top_left([14.0, 1.0], [585.0, 131.0]);
    let b = canvas_top_left([0.0, 7.0], [612.0, 125.0]);
    assert_close(a.0, b.0);
    assert_close(a.1, b.1);
    // Scaled 0.8 around the canvas centre.
    assert_close(a.0, 306.0 * 0.2);
    assert_close(a.1, 66.0 * 0.2);
}

#[test]
fn pixel_icons_use_the_longest_existing_prefix() {
    let have = |names: &'static [&'static str]| {
        move |p: &str| {
            names
                .iter()
                .any(|n| p == format!("ui/freeplay/characters/{n}.png"))
        }
    };
    assert_eq!(
        pixel_icon_path("mom-car", have(&["mom"])).as_deref(),
        Some("ui/freeplay/characters/mom")
    );
    assert_eq!(
        pixel_icon_path("bf-pixel", have(&["bf", "bf-pixel"])).as_deref(),
        Some("ui/freeplay/characters/bf-pixel")
    );
    assert_eq!(pixel_icon_path("tankman", have(&["dad"])), None);
}

#[test]
fn stars_layout_reads_each_difficulty_block() {
    let raw = r#"{"AN":{"TL":{"L":[{"FR":[
        {"I":0,"DU":100,"E":[
            {"SI":{"SN":"difficulty stars","MX":[1.0,0,0,1.0,10.0,20.0]}},
            {"SI":{"SN":"diffuculty dot","MX":[1,0,0,1,50.0,30.0]}}]},
        {"I":100,"DU":100,"E":[
            {"SI":{"SN":"difficulty stars","MX":[2.0,0,0,2.0,8.7,16.7]}}]}
    ]}]}}}"#;
    let blocks = parse_stars_layout(raw);
    assert_eq!(blocks.len(), 2);
    // Star art sits at (1.3, 3.3) inside its symbol; bounds start at the smallest corner.
    let first = blocks[0][0];
    assert!(first.star);
    assert_close(first.top_left[0], 0.0);
    assert_close(first.top_left[1], 0.0);
    assert_close(first.scale, 0.814);
    assert!(!blocks[0][1].star);
    assert_close(blocks[0][1].top_left[0], 50.0 - 11.3);
    assert_close(blocks[0][1].top_left[1], 30.0 - 23.3);
    assert_close(blocks[1][0].scale, 2.0 * 0.814);
    assert!(parse_stars_layout("not json").is_empty());
}

#[test]
fn difficulty_dots_follow_refresh_dots() {
    // Five dots: group x 260 - 14.7 * 4, minus half of 5 * 30, 30 px apart at y 170.
    assert_close(difficulty_dot_pos(0, 5)[0], 260.0 - 58.8 - 75.0);
    assert_close(difficulty_dot_pos(4, 5)[0], 260.0 - 58.8 - 75.0 + 120.0);
    assert_close(difficulty_dot_pos(4, 5)[1], 170.0);
    // A ninth dot wraps to a second row.
    assert_close(difficulty_dot_pos(8, 9)[1], 200.0);
    assert_eq!(
        difficulty_dot_color("hard", true, true),
        Color::srgb_u8(0xFA, 0xFA, 0xFA)
    );
    assert_eq!(
        difficulty_dot_color("erect", false, true),
        Color::srgb_u8(0x34, 0x29, 0x6A)
    );
    assert_eq!(
        difficulty_dot_color("erect", true, false),
        Color::srgba_u8(0x12, 0x12, 0x12, 84)
    );
    let list: Vec<String> = ["easy", "normal", "hard"].map(String::from).to_vec();
    assert_eq!(select_difficulty(&list, "hard"), 2);
    assert_eq!(select_difficulty(&list, "erect"), 1);
}

#[test]
fn letter_icons_use_the_move_symbol_bitmap_and_bounce() {
    let anim = r#"{"SYMBOL_DICTIONARY":{"Symbols":[
        {"SYMBOL_name":"fav","TIMELINE":{"LAYERS":[{"Frames":[{"elements":[
            {"ATLAS_SPRITE_instance":{"name":"0011"}}]}]}]}},
        {"SYMBOL_name":"movin fav","TIMELINE":{"LAYERS":[{"Frames":[{"elements":[
            {"ATLAS_SPRITE_instance":{"name":"0023"}}]}]}]}},
        {"SYMBOL_name":"fav move","TIMELINE":{"LAYERS":[{"Frames":[
            {"duration":2,"elements":[{"SYMBOL_Instance":{"SYMBOL_name":"movin fav",
                "Matrix3D":{"m00":1.1,"m31":-59.0}}}]},
            {"duration":1,"elements":[{"SYMBOL_Instance":{"SYMBOL_name":"movin fav",
                "Matrix3D":{"m00":1.1,"m31":-63.0}}}]}]}]}}]}}"#;
    let map = r#"{"ATLAS":{"SPRITES":[
        {"SPRITE":{"name":"0011","x":0,"y":0,"w":5,"h":5}},
        {"SPRITE":{"name":"0023","x":10,"y":20,"w":46,"h":50,"rotated":true}}]}}"#;
    let icons = crate::ui::freeplay::vslice::parse_letter_icons(anim, map);
    let fav = icons.get(LetterSort::Fav.atlas_symbol()).unwrap();
    // The `move` symbol's own bitmap, not the static `fav` one (drawn rotated).
    assert_eq!(fav.rect, bevy::math::Rect::new(10.0, 20.0, 56.0, 70.0));
    assert!(fav.rotated);
    assert_close(fav.scale, 1.1);
    assert_eq!(fav.bounce_y, [0.0, 0.0, -4.0]);
}

#[test]
fn letter_icons_cover_every_category_in_base_assets() {
    let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets/ui/freeplay/interface/sorted-letters");
    let anim = std::fs::read_to_string(dir.join("Animation.json")).unwrap();
    let map = std::fs::read_to_string(dir.join("spritemap1.json")).unwrap();
    let icons = crate::ui::freeplay::vslice::parse_letter_icons(&anim, &map);
    for category in LetterSort::ALL {
        let icon = icons.get(category.atlas_symbol());
        assert!(icon.is_some_and(|i| i.bounce_y.len() > 1), "{category:?}");
    }
}

fn list_song(id: &str, difficulties: &[&str]) -> crate::ui::main_menu::FreeplaySongEntry {
    crate::ui::main_menu::FreeplaySongEntry {
        id: id.to_string(),
        name: id.to_string(),
        difficulties: difficulties.iter().map(|d| (*d).to_string()).collect(),
        variation: "default".to_string(),
        color: String::new(),
        week_label: Default::default(),
        charts: Vec::new(),
        level_id: None,
    }
}

#[test]
fn navigation_walks_the_listed_songs_and_random() {
    let songs = [
        list_song("alpha", &["hard", "erect"]),
        list_song("no-erect", &["hard"]),
        list_song("gamma", &["hard", "erect"]),
        list_song("delta", &["hard"]),
    ];
    let mut model = FreeplayModel::default();
    let mut song = 0;
    let list = model.song_list(&songs, "erect", None, None);
    assert_eq!(list, [0, 2]);
    model.set_difficulty_list(list, &mut song);
    // Every step lands on a listed song or on Random: the selection never falls off the list.
    let mut slots = Vec::new();
    for _ in 0..4 {
        model.step_selection(&mut song, 1);
        slots.push((model.selected_slot(song), song));
    }
    assert_eq!(slots, [(2, 2), (0, 2), (1, 0), (2, 2)]);
    model.step_selection(&mut song, -2);
    assert!(model.random_selected);

    // A difficulty the song lacks moves to the nearest song that has it.
    model.random_selected = false;
    song = 3;
    let hard = model.song_list(&songs, "hard", None, None);
    model.set_difficulty_list(hard, &mut song);
    assert_eq!(song, 3);
    let erect = model.song_list(&songs, "erect", None, None);
    model.set_difficulty_list(erect, &mut song);
    assert_eq!((song, model.selected_slot(song)), (2, 2));

    // A filter without the song goes to the first one left; with none, to Random.
    model.letter_sort = LetterSort::AB;
    let filtered = model.song_list(&songs, "erect", None, None);
    model.set_filtered_list(filtered, &mut song);
    assert_eq!((song, model.selected_slot(song)), (0, 1));
    model.set_filtered_list(Vec::new(), &mut song);
    assert!(model.random_selected);
}

#[test]
fn held_direction_repeats_after_a_delay() {
    let mut hold = HoldScroll::default();
    assert!(hold.update(true, true, 0.01));
    assert!(!hold.update(true, false, 0.5));
    assert!(hold.update(true, false, 0.5));
    assert!(!hold.update(true, false, 0.05));
    assert!(hold.update(true, false, 0.05));
    assert!(!hold.update(false, false, 0.05));
    assert!(!hold.update(true, false, 0.5));
}

#[test]
fn long_titles_stay_inside_the_capsule() {
    let fits = title_window(200.0, 290.0, Some(2.0));
    assert!(!fits.clipped);
    assert_close(fits.to, 200.0);
    let unselected = title_window(400.0, 290.0, None);
    assert!(unselected.clipped);
    assert_close(unselected.from, 0.0);
    assert_close(unselected.to, 288.0);
    // At the end of its slide the end of the title shows.
    let end = title_window(400.0, 290.0, Some(2.75));
    assert_close(end.from, 114.0);
    assert_close(end.to, 400.0);

    let sheet = TitleSheet::new(["ab"; 70].into_iter());
    assert_eq!((sheet.rows, sheet.columns), (64, 2));
    assert_eq!(sheet.title_pos(0), Some(Vec2::new(12.0, 12.0)));
    let second_column = sheet.title_pos(64).unwrap();
    assert_close(second_column.x, sheet.cell_w as f32 + 12.0);
    assert_eq!(sheet.title_pos(64 * 2), None);
    assert!(
        TitleSheet::new(["x".repeat(5000).as_str()].into_iter())
            .size()
            .x
            <= 8192
    );
}

#[test]
fn icon_origin_follows_the_icon_drawn() {
    // A mod's `sserafim-kazuha-lua` draws the wide `sserafim-kazuha` icon.
    let rel = pixel_icon_path("sserafim-kazuha-lua", |p| {
        p == "ui/freeplay/characters/sserafim-kazuha.png"
    })
    .unwrap();
    assert_close(pixel_icon_origin_x(&rel), 195.0);
    assert_close(
        pixel_icon_origin_x("ui/freeplay/characters/parents-christmas"),
        140.0,
    );
    assert_close(pixel_icon_origin_x("ui/freeplay/characters/dad"), 100.0);
}

#[test]
fn week_labels_space_out_level_ids() {
    use crate::ui::main_menu::spaced_level_id;
    assert_eq!(spaced_level_id("week1"), "week 1");
    assert_eq!(spaced_level_id("bonusWeek2"), "bonus Week 2");
    assert_eq!(spaced_level_id("tutorial"), "tutorial");
}

#[test]
fn ratings_above_ten_hold_lit_stars() {
    let raw =
        std::fs::read_to_string("assets/ui/freeplay/difficulty/freeplay-stars/Animation.json")
            .unwrap();
    let blocks = parse_stars_layout(&raw);
    let frames = parse_star_frames(&raw);
    assert_eq!(frames.len(), 100);
    let lit = |rating: usize| {
        blocks[rating - 1]
            .iter()
            .filter(|p| p.star)
            .filter(|p| {
                // Lit at every moment, unlike the flash the other stars go through.
                (0..100).all(|f| {
                    star_piece_pose(p, &frames, f as f32 / 24.0 + 0.001).0.min == Vec2::ZERO
                })
            })
            .count()
    };
    assert_eq!([lit(1), lit(10), lit(11), lit(15)], [0, 0, 1, 5]);
    // At rest a star is where the block puts it.
    let rest = blocks[0].iter().find(|p| p.star).unwrap();
    let (_, top_left, scale) = star_piece_pose(rest, &frames, 0.0);
    assert_close(top_left[0], rest.top_left[0]);
    assert_close(scale, rest.scale);
}

#[test]
fn flames_light_up_one_by_one() {
    let mut lit = [None; 5];
    schedule_flames(&mut lit, 3, 10.0);
    assert_eq!(lit, [Some(10.0), Some(10.25), Some(10.5), None, None]);
    // More rating keeps the burning ones; less puts them out.
    schedule_flames(&mut lit, 4, 11.0);
    assert_eq!(lit[3], Some(11.0));
    schedule_flames(&mut lit, 1, 12.0);
    assert_eq!(lit, [Some(10.0), None, None, None, None]);
    assert_eq!(flame_frame(0.0, 10), 0);
    assert_eq!(flame_frame(10.1 / 24.0, 10), 2);
}

#[test]
fn difficulty_images_slide_past_each_other() {
    assert_eq!(difficulty_slide_x(0.0, true), (500.0, 90.0));
    assert_eq!(difficulty_slide_x(0.2, true), (90.0, -320.0));
    assert_eq!(difficulty_slide_x(0.0, false), (-320.0, 90.0));
    assert_eq!(difficulty_slide_x(1.0, false), (90.0, 500.0));
}

#[test]
fn a_changed_score_digit_flashes_once_and_settles() {
    // `<DIGIT> DIGITAL`: two full frames of glow, two smaller ones, then the plain digit.
    let frames = [10, 11, 12, 13, 14];
    assert_eq!(score_digit_frame(&frames, 0.0), Some(10));
    assert_eq!(score_digit_frame(&frames, 2.5 / 24.0), Some(12));
    assert_eq!(score_digit_frame(&frames, 60.0), Some(14));
    assert_eq!(score_digit_frame(&frames, f32::INFINITY), Some(14));
    assert_eq!(score_digit_frame(&[], 0.0), None);
}

#[test]
fn only_the_arrow_just_used_shows_as_pressed() {
    let slide = Some((3.0, true));
    assert!(arrow_pressed(slide, true, 3.05));
    assert!(!arrow_pressed(slide, false, 3.05));
    assert!(!arrow_pressed(slide, true, 3.1));
    assert!(!arrow_pressed(None, true, 0.0));
}

#[test]
fn the_freeplay_menu_preference_switches_the_view_both_ways() {
    use bevy::prelude::{App, Update};

    use crate::core::preferences::UserPreferences;
    use crate::ui::freeplay::model::resolve_freeplay_view_system;
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mods = ModRegistry::discover(manifest_dir.join("assets"), manifest_dir.join("no-mods"));
    let prefs = UserPreferences::in_memory();
    let mut app = App::new();
    app.insert_resource(mods)
        .insert_resource(prefs.clone())
        .init_resource::<FreeplayModel>()
        .add_systems(Update, resolve_freeplay_view_system);
    let view = |app: &mut App| {
        app.update();
        app.world().resource::<FreeplayModel>().view_mode
    };
    assert_eq!(view(&mut app), FreeplayViewMode::VSlice);
    prefs.step_saved("freeplayMenu", 1).unwrap();
    assert_eq!(view(&mut app), FreeplayViewMode::Genesis);
    prefs.step_saved("freeplayMenu", 1).unwrap();
    assert_eq!(view(&mut app), FreeplayViewMode::VSlice);
}

#[test]
fn clear_percentage_ends_next_to_the_percent_sign() {
    use crate::ui::freeplay::vslice::{completion_text_x, step_completion};
    assert_eq!(completion_text_x("0"), 1209.0);
    assert_eq!(completion_text_x("94"), 1185.0);
    assert_eq!(completion_text_x("100"), 1175.0);
    // The shown value is floored, so it has to land on the target.
    let mut shown = 0.0;
    for _ in 0..200 {
        shown = step_completion(shown, 100.0, 0.1);
    }
    assert_eq!(shown, 100.0);
}

#[test]
fn ost_header_is_empty_for_songs_outside_the_official_albums() {
    use crate::ui::freeplay::vslice::ost_name;
    assert_eq!(ost_name(None, None, true), "OFFICIAL OST");
    assert_eq!(ost_name(None, None, false), "");
    let mut album: crate::ui::freeplay_data::AlbumData =
        serde_json::from_str(r#"{"name":"Mod","albumArtAsset":"a"}"#).unwrap();
    assert!(album.album_title_asset.is_empty());
    assert_eq!(ost_name(None, Some(&album), false), "");
    album.album_ost_name = Some("MOD OST".to_string());
    assert_eq!(ost_name(None, Some(&album), false), "MOD OST");
    assert_eq!(ost_name(Some("SCRIPT"), Some(&album), true), "SCRIPT");
}

#[test]
fn frames_stored_on_their_side_are_turned_upright() {
    use crate::animations::SparrowAtlas;
    use crate::ui::freeplay::vslice::FrameGeom;
    let atlas = SparrowAtlas::parse(
        r#"<TextureAtlas imagePath="t.png">
        <SubTexture name="idle0000" x="0" y="0" width="120" height="318" frameX="0" frameY="0" frameWidth="318" frameHeight="120" rotated="true"/>
        <SubTexture name="flat0000" x="120" y="0" width="50" height="40"/>
        </TextureAtlas>"#,
    );
    let (layout, indices) = atlas.build_layout();
    let geom = FrameGeom::of_atlas(&atlas, &indices, layout.textures.len());
    let up = geom.rotation(indices["idle0000"]) * Vec3::X;
    assert!((up - Vec3::Y).length() < 1e-5);
    assert_eq!(geom.rotation(indices["flat0000"]), Quat::IDENTITY);
}

#[test]
fn ratings_climb_from_stars_to_fire_to_blue_fire() {
    use crate::ui::freeplay::vslice::{beyond_the_stars, exact_rating_text, fire_counts};
    assert!(!beyond_the_stars(30));
    assert!(beyond_the_stars(31));
    assert_eq!(fire_counts(0), (0, 0));
    assert_eq!(fire_counts(10), (0, 0));
    assert_eq!(fire_counts(11), (1, 0));
    assert_eq!(fire_counts(20), (10, 0));
    assert_eq!(fire_counts(21), (10, 1));
    assert_eq!(fire_counts(30), (10, 10));
    assert_eq!(fire_counts(i32::MAX), (10, 10));

    assert_eq!(exact_rating_text(Some(4.375)), "4.38");
    assert_eq!(exact_rating_text(Some(12.0)), "12.00");
    assert_eq!(exact_rating_text(None), "");
}
