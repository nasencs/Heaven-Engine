//! Results screen data (ranks, playable characters, animations, music, sticker packs), the
//! sticker transition's layout and the scripting APIs that customise both.

use std::path::PathBuf;

use crate::mods::ModRegistry;
use crate::play::hud::judgement::{ClearRank, Tallies};
use crate::scripting::api::{ScriptCommand, ScriptStateSnapshot};
use crate::ui::results::character::{ClipPlayer, OnFinish};
use crate::ui::results::data::{
    self, PlayableCharacterData, ResultsAnimationData, StartFrameLabel,
};
use crate::ui::results::{percent_digit_offsets, score_slots};
use crate::ui::stickers::{StickerRng, plan_stickers};
use crate::utils::constants::{SCREEN_HEIGHT, SCREEN_WIDTH};

fn repo_assets() -> ModRegistry {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    ModRegistry::discover(root.join("assets"), root.join("mods-missing"))
}

fn tallies(sick: u32, good: u32, bad: u32, shit: u32, missed: u32) -> Tallies {
    let hit = sick + good + bad + shit;
    Tallies {
        sick,
        good,
        bad,
        shit,
        missed,
        total_notes_hit: hit,
        total_notes: hit + missed,
        max_combo: hit,
        ..Tallies::default()
    }
}

#[test]
fn rank_follows_the_clear_completion() {
    assert_eq!(data::results_rank(&Tallies::default()), ClearRank::Loss);
    assert_eq!(
        data::results_rank(&tallies(10, 0, 0, 0, 0)),
        ClearRank::Marvelous
    );
    // Every note hit as sick or good, not all sick: perfect.
    assert_eq!(
        data::results_rank(&tallies(9, 1, 0, 0, 0)),
        ClearRank::Perfect
    );
    assert_eq!(
        data::results_rank(&tallies(8, 1, 1, 0, 0)),
        ClearRank::Excellent
    );
    assert_eq!(
        data::results_rank(&tallies(8, 0, 2, 0, 0)),
        ClearRank::Great
    );
    assert_eq!(data::results_rank(&tallies(6, 0, 4, 0, 0)), ClearRank::Good);
    assert_eq!(data::results_rank(&tallies(5, 0, 0, 0, 5)), ClearRank::Loss);
    // Misses count against the completion twice (they lower sick+good and add a note).
    assert_eq!(data::clear_percent(&tallies(8, 0, 0, 0, 2)), 60);
}

#[test]
fn story_tallies_add_up_and_keep_the_best_combo() {
    let first = Tallies {
        max_combo: 40,
        combo: 12,
        ..tallies(30, 5, 0, 0, 1)
    };
    let second = Tallies {
        max_combo: 25,
        combo: 25,
        ..tallies(20, 0, 1, 0, 0)
    };
    let level = data::combine_tallies(&data::combine_tallies(&Tallies::default(), &first), &second);
    assert_eq!(level.sick, 50);
    assert_eq!(level.good, 5);
    assert_eq!(level.bad, 1);
    assert_eq!(level.missed, 1);
    assert_eq!(level.total_notes, first.total_notes + second.total_notes);
    assert_eq!(level.max_combo, 40);
    assert_eq!(level.combo, 25);
}

#[test]
fn rank_animations_fall_back_to_the_nearest_rank() {
    let json = r#"{
        "ownedChars": ["hero"],
        "results": {
            "music": { "GOOD": "music/good" },
            "great": [{ "assetPath": "great" }],
            "loss": [{ "assetPath": "loss" }]
        }
    }"#;
    let character: PlayableCharacterData = serde_json::from_str(json).unwrap();
    let results = character.results.as_ref().unwrap();
    let first = |rank| {
        results
            .animations(rank)
            .first()
            .and_then(|a| a.asset_path().map(str::to_string))
    };
    assert_eq!(first(ClearRank::Great).as_deref(), Some("great"));
    // A missing rank uses the next worse one with animations...
    assert_eq!(first(ClearRank::Marvelous).as_deref(), Some("great"));
    assert_eq!(first(ClearRank::Good).as_deref(), Some("loss"));
    // ...and music falls back the same way, to a better rank when no worse one has any.
    assert_eq!(results.music(ClearRank::Loss), Some("music/good"));
    assert_eq!(results.music(ClearRank::Perfect), Some("music/good"));
}

#[test]
fn start_frame_label_choices_roll_in_order() {
    let label: StartFrameLabel = serde_json::from_str(
        r#"[{ "label": "rare", "chance": 5 }, { "label": "odd", "chance": 20 }, { "label": "intro" }]"#,
    )
    .unwrap();
    let mut rolls = [50.0, 10.0].into_iter();
    assert_eq!(label.pick(|| rolls.next().unwrap_or(99.0)), "odd");
    assert_eq!(label.pick(|| 1.0), "rare");
    assert_eq!(label.pick(|| 99.0), "intro");
    let one: StartFrameLabel = serde_json::from_str(r#""intro""#).unwrap();
    assert_eq!(one.pick(|| 0.0), "intro");
}

#[test]
fn animation_filters_and_library_prefixes() {
    let anim: ResultsAnimationData = serde_json::from_str(
        r#"{ "renderType": "sparrow", "assetPath": "shared:results/bf-perfect", "filter": "naughty" }"#,
    )
    .unwrap();
    assert!(anim.is_sparrow());
    assert_eq!(anim.asset_path(), Some("results/bf-perfect"));
    assert!(anim.passes_filter(true));
    assert!(!anim.passes_filter(false));
    let safe: ResultsAnimationData = serde_json::from_str(r#"{ "filter": "safe" }"#).unwrap();
    assert!(!safe.passes_filter(true));
    assert!(safe.passes_filter(false));
}

#[test]
fn clips_hold_loop_by_label_or_frame() {
    let lens = |clip: &str| match clip {
        "" => 10,
        "intro" => 3,
        "loop" => 2,
        _ => 0,
    };
    let mut player = ClipPlayer::new("intro");
    let label = OnFinish::LoopLabel("loop".to_string());
    player.advance(3.5 / 24.0, 24.0, &label, lens);
    assert_eq!((player.clip.as_str(), player.frame), ("loop", 0));
    player.advance(2.0 / 24.0, 24.0, &label, lens);
    assert_eq!((player.clip.as_str(), player.frame), ("loop", 0));

    let mut held = ClipPlayer::new("");
    held.advance(1.0, 24.0, &OnFinish::Hold, lens);
    assert_eq!(held.frame, 9);

    // A DJ's confirm: its atlas loops to the idle, but the DJ must wait for the song.
    let mut confirm = ClipPlayer::new("intro");
    confirm.hold();
    confirm.advance(1.0, 24.0, &label, lens);
    confirm.advance(1.0, 24.0, &label, lens);
    assert_eq!((confirm.clip.as_str(), confirm.frame), ("intro", 2));

    let mut from_frame = ClipPlayer::new("");
    from_frame.advance(10.5 / 24.0, 24.0, &OnFinish::LoopFrame(6), lens);
    assert_eq!(from_frame.frame, 6);

    let data: ResultsAnimationData =
        serde_json::from_str(r#"{ "looped": false, "loopFrame": 4 }"#).unwrap();
    assert_eq!(OnFinish::from_data(&data), OnFinish::Hold);
    let data: ResultsAnimationData =
        serde_json::from_str(r#"{ "loopFrame": 4, "loopFrameLabel": "loop" }"#).unwrap();
    assert_eq!(
        OnFinish::from_data(&data),
        OnFinish::LoopLabel("loop".to_string())
    );
}

#[test]
fn stage_characters_map_to_their_playable_character() {
    let owners = vec![
        (
            "bf".to_string(),
            vec!["bf".to_string(), "bf-car".to_string()],
        ),
        (
            "pico".to_string(),
            vec!["pico-playable".to_string(), "pico-blazin".to_string()],
        ),
    ];
    assert_eq!(
        data::owner_of(&owners, "pico-blazin").as_deref(),
        Some("pico")
    );
    assert_eq!(data::owner_of(&owners, "bf-car").as_deref(), Some("bf"));
    // A character named like a playable character belongs to it even when not listed.
    assert_eq!(data::owner_of(&owners, "pico").as_deref(), Some("pico"));
    assert_eq!(data::owner_of(&owners, "dad"), None);

    let mods = repo_assets();
    assert_eq!(data::results_character_id(&mods, "pico-playable"), "pico");
    assert_eq!(data::results_character_id(&mods, "pico-blazin"), "pico");
    assert_eq!(data::results_character_id(&mods, "bf"), "bf");
    assert_eq!(data::results_character_id(&mods, "unknown"), "bf");
}

#[test]
fn shipped_playable_characters_cover_every_rank() {
    let mods = repo_assets();
    for id in ["bf", "pico"] {
        let character = data::load_playable_character(&mods, id)
            .unwrap_or_else(|| panic!("{id}.json should parse"));
        let results = character.results.as_ref().expect("results");
        for rank in ClearRank::ALL {
            let anims = results.animations(rank);
            assert!(!anims.is_empty(), "{id} {rank:?}");
            for anim in anims {
                let path = anim.asset_path().expect("assetPath");
                let found = if anim.is_sparrow() {
                    mods.resolve_file(&format!("{path}.png")).is_some()
                } else {
                    mods.resolve_file(&format!("{path}/Animation.json"))
                        .is_some()
                };
                assert!(found, "{id} {rank:?}: '{path}' missing");
            }
            let music = results.music(rank).map_or_else(
                || data::default_results_music(rank).to_string(),
                str::to_string,
            );
            let (intro, looped) = data::music_files(&music);
            assert!(
                mods.resolve_file(&looped).is_some() || mods.resolve_file(&intro).is_some(),
                "{id} {rank:?}: no music in '{music}'"
            );
        }
    }
    let pico = data::load_playable_character(&mods, "pico").unwrap();
    let good = &pico.results.as_ref().unwrap().animations(ClearRank::Good)[0];
    let expected: StartFrameLabel = serde_json::from_str(
        r#"[{ "label": "intro fat gf", "chance": 5 }, { "label": "intro cass", "chance": 20 }, { "label": "intro" }]"#,
    )
    .unwrap();
    assert_eq!(good.start_frame_label, expected);
    assert_eq!(good.loop_frame_label.as_deref(), Some("loop"));
    assert_eq!(good.symbol_scales.len(), 2);
}

#[test]
fn song_title_uses_the_credited_artist() {
    let credits = vec![
        "Charter: someone".to_string(),
        "Artist: Kawai Sprite".to_string(),
    ];
    assert_eq!(
        data::credits_artist(&credits).as_deref(),
        Some("Kawai Sprite")
    );
    assert_eq!(data::credits_artist(&["Artist:  ".to_string()]), None);
}

#[test]
fn sticker_pack_priority_is_script_then_song_then_character() {
    assert_eq!(
        data::resolve_sticker_pack(Some("mine"), Some("song"), Some("char")),
        "mine"
    );
    assert_eq!(
        data::resolve_sticker_pack(None, Some("song"), Some("char")),
        "song"
    );
    // An empty song pack (a variation that wants the character's) defers to the character.
    assert_eq!(
        data::resolve_sticker_pack(None, Some(""), Some("char")),
        "char"
    );
    assert_eq!(data::resolve_sticker_pack(None, None, None), "default");
}

#[test]
fn song_metadata_carries_sticker_packs_per_difficulty() {
    let mods = repo_assets();
    let load = |song: &str, diff: &str| {
        crate::play::song::load_song_chart_in(&mods, song, diff, "default")
            .unwrap_or_else(|e| panic!("{song}/{diff}: {e}"))
            .sticker_pack
    };
    assert_eq!(load("darnell", "hard").as_deref(), Some("bonus-weekend1"));
    assert_eq!(load("darnell", "bf-hard").as_deref(), Some(""));
    assert_eq!(load("tutorial", "hard").as_deref(), Some("bonus-tutorial"));
    assert_eq!(load("bopeebo", "hard"), None);
}

#[test]
fn shipped_sticker_packs_load() {
    let mods = repo_assets();
    for id in [
        "default",
        "standard-bf",
        "standard-pico",
        "bonus-weekend1",
        "bonus-tutorial",
    ] {
        let pack = crate::ui::stickers::load_sticker_pack(&mods, id)
            .unwrap_or_else(|| panic!("sticker pack {id}"));
        assert!(!pack.stickers.is_empty(), "{id}");
    }
    assert!(crate::ui::stickers::load_sticker_pack(&mods, "../escape").is_none());
}

#[test]
fn stickers_cover_the_screen_and_end_centred() {
    let sizes = [[200.0, 180.0], [150.0, 160.0], [240.0, 220.0]];
    let plan = plan_stickers(&sizes, &mut StickerRng::new(7));
    assert!(plan.len() > 20, "{}", plan.len());
    // Timings rise from 0 and stay inside the spread.
    assert_eq!(plan[0].timing_s, 0.0);
    assert!(plan.windows(2).all(|w| w[0].timing_s <= w[1].timing_s));
    assert!(plan.iter().all(|s| s.timing_s < 0.9));
    let last = plan.last().unwrap();
    assert_eq!(last.angle_deg, 0.0);
    let [w, h] = sizes[last.image];
    assert_eq!(
        last.top_left,
        [(SCREEN_WIDTH - w) * 0.5, (SCREEN_HEIGHT - h) * 0.5]
    );
    // Rows reach past the bottom-right corner.
    let max_y = plan.iter().map(|s| s.top_left[1]).fold(f32::MIN, f32::max);
    let max_x = plan.iter().map(|s| s.top_left[0]).fold(f32::MIN, f32::max);
    assert!(max_y > SCREEN_HEIGHT - 120.0, "{max_y}");
    assert!(max_x + 100.0 > SCREEN_WIDTH, "{max_x}");
    assert!(plan.iter().all(|s| (-60.0..=70.0).contains(&s.angle_deg)));
    assert!(plan_stickers(&[], &mut StickerRng::new(1)).is_empty());
}

#[test]
fn score_digits_right_align_and_percent_digits_shift() {
    assert_eq!(score_slots(0, 4), [None, None, None, None]);
    assert_eq!(score_slots(305, 5), [None, None, Some(3), Some(0), Some(5)]);
    assert_eq!(score_slots(123_456, 3), [Some(9), Some(9), Some(9)]);
    assert_eq!(score_slots(-5, 2), [None, None]);
    assert_eq!(percent_digit_offsets(1, false), [[72.0, 72.0]]);
    assert_eq!(
        percent_digit_offsets(3, false),
        [[-72.0, 72.0], [0.0, 72.0], [72.0, 72.0]]
    );
    assert_eq!(percent_digit_offsets(2, true), [[-24.0, 0.0], [8.0, -4.0]]);
}

#[test]
fn results_script_apis_queue_commands() {
    let rhai = r#"fn on_create() {
        set_sticker_pack("bonus-weekend1");
        set_results_character("pico");
        skip_results();
        skip_results(false);
    }"#;
    let lua = r#"function on_create()
        set_sticker_pack("bonus-weekend1")
        set_results_character("pico")
        skip_results()
        skip_results(false)
    end"#;
    for (ext, code) in [("rhai", rhai), ("lua", lua)] {
        let cmds =
            super::scripting_runtime_apis::run_create(ext, code, ScriptStateSnapshot::default());
        let wanted: Vec<String> = cmds
            .iter()
            .filter_map(|c| match c {
                ScriptCommand::SetStickerPack(id) => Some(format!("pack:{id}")),
                ScriptCommand::SetResultsCharacter(id) => Some(format!("char:{id}")),
                ScriptCommand::SkipResults(skip) => Some(format!("skip:{skip}")),
                _ => None,
            })
            .collect();
        assert_eq!(
            wanted,
            [
                "pack:bonus-weekend1",
                "char:pico",
                "skip:true",
                "skip:false"
            ],
            "{ext}"
        );
    }
    // Ids are folder names: paths are refused with a script error.
    let dir = std::env::temp_dir().join(format!("heaven-results-api-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mods = ModRegistry::discover(dir.clone(), dir.join("mods-missing"));
    let mut host = crate::scripting::ScriptHost::with_registry(mods.clone());
    host.load_source(
        "rhai",
        crate::scripting::ScriptSource::inline(
            "bad.rhai",
            "demo",
            r#"fn on_create() { set_sticker_pack("../x"); }"#,
        ),
    )
    .unwrap();
    let mut store = crate::mods::ModStore::with_root(&dir);
    let mut ctx = host.make_context(ScriptStateSnapshot::default(), &mods, &mut store);
    let mut ev =
        crate::scripting::events::ScriptEvent::new(crate::scripting::events::HookKind::Create);
    host.dispatch(
        &crate::scripting::events::HookKind::Create,
        &mut ev,
        &mut ctx,
    );
    let ctx = host.finalize_context(ctx, &mut store);
    assert_eq!(host.runtime_errors.len(), 1, "{:?}", host.runtime_errors);
    assert!(
        !ctx.commands
            .iter()
            .any(|c| matches!(c, ScriptCommand::SetStickerPack(_)))
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn gameplay_and_menu_scripts_store_results_choices() {
    let mut state =
        crate::play::scene::PlayState::new(crate::play::types::PlayStateParams::default());
    let mut playlist = crate::play::playlist::PlayStatePlaylist::default();
    for cmd in [
        ScriptCommand::SetStickerPack("bonus-tutorial".to_string()),
        ScriptCommand::SetResultsCharacter("pico".to_string()),
        ScriptCommand::SkipResults(true),
    ] {
        assert!(state.apply_state_script_command(&cmd, &mut playlist));
    }
    assert_eq!(playlist.sticker_pack.as_deref(), Some("bonus-tutorial"));
    assert_eq!(playlist.results_character.as_deref(), Some("pico"));
    assert!(playlist.skip_results);
    state.apply_state_script_command(&ScriptCommand::SetStickerPack(String::new()), &mut playlist);
    assert_eq!(playlist.sticker_pack, None);

    let mut look = crate::ui::menu_scripts::MenuScriptLook::default();
    assert!(look.apply(&ScriptCommand::SetStickerPack("standard-pico".to_string())));
    assert_eq!(look.sticker_pack(), Some("standard-pico"));
    assert!(look.apply(&ScriptCommand::SetStickerPack(String::new())));
    assert_eq!(look.sticker_pack(), None);
}

/// Pico's Great/Excellent animation grows its `white` and `black` flash symbols 10x and 15x.
/// The bounds the pieces are centred on must be measured before that, or the whole
/// character is drawn tens of thousands of pixels off screen.
#[test]
fn symbol_scales_do_not_move_the_atlas_bounds() {
    use crate::ui::results::character::load_atlas;
    use crate::ui::results::data::SymbolScale;
    let dir = std::path::PathBuf::from(
        "assets/gameplay/playable-characters/pico/results/graphics/results-great",
    );
    let scales: Vec<SymbolScale> = serde_json::from_str(
        r#"[{"symbol": "white", "scale": 10, "offset": 500},
            {"symbol": "black", "scale": 15, "offset": 500}]"#,
    )
    .expect("scales");
    let plain = load_atlas(dir.clone(), Vec::new(), Vec::new()).expect("atlas");
    let scaled = load_atlas(dir, Vec::new(), scales).expect("atlas");
    assert_eq!(scaled.bounds(), plain.bounds());
    let (_, [w, h]) = plain.bounds();
    assert!(w < 4_000.0 && h < 2_000.0, "{:?}", plain.bounds());
}

#[test]
fn lazer_accuracy_drives_the_rank_and_percent_and_adds_up_in_story_mode() {
    use data::LazerAccuracy;
    let t = tallies(10, 0, 0, 0, 0);
    let all_top = LazerAccuracy {
        earned: 4.0 * 305.0,
        max: 4.0 * 305.0,
        top_tier_only: true,
    };
    assert_eq!(
        data::results_rank_with(&t, Some(all_top)),
        ClearRank::Marvelous
    );
    assert_eq!(data::clear_percent_with(&t, Some(all_top)), 100);

    let mixed = LazerAccuracy {
        earned: 9.0 * 305.0 + 50.0,
        max: 10.0 * 305.0,
        top_tier_only: false,
    };
    assert_eq!(data::clear_percent_with(&t, Some(mixed)), 91);
    assert_eq!(
        data::results_rank_with(&t, Some(mixed)),
        ClearRank::Excellent
    );

    // Without osu!lazer scoring the rank and percent stay V-Slice's.
    assert_eq!(data::results_rank_with(&t, None), data::results_rank(&t));
    assert_eq!(data::clear_percent_with(&t, None), data::clear_percent(&t));

    let level = LazerAccuracy::combine(Some(all_top), Some(mixed)).expect("combined");
    assert_eq!(level.earned, 13.0 * 305.0 + 50.0);
    assert_eq!(level.max, 14.0 * 305.0);
    assert!(!level.top_tier_only);
    assert_eq!(LazerAccuracy::combine(None, Some(mixed)), Some(mixed));
    assert_eq!(LazerAccuracy::combine(None, None), None);
}
