//! Game Over screen sequence (`play::game_over`): audio lookup, death animations, music,
//! quotes, retry and exit.

use crate::play::game_over::{
    CHARACTER_WAIT_S, CONFIRM_FADE_S, DyingCharacter, GameOverAction, GameOverInput, GameOverRun,
    GameOverSetup, MusicPart, QUOTE_FADE_IN_S, QUOTE_MUSIC_VOLUME, game_over_dirs,
    loss_sfx_candidates, music_candidates, suffix_chain,
};

use GameOverAction::*;

const DT: f64 = 1.0 / 60.0;

fn character(anim: &str, finished: bool) -> DyingCharacter<'_> {
    DyingCharacter {
        anim: Some(anim),
        finished,
        has_first_death: true,
        has_fakeout: false,
    }
}

fn frame(character: Option<DyingCharacter<'_>>) -> GameOverInput<'_> {
    GameOverInput {
        dt_s: DT,
        can_exit: true,
        character,
        ..GameOverInput::default()
    }
}

/// Plays the death animation to its end: the run then starts the music.
fn run_to_loop(run: &mut GameOverRun) -> Vec<GameOverAction> {
    assert_eq!(
        run.tick(&frame(Some(character("idle", true)))),
        [Show, PlayAnim("firstDeath"), PlayLossSfx]
    );
    assert!(
        run.tick(&frame(Some(character("firstDeath", false))))
            .is_empty()
    );
    run.tick(&frame(Some(character("firstDeath", true))))
}

#[test]
fn audio_is_looked_up_from_the_owner_with_shorter_suffixes_after() {
    assert_eq!(
        suffix_chain("-pico-explode"),
        ["-pico-explode", "-pico", ""]
    );
    assert_eq!(suffix_chain(""), [""]);
    assert_eq!(
        game_over_dirs("pico"),
        [
            "gameplay/playable-characters/pico/game-over",
            "gameplay/playable-characters/bf/game-over",
        ]
    );
    assert_eq!(
        game_over_dirs("BF"),
        ["gameplay/playable-characters/BF/game-over"]
    );
    // Ids that would leave the folder are dropped.
    assert_eq!(
        game_over_dirs("../x"),
        ["gameplay/playable-characters/bf/game-over"]
    );

    let dirs = game_over_dirs("pico");
    let loops = music_candidates(&dirs, "-pico", MusicPart::Loop);
    assert_eq!(
        loops,
        [
            "gameplay/playable-characters/pico/game-over/game-over-pico/game-over-pico.ogg",
            "gameplay/playable-characters/bf/game-over/game-over-pico/game-over-pico.ogg",
            "gameplay/playable-characters/pico/game-over/game-over/game-over.ogg",
            "gameplay/playable-characters/bf/game-over/game-over/game-over.ogg",
        ]
    );
    assert_eq!(
        music_candidates(&dirs[..1], "-pixel", MusicPart::End)[0],
        "gameplay/playable-characters/pico/game-over/game-over-pixel/game-over-pixel-end.ogg"
    );
    assert_eq!(
        music_candidates(&dirs[..1], "-pico-explode", MusicPart::Start)[0],
        "gameplay/playable-characters/pico/game-over/game-over-pico-explode/game-over-pico-explode-start.ogg"
    );
    assert_eq!(
        loss_sfx_candidates(&dirs, "-pico-gutpunch")[..3],
        [
            "gameplay/playable-characters/pico/game-over/loss-sfx-pico-gutpunch.ogg",
            "gameplay/playable-characters/bf/game-over/loss-sfx-pico-gutpunch.ogg",
            "gameplay/playable-characters/pico/game-over/loss-sfx-pico.ogg",
        ]
    );
}

#[test]
fn a_death_plays_the_animations_and_music_then_a_retry_fades_out_and_restarts() {
    let mut run = GameOverRun::new(GameOverSetup::default());
    assert!(!run.is_shown());
    assert_eq!(
        run_to_loop(&mut run),
        [
            StartMusic {
                part: MusicPart::Loop,
                volume: 1.0
            },
            PlayAnim("deathLoop"),
        ]
    );
    assert!(
        run.tick(&frame(Some(character("deathLoop", false))))
            .is_empty()
    );

    let mut accept = frame(Some(character("deathLoop", false)));
    accept.accept = true;
    assert_eq!(
        run.tick(&accept),
        [
            StopQuote,
            StartMusic {
                part: MusicPart::End,
                volume: 1.0
            },
            PlayAnim("deathConfirm"),
        ]
    );
    // A second press does nothing; nor does leaving once the retry started.
    let mut both = accept;
    both.back = true;
    assert!(run.tick(&both).is_empty());

    // A 7 s retry jingle waits 1 s before fading out.
    let mut waiting = frame(Some(character("deathConfirm", false)));
    waiting.end_music_len_s = Some(7.0);
    let mut elapsed = 2.0 * DT;
    let mut fade_at = None;
    while elapsed < 2.0 {
        let actions = run.tick(&waiting);
        elapsed += DT;
        if actions.contains(&FadeOut {
            duration_s: CONFIRM_FADE_S,
        }) {
            fade_at = Some(elapsed);
            break;
        }
        assert!(actions.is_empty(), "{actions:?}");
    }
    let fade_at = fade_at.expect("fade out");
    assert!((fade_at - 1.0).abs() < 2.0 * DT, "{fade_at}");

    let mut retried_at = None;
    for i in 1..=200 {
        let actions = run.tick(&waiting);
        if actions == [Retry] {
            retried_at = Some(i as f64 * DT);
            break;
        }
        assert!(actions.is_empty(), "{actions:?}");
    }
    let retried_at = retried_at.expect("retry");
    assert!(
        (retried_at - CONFIRM_FADE_S).abs() < 2.0 * DT,
        "{retried_at}"
    );
    assert!(run.tick(&waiting).is_empty());
}

#[test]
fn a_quote_lowers_the_music_until_it_ends() {
    let mut run = GameOverRun::new(GameOverSetup {
        has_quote: true,
        ..GameOverSetup::default()
    });
    assert_eq!(
        run_to_loop(&mut run),
        [
            PlayQuote,
            StartMusic {
                part: MusicPart::Loop,
                volume: QUOTE_MUSIC_VOLUME
            },
            PlayAnim("deathLoop"),
        ]
    );
    let mut done = frame(Some(character("deathLoop", false)));
    done.quote_done = true;
    assert_eq!(
        run.tick(&done),
        [FadeMusic {
            to: 1.0,
            duration_s: QUOTE_FADE_IN_S
        }]
    );
    assert!(run.tick(&done).is_empty());
}

#[test]
fn an_intro_track_plays_once_before_the_loop() {
    let mut run = GameOverRun::new(GameOverSetup {
        has_start_music: true,
        ..GameOverSetup::default()
    });
    assert_eq!(
        run_to_loop(&mut run)[0],
        StartMusic {
            part: MusicPart::Start,
            volume: 1.0
        }
    );
    assert_eq!(run.music(), Some(MusicPart::Start));
    assert!(
        run.tick(&frame(Some(character("deathLoop", false))))
            .is_empty()
    );
    let mut ended = frame(Some(character("deathLoop", false)));
    ended.start_music_done = true;
    assert_eq!(
        run.tick(&ended),
        [StartMusic {
            part: MusicPart::Loop,
            volume: 1.0
        }]
    );
    assert_eq!(run.music(), Some(MusicPart::Loop));
}

#[test]
fn leaving_needs_permission() {
    let mut run = GameOverRun::new(GameOverSetup::default());
    run_to_loop(&mut run);
    let mut back = frame(Some(character("deathLoop", false)));
    back.back = true;
    back.can_exit = false;
    assert!(run.tick(&back).is_empty());
    back.can_exit = true;
    assert_eq!(run.tick(&back), [StopQuote, StopMusic, Exit]);
    assert_eq!(run.music(), None);
}

#[test]
fn the_screen_waits_for_the_delay_and_for_a_replacement_character() {
    let mut run = GameOverRun::new(GameOverSetup {
        pre_delay_s: 0.1,
        waits_for_character: true,
        ..GameOverSetup::default()
    });
    assert!(!run.is_shown());
    for _ in 0..5 {
        assert!(run.tick(&frame(None)).is_empty());
    }
    // Past the delay, the replacement is still loading: keep waiting.
    for _ in 0..5 {
        assert!(run.tick(&frame(None)).is_empty());
    }
    assert!(!run.is_shown());
    assert_eq!(
        run.tick(&frame(Some(character("idle", true)))),
        [Show, PlayAnim("firstDeath"), PlayLossSfx]
    );
    assert!(run.is_shown());

    // A replacement that never comes stops the wait after a while.
    let mut run = GameOverRun::new(GameOverSetup {
        waits_for_character: true,
        ..GameOverSetup::default()
    });
    let mut shown = None;
    for i in 0..200 {
        let actions = run.tick(&frame(None));
        if !actions.is_empty() {
            shown = Some((i as f64 * DT, actions));
            break;
        }
    }
    let (at, actions) = shown.expect("shown");
    assert!((at - CHARACTER_WAIT_S).abs() < 2.0 * DT, "{at}");
    assert_eq!(actions[..2], [Show, PlayLossSfx]);
}

#[test]
fn characters_without_death_animations_get_the_music_at_once() {
    let mut run = GameOverRun::new(GameOverSetup::default());
    let bare = DyingCharacter {
        has_first_death: false,
        ..character("idle", true)
    };
    assert_eq!(
        run.tick(&frame(Some(bare))),
        [
            Show,
            PlayLossSfx,
            StartMusic {
                part: MusicPart::Loop,
                volume: 1.0
            },
        ]
    );
    // A stage without a player too.
    let mut run = GameOverRun::new(GameOverSetup::default());
    assert_eq!(run.tick(&frame(None))[..2], [Show, PlayLossSfx]);
}

#[test]
fn the_rare_fakeout_goes_on_to_the_real_death() {
    let fakeout = |roll| {
        let mut run = GameOverRun::new(GameOverSetup {
            fakeout_roll: roll,
            ..GameOverSetup::default()
        });
        let c = DyingCharacter {
            has_fakeout: true,
            ..character("idle", true)
        };
        (run.tick(&frame(Some(c))), run)
    };
    assert_eq!(fakeout(0.5).0, [Show, PlayAnim("firstDeath"), PlayLossSfx]);
    let (actions, mut run) = fakeout(0.0);
    assert_eq!(actions, [Show, PlayAnim("fakeoutDeath")]);
    let c = |anim, finished| DyingCharacter {
        has_fakeout: true,
        ..character(anim, finished)
    };
    assert!(run.tick(&frame(Some(c("fakeoutDeath", false)))).is_empty());
    // Without a script to chain it, the run plays the death itself.
    assert_eq!(
        run.tick(&frame(Some(c("fakeoutDeath", true)))),
        [PlayAnim("firstDeath")]
    );
    assert_eq!(
        run.tick(&frame(Some(c("firstDeath", true))))[1],
        PlayAnim("deathLoop")
    );
}

#[test]
fn a_retry_puts_the_camera_back_where_the_song_starts() {
    use crate::play::scene::PlayState;
    use crate::play::types::{PlayStateParams, SongEventData};

    let mut state = PlayState::new(PlayStateParams::default());
    state.camera.focus_points[1] = Some([400.0, 200.0]);
    state.camera.focus_points[0] = Some([900.0, 250.0]);
    // Where the Game Over screen left it.
    state.camera.follow_point = [1500.0, -300.0];
    state.camera.current_zoom = state.camera.stage_zoom * 1.4;

    state.reset_song();
    assert_eq!(state.camera.follow_point, [400.0, 200.0]);
    assert_eq!(state.camera.current_zoom, state.camera.stage_zoom);

    // A camera event at the very start wins over the stage's focus point.
    state.song_events.push(SongEventData {
        time_ms: 0.0,
        kind: "FocusCamera".to_string(),
        target_char: Some(0),
        ease: "CLASSIC".to_string(),
        ..SongEventData::default()
    });
    state.camera.follow_point = [1500.0, -300.0];
    state.reset_song();
    assert_eq!(state.camera.follow_point, [900.0, 250.0]);
}

#[test]
fn a_reset_character_drops_a_death_animation_still_playing() {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use bevy::prelude::*;

    use crate::animations::AnimationController;
    use crate::play::characters::schema::CharacterData;
    use crate::play::characters::{
        CharacterActor, CharacterRole, LoadedCharacter, spawn_single_character,
    };
    use crate::play::stage::schema::StageCharacterSlot;

    let mut ctrl = AnimationController::default();
    ctrl.add_anim("idle", vec![0], 24.0, true);
    ctrl.add_anim("deathConfirm", (0..120).collect(), 24.0, false);
    ctrl.play("idle", true, false, 0);
    let loaded = LoadedCharacter {
        id: "pico-playable".to_string(),
        role: CharacterRole::Player,
        slot: StageCharacterSlot::default(),
        json_path: PathBuf::from("gameplay/characters/pico-playable/pico-playable.json"),
        data: CharacterData::default(),
        controller: ctrl,
        sources: Vec::new(),
        clips: HashMap::new(),
        deferred_gameover_anims: Vec::new(),
        idle_size: [100.0, 200.0],
        max_composite_pieces: 0,
        facing_flip_x: false,
    };
    let mut world = World::new();
    let mut queue = bevy::ecs::world::CommandQueue::default();
    spawn_single_character(&mut Commands::new(&mut queue, &world), &loaded);
    queue.apply(&mut world);

    let mut actors = world.query::<&mut CharacterActor>();
    let mut actor = actors.single_mut(&mut world).expect("one actor");
    let actor = &mut *actor;
    actor.bopper.can_play_other_anims = true;
    actor
        .bopper
        .play_animation(&mut actor.controller, "deathConfirm", true, true);
    actor.on_update(0.5, None, 125.0, false);
    assert_eq!(actor.controller.current_name(), Some("deathConfirm"));
    assert!(!actor.controller.is_finished());

    actor.reset_character();
    assert_eq!(actor.controller.current_name(), Some("idle"));
}
